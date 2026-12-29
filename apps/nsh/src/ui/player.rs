//! The native NSH node owns presentation and audio. Analysis follows the
//! presentation clock with optional, timestamped drawing commands only.
mod transport;
mod view;
use super::{Page, state::Ui};
use nsh_core::{
    element::{Stored, batch, stored},
    prelude::*,
};
use offline_media::index::FrameIndex;
use ricochet::{
    Preview,
    application::{Command, REPLAY},
};
use ricochet_platform::Mark;
use std::{
    path::{Path, PathBuf},
    time::Instant,
};
use transport::{Follow, Transport};
pub(super) use view::workspace;

#[derive(Clone, PartialEq)]
struct Clip {
    serial: u64,
    path: PathBuf,
}

#[derive(Default)]
struct Drawing {
    at: u64,
    size: (u32, u32),
    marks: Vec<Mark>,
}

#[derive(Clone, Copy)]
pub(super) struct Player {
    node: ElementRef,
    clip: Signal<Option<Clip>>,
    serial: Stored<u64>,
    transport: Signal<Transport>,
    index: Stored<Option<FrameIndex>>,
    indexed: Signal<Option<bool>>,
    rate: Signal<usize>,
    muted: Signal<bool>,
    enabled: Signal<bool>,
    following: Stored<Follow>,
    drawing: Stored<Drawing>,
    epoch: Signal<u64>,
    error: Signal<Option<String>>,
    buffering: Signal<bool>,
    size: Signal<(u32, u32)>,
}
impl Player {
    pub(super) fn new() -> Self {
        Self {
            node: element_ref(),
            clip: signal(None),
            serial: stored(0),
            transport: signal(Transport::default()),
            index: stored(None),
            indexed: signal(None),
            rate: signal(2),
            muted: signal(false),
            enabled: signal(true),
            following: stored(Follow::default()),
            drawing: stored(Drawing::default()),
            epoch: signal(0),
            error: signal(None),
            buffering: signal(false),
            size: signal((0, 0)),
        }
    }
    pub(super) fn active(self) -> bool {
        self.clip.with(|v| v.is_some())
    }
    fn current(self, serial: u64) -> bool {
        self.clip
            .with_untracked(|v| v.as_ref().is_some_and(|c| c.serial == serial))
    }
    pub(super) fn open(self, path: &Path) -> bool {
        let native = ricochet::Source::is_video(path);
        let serial = self.serial.with(|v| {
            *v += 1;
            *v
        });
        batch(move || {
            self.transport.set(Transport::default());
            self.following.replace(Follow::default());
            self.drawing.replace(Drawing::default());
            self.epoch.update(|v| *v += 1);
            self.error.set(None);
            self.buffering.set(false);
            self.size.set((0, 0));
            self.indexed.set(None);
            self.index.replace(None);
            self.clip.set(native.then(|| Clip {
                serial,
                path: std::path::absolute(path).unwrap_or_else(|_| path.to_owned()),
            }));
        });
        native
    }
    pub(super) fn pause(self) {
        let t = self.transport.get_untracked();
        if t.loaded && t.running {
            // Pin the native surface to the position shown in the toolbar.
            self.seek(t.us);
        } else {
            self.transport.update(|t| t.pause());
        }
    }
    fn seek(self, us: u64) {
        self.transport.update(|t| {
            t.pause();
            t.seek(us, Instant::now())
        });
        self.node
            .seek(self.transport.get_untracked().us as f64 / 1e6)
    }
    fn scrub(self, ms: f64, commit: bool) {
        self.transport.update(|t| {
            t.scrub(
                (ms.round() as u64).saturating_mul(1000),
                commit,
                Instant::now(),
            )
        });
        self.node
            .seek(self.transport.get_untracked().us as f64 / 1e6)
    }
    fn play(self) {
        let t = self.transport.get_untracked();
        if !t.loaded {
            return;
        }
        if t.running {
            self.pause()
        } else {
            if t.ended {
                self.seek(0)
            }
            self.transport.update(|t| t.running = true);
        }
    }
    fn step(self, forward: bool) {
        let us = self.transport.get_untracked().us;
        if let Some(target) = self.index.with(|i| i.as_ref()?.neighbor(us, forward)) {
            self.seek(target)
        }
    }
    pub(super) fn matches(self, at: u64) -> bool {
        let t = self.transport.get();
        let same = if !t.running && self.indexed.get() == Some(true) {
            self.index.with(|i| {
                let index = i.as_ref()?;
                Some(index.position(t.us)? == index.position(at)?)
            })
        } else {
            None
        };
        t.accepts_annotation(at, same)
    }
    fn position(self) -> Option<(usize, usize)> {
        if self.indexed.get() != Some(true) {
            return None;
        }
        let us = self.transport.get().us;
        self.index.with(|i| i.as_ref()?.position(us))
    }
    pub(super) fn observe(self, p: &mut Preview) {
        if !self.active() || !self.enabled.get_untracked() {
            return;
        }
        self.following.with(|f| f.received());
        self.drawing.replace(Drawing {
            at: p.us,
            size: p.dimensions,
            marks: std::mem::take(&mut p.marks),
        });
        self.epoch.update(|n| *n += 1);
    }
    pub(super) fn enable(self, ui: Ui, on: bool) {
        self.enabled.set(on);
        if !on {
            self.following.replace(Follow::default());
            self.drawing.replace(Drawing::default());
            self.epoch.update(|v| *v += 1);
            ui.send(Command::Stop(REPLAY));
        }
        ui.notice(REPLAY, String::new());
    }
    fn close(self, ui: Ui) {
        self.open(Path::new(""));
        ui.notice(REPLAY, String::new());
        ui.send(Command::Stop(REPLAY));
    }
    pub(super) fn tick(self, ui: Ui) {
        if ui.page.get_untracked() != Page::Replay || !self.clip.with_untracked(Option::is_some) {
            return;
        }
        let transport = self.transport.get_untracked();
        if !transport.loaded || self.error.with_untracked(Option::is_some) {
            return;
        }
        if self.indexed.get_untracked().is_none() {
            let status = self.index.with(|i| {
                let idx = i.get_or_insert_with(|| {
                    self.clip
                        .with_untracked(|v| FrameIndex::open(&v.as_ref().unwrap().path))
                });
                if idx.ready() {
                    Some(true)
                } else if idx.failed() {
                    Some(false)
                } else {
                    None
                }
            });
            if status.is_some() {
                self.indexed.set(status)
            }
        }
        if !self.enabled.get_untracked() {
            return;
        }
        let request = self.following.with(|f| {
            if !f.started {
                f.started = true;
                self.clip
                    .with_untracked(|clip| Some(Command::Inspect(clip.as_ref()?.path.clone())))
            } else if ui.session(REPLAY).is_some() {
                f.sample(transport, Instant::now())
                    .map(|us| Command::SeekTime(REPLAY, us))
            } else {
                None
            }
        });
        if let Some(c) = request {
            ui.send(c)
        }
    }
}
