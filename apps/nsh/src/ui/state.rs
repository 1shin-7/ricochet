//! The coordinator advances model playback. NSH provides the video clock.
use super::{
    Page,
    preferences::{Mode, Preferences},
};
use nsh_core::{
    element::{ImageSrc, Stored, batch, set_color_scheme, stored},
    prelude::*,
};
use ricochet::{
    Preview,
    application::{Client, Command, Cue, Event, Id, LAB, Options, REPLAY, Status, Target},
};
use std::{collections::BTreeMap, path::PathBuf};

use ricochet::application::capture::Picker;

#[derive(Clone, Default, PartialEq)]
pub struct Report {
    pub lab: Option<std::sync::Arc<ricochet::lab::LabFrame>>,
    pub image: Option<ImageSrc>,
    pub layer: Option<std::sync::Arc<ricochet::presentation::Layer>>,
    pub title: String,
    pub width: u32,
    pub height: u32,
    pub edges: usize,
    pub targets: usize,
    pub ammo: Option<u8>,
    pub bounces: usize,
    pub heading: Option<f64>,
    pub micros: u128,
    pub us: u64,
    pub position: (usize, usize),
}
impl From<Preview> for Report {
    fn from(p: Preview) -> Self {
        let (width, height) = p.dimensions;
        let image = if p.pic.width() > 0 && p.pic.height() > 0 {
            Some(ImageSrc::rgba(
                p.pic.width(),
                p.pic.height(),
                p.pic.into_raw(),
            ))
        } else {
            None
        };
        Self {
            lab: p.lab,
            image,
            layer: p.layer,
            title: p.label,
            width,
            height,
            targets: p.enemies,
            edges: p.edges,
            bounces: p.bounces,
            ammo: p.ammo,
            heading: p.heading,
            micros: p.micros,
            us: p.us,
            position: p.position,
        }
    }
}

#[derive(Clone, Copy)]
pub struct Ui {
    owner: Owner,
    client: Stored<Client>,
    pub layers: super::layers::Layers,
    pub viewport: Signal<(f32, f32)>,
    pub(super) player: super::player::Player,
    pub page: Signal<Page>,
    pub selected: Signal<Id>,
    pub sample: Signal<usize>,
    pub processes: Signal<Option<Result<Vec<u32>, String>>>,
    pub picker: Signal<Picker>,
    pub sessions: Signal<BTreeMap<Id, Status>>,
    pub prefs: Signal<Preferences>,
    pub preference_error: Signal<String>,
    pub errors: Signal<BTreeMap<Id, String>>,
    choices: Signal<BTreeMap<Id, Options>>,
    frames: Stored<BTreeMap<Id, Report>>,
    pub report: Signal<Report>,
    pub timeline: Stored<Vec<Cue>>,
    pub timeline_epoch: Signal<u64>,
    pub sector: Signal<usize>,
    pub pending: Signal<Option<Id>>,
    pub last_size: Stored<Option<(f32, f32)>>,
}

impl Ui {
    pub fn new(backend: std::sync::Arc<dyn ricochet_platform::WindowBackend>) -> Self {
        let (prefs, err) = match Preferences::read() {
            Ok(p) => (p, String::new()),
            Err(e) => (Preferences::default(), i18n::settings_read_failed(e)),
        };
        set_color_scheme(prefs.mode.appearance());
        let ui = Self {
            owner: Owner::current(),
            client: stored(Client::online(
                backend.clone(),
                std::time::Duration::from_secs(2),
            )),
            layers: super::layers::Layers::new(backend),
            viewport: signal((1180., 810.)),
            player: super::player::Player::new(),
            page: signal(Page::Live),
            selected: signal(0),
            sample: signal(0),
            processes: signal(None),
            picker: signal(Picker::default()),
            sessions: signal(BTreeMap::new()),
            prefs: signal(prefs),
            preference_error: signal(err),
            errors: signal(BTreeMap::new()),
            choices: signal(BTreeMap::new()),
            frames: stored(BTreeMap::new()),
            report: signal(Report::default()),
            timeline: stored(vec![]),
            timeline_epoch: signal(0),
            sector: signal(0),
            pending: signal(None),
            last_size: stored(None),
        };
        ui.send(Command::Defaults(prefs.options()));
        let frames = ui.client.with(|c| c.frames.clone());
        let _watch = spawn(async move {
            loop {
                frames.next().await;
                ui.poll();
            }
        });
        cleanup(move || ui.layers.shutdown());
        ui
    }
    pub fn id(self) -> Id {
        match self.page.get() {
            Page::Live => self.selected.get(),
            Page::Lab => LAB,
            Page::Replay => REPLAY,
            Page::Settings => 0,
        }
    }
    pub fn session(self, id: Id) -> Option<Status> {
        self.sessions
            .with(|s| s.get(&id).filter(|s| !s.closed).cloned())
    }
    pub fn active(self) -> usize {
        self.sessions.with(|s| {
            s.values()
                .filter(|v| v.live && !v.closed && v.playing)
                .count()
        })
    }
    pub fn refresh_frame(self) {
        let id = self.id();
        self.report.set(
            self.frames
                .with(|f| f.get(&id).cloned().unwrap_or_default()),
        )
    }
    pub fn go(self, page: Page) {
        if page != self.page.get_untracked() {
            self.dismiss();
            if self.page.get_untracked() == Page::Replay {
                self.player.pause()
            }
            let id = self.id();
            self.page.set(page);
            self.pause_hidden_media(id);
            self.refresh_frame();
            if page == Page::Lab && self.session(LAB).is_none() {
                self.load_sample(self.sample.get_untracked())
            }
        }
    }
    pub fn choose(self, id: Id) {
        let previous = self.id();
        self.selected.set(id);
        self.pause_hidden_media(previous);
        self.refresh_frame()
    }
    fn pause_hidden_media(self, previous: Id) {
        if matches!(previous, LAB | REPLAY) && self.id() != previous {
            self.send(Command::Play(previous, false))
        }
    }
    pub fn send(self, c: Command) {
        self.client.with(|client| client.send(c))
    }
    pub fn notice(self, id: Id, message: String) {
        self.errors.update(|errors| {
            if message.is_empty() {
                errors.remove(&id);
            } else {
                errors.insert(id, message);
            }
        });
    }
    pub fn scan(self) {
        if self.page.get_untracked() != Page::Live || self.pending_live() {
            return;
        }
        let mut picker = self.picker.get_untracked();
        if let Some(command) = picker.request() {
            self.notice(0, String::new());
            self.picker.set(picker);
            self.send(command);
        }
    }
    pub fn pending_live(self) -> bool {
        self.pending
            .get()
            .is_some_and(|id| !matches!(id, REPLAY | LAB))
    }
    pub fn dismiss(self) {
        self.picker.update(Picker::cancel);
    }
    pub fn confirm(self) {
        let mut picker = self.picker.get_untracked();
        if let Some(target) = picker.confirm() {
            self.picker.set(picker);
            self.attach(target);
        }
    }
    fn attach(self, t: Target) {
        self.choose(t.id);
        if self.session(t.id).is_some() || self.pending.get_untracked() == Some(t.id) {
            return;
        }
        let id = t.id;
        let opts = self.options(id);
        self.pending.set(Some(id));
        self.notice(id, String::new());
        self.send(Command::Start(t));
        if opts != self.prefs.get_untracked().options() {
            self.send(Command::Settings(id, opts))
        }
    }
    fn clear_media(self, id: Id) {
        self.frames.with(|f| {
            f.remove(&id);
        });
        if id == self.id() {
            self.report.set(Report::default())
        }
        if id == REPLAY {
            self.timeline.replace(vec![]);
            self.timeline_epoch.update(|epoch| *epoch += 1);
        }
    }
    pub fn open(self, path: PathBuf) {
        self.go(Page::Replay);
        self.clear_media(REPLAY);
        self.notice(REPLAY, String::new());
        if self.player.open(&path) {
            self.pending.set(None);
            self.send(Command::Stop(REPLAY));
            return;
        }
        self.pending.set(Some(REPLAY));
        self.send(Command::Open(path));
    }
    pub fn load_sample(self, idx: usize) {
        let previous = self.session(LAB).map(|_| self.options(LAB));
        self.clear_media(LAB);
        self.sample.set(idx);
        self.notice(LAB, String::new());
        self.send(Command::Course(idx));
        if let Some(o) = previous.filter(|o| *o != self.prefs.get_untracked().options()) {
            self.send(Command::Settings(LAB, o));
        }
    }
    pub fn pick(self) {
        let _task = self.owner.run(|| {
            spawn(async move {
                match file_dialog()
                    .title(i18n::open_media_or_archive())
                    .filter(FileFilter::new(
                        i18n::images_videos_and_archives(),
                        ["png", "jpg", "jpeg", "mp4", "mkv", "mov", "webm", "zip"],
                    ))
                    .open_file()
                    .await
                {
                    Ok(Some(path)) => self.open(path),
                    Err(e) => self.notice(REPLAY, e),
                    _ => {}
                }
            })
        });
    }
    pub fn export(self, id: Id) {
        let requested =
            (id == REPLAY && self.player.active()).then(|| self.report.with_untracked(|r| r.us));
        if id == REPLAY {
            self.player.pause()
        }
        let resume = self.session(id).is_some_and(|s| s.playing);
        if resume {
            self.send(Command::Play(id, false))
        }
        // A pause can replace the toolbar and its owner while this dialog is open.
        let _task = self.owner.run(|| {
            spawn(async move {
                match file_dialog()
                    .title(i18n::export_analysis_frame())
                    .file_name("Ricochet.zip")
                    .filter(FileFilter::new(i18n::analysis_archive(), ["zip"]))
                    .save_file()
                    .await
                {
                    Ok(Some(mut path)) => {
                        if path.extension().is_none() {
                            path.set_extension("zip");
                        }
                        self.send(match requested {
                            Some(us) => Command::SaveAt(id, path, us),
                            None => Command::Save(id, path),
                        });
                    }
                    other => {
                        if let Err(e) = other {
                            self.notice(id, e)
                        }
                        if resume && self.session(id).is_some() {
                            self.send(Command::Play(id, true))
                        }
                    }
                }
            })
        });
    }
    pub fn options(self, id: Id) -> Options {
        self.choices
            .with(|v| v.get(&id).copied())
            .unwrap_or_else(|| self.prefs.get().options())
    }
    pub fn edit(self, id: Id, mutate: impl Fn(&mut Options)) {
        // Save the edited field only. An older session may still have its own
        // overrides for other fields, which must not replace newer defaults.
        let prefs = self.prefs.get_untracked().edited(&mutate);
        self.persist(prefs);
        self.send(Command::Defaults(prefs.options()));
        let targets = if id == 0 {
            self.sessions
                .with_untracked(|s| s.keys().copied().collect::<Vec<_>>())
        } else {
            vec![id]
        };
        for id in targets {
            let mut v = self.options(id);
            mutate(&mut v);
            self.choices.update(|options| {
                options.insert(id, v);
            });
            if self.session(id).is_some() {
                self.send(Command::Settings(id, v))
            }
        }
    }
    pub fn appearance(self, mode: Mode) {
        set_color_scheme(mode.appearance());
        self.persist(Preferences::new(mode, self.prefs.get_untracked().options()))
    }
    fn persist(self, p: Preferences) {
        self.prefs.set(p);
        self.preference_error.set(match p.save() {
            Ok(()) => String::new(),
            Err(e) => i18n::settings_write_failed(e),
        });
    }
    pub fn tick(self) {
        self.player.tick(self);
        self.poll();
    }
    fn poll(self) {
        let updates = self.client.with(|c| c.poll());
        if updates.is_empty() {
            batch(move || self.layers.tick());
            return;
        }
        batch(move || {
            for event in updates {
                match event {
                    Event::Layer(id, layer) => self.layers.receive(id, layer),
                    Event::Processes(processes) => self.processes.set(Some(processes)),
                    Event::Scanned(request, result) => {
                        let mut picker = self.picker.get_untracked();
                        let target =
                            picker.resolve(request, result, |id| self.session(id).is_some());
                        self.picker.set(picker);
                        if let Some(target) = target {
                            self.attach(target);
                        }
                    }
                    Event::Frame(id, mut p) => {
                        if id == REPLAY {
                            self.player.observe(&mut p);
                        }
                        let report = Report::from(p);
                        if self.id() == id {
                            self.report.set(report.clone())
                        }
                        self.frames.with(|f| {
                            f.insert(id, report);
                        });
                    }
                    Event::Status(id, s) => {
                        if s.live {
                            self.layers.session(id, s.playing, s.closed);
                        }
                        if self.pending.get_untracked() == Some(id) {
                            self.pending.set(None)
                        }
                        if s.closed {
                            self.clear_media(id);
                            self.sessions.update(|v| {
                                v.remove(&id);
                            });
                            self.choices.update(|v| {
                                v.remove(&id);
                            });
                        } else {
                            if self.choices.with_untracked(|opts| opts.get(&id).copied())
                                != Some(s.options)
                            {
                                self.choices.update(|v| {
                                    v.insert(id, s.options);
                                });
                            }
                            if self.sessions.with_untracked(|v| v.get(&id) != Some(&s)) {
                                self.sessions.update(|v| {
                                    v.insert(id, s);
                                });
                            }
                        }
                    }
                    Event::Notice(id, s) => self.notice(id, s),
                    Event::AnalysisError(s) => {
                        self.player.enable(self, false);
                        self.notice(REPLAY, i18n::video_analysis_unavailable(s));
                    }
                    Event::Error(id, s) => {
                        if self.pending.get_untracked() == Some(id) {
                            self.pending.set(None)
                        }
                        self.notice(id, s);
                    }
                    Event::Timeline(id, cues) if id == REPLAY => {
                        self.timeline.replace(cues);
                        self.timeline_epoch.update(|v| *v += 1);
                    }
                    Event::Timeline(..) => {}
                }
            }
            self.layers.tick();
            let id = self.selected.get_untracked();
            if id != 0 && self.session(id).is_none() && self.pending.get_untracked() != Some(id) {
                let next = self
                    .sessions
                    .with_untracked(|all| all.iter().find_map(|(&k, s)| s.live.then_some(k)))
                    .unwrap_or_default();
                if next != id {
                    if id != 0
                        && let Some(message) = self.errors.with_untracked(|v| v.get(&id).cloned())
                    {
                        self.notice(id, String::new());
                        self.notice(0, message);
                    }
                    self.choose(next)
                }
            }
        })
    }
}
