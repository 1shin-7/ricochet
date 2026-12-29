//! Presentation is owned by the NSH thread. A layer keeps only the latest
//! vector drawing and its source rectangle, never a capture device or pixels.
use super::drawing;
use nsh_core::{
    desktop::{DisplayId, WindowFrame, WindowKind, WindowPosition},
    element::{SignalEquals, signal_with},
    element::{
        Stored,
        desktop::{self, WindowRef},
        stored,
    },
    prelude::*,
};
use ricochet::{application::Id, presentation::Layer};
use ricochet_platform::{Placement, WindowBackend};
use std::{collections::BTreeMap, sync::Arc, time::Instant};

#[derive(Clone, Copy)]
pub struct Layers {
    entries: Stored<BTreeMap<Id, Entry>>,
    backend: Stored<Arc<dyn WindowBackend>>,
    labels: Signal<BTreeMap<Id, &'static str>>,
}
#[derive(Default)]
struct Entry {
    surface: Option<Surface>,
    latest: Option<Arc<Layer>>,
    playing: bool,
    changed: bool,
    label: &'static str,
}
struct Surface {
    window: WindowRef,
    frame: WindowFrame,
    data: Stored<Option<Arc<Layer>>>,
    redraw: Signal<()>,
    visible: bool,
}

impl Layers {
    pub fn new(host: Arc<dyn WindowBackend>) -> Self {
        Self {
            entries: stored(BTreeMap::new()),
            backend: stored(host),
            labels: signal(BTreeMap::new()),
        }
    }
    pub fn status(self, id: Id) -> &'static str {
        self.labels
            .with(|s| s.get(&id).copied().unwrap_or(i18n::waiting_for_a_frame()))
    }
    pub fn session(self, id: Id, playing: bool, closed: bool) {
        self.entries.with(|entries| {
            if closed {
                if let Some(mut entry) = entries.remove(&id) {
                    entry.close();
                }
                self.labels.update(|v| {
                    v.remove(&id);
                });
            } else {
                let entry = entries.entry(id).or_default();
                if !entry.playing && playing {
                    entry.label = "";
                }
                entry.playing = playing;
                if !playing {
                    entry.hide(i18n::paused());
                }
            }
        })
    }
    pub fn receive(self, id: Id, layer: Arc<Layer>) {
        layer.received();
        self.entries.with(|entries| {
            if let Some(entry) = entries.get_mut(&id).filter(|e| e.playing) {
                if let Some(previous) = entry.latest.replace(layer) {
                    previous.superseded();
                }
                entry.changed = true;
            } else {
                layer.hidden(i18n::session_stopped());
            }
        })
    }
    pub fn tick(self) {
        self.entries.with(|entries| {
            if entries.is_empty() {
                return;
            }
            self.backend.with(|host| {
                for (&id, entry) in entries.iter_mut() {
                    let state = match entry.present(id, host.as_ref()) {
                        Ok(()) => i18n::visible(),
                        Err(reason) => {
                            entry.hide(reason);
                            reason
                        }
                    };
                    if state != entry.label {
                        entry.label = state;
                        self.labels.update(|v| {
                            v.insert(id, state);
                        });
                    }
                }
            })
        })
    }
    pub fn shutdown(self) {
        self.entries.with(|v| {
            for (_, mut entry) in std::mem::take(v) {
                entry.close()
            }
        })
    }
}

impl Entry {
    fn close(&mut self) {
        if let Some(layer) = self.latest.take() {
            layer.hidden(i18n::session_stopped());
        }
        if let Some(surface) = self.surface.take() {
            surface.data.try_with(|v| *v = None);
            surface.window.close()
        }
    }
    fn hide(&mut self, reason: &'static str) {
        if let Some(layer) = self.latest.take() {
            layer.hidden(reason);
        }
        self.changed = false;
        if let Some(s) = &mut self.surface
            && s.visible
        {
            s.window.hide();
            s.data.with(|v| *v = None);
            s.redraw.set(());
            s.visible = false;
        }
    }
    fn present(&mut self, id: Id, host: &dyn WindowBackend) -> Result<(), &'static str> {
        if !self.playing {
            return Err(i18n::paused());
        }
        let Some(layer) = self.latest.as_ref() else {
            return Err(if self.label.is_empty() {
                i18n::waiting_for_a_frame()
            } else {
                self.label
            });
        };
        layer.validate(Instant::now(), host.placement(id))?;
        if !self.changed {
            return Ok(());
        }
        self.changed = false;
        let p = layer.placement;
        let layer = layer.clone();
        let display_frame = || mapped_frame(host, id, p);
        if let Some(s) = &mut self.surface {
            let frame = if s.visible
                && s.data
                    .with(|v| v.as_ref().is_some_and(|l| l.placement == p))
            {
                s.frame
            } else {
                display_frame()?
            };
            if frame != s.frame {
                s.window.set_bounds(frame);
                s.frame = frame;
            }
            layer.submitted();
            // Always refresh captured time and placement for expiry checks.
            // A painted, identical drawing needs no new canvas commands.
            let reuse = s.data.with(|v| {
                let same = s.visible && v.as_ref().is_some_and(|old| layer.reuse(old));
                *v = Some(layer);
                same
            });
            if !reuse {
                s.redraw.set(())
            }
            if !s.visible {
                s.window.show();
                s.visible = true
            }
        } else {
            let frame = display_frame()?;
            layer.submitted();
            let data = stored(Some(layer));
            let redraw = signal_with((), SignalEquals::Never);
            let window = desktop::open_window(
                desktop::window()
                    .kind(WindowKind::Overlay)
                    .id(format!("trajectory-{id}"))
                    .default_position(WindowPosition::At(point(
                        frame.x.unwrap(),
                        frame.y.unwrap(),
                    )))
                    .default_size(size(frame.width.unwrap(), frame.height.unwrap()))
                    .content(move || {
                        let area = signal((0., 0.));
                        view()
                            .flex_1()
                            .on_layout(move |b: &Bounds<Points>| {
                                area.set((b.size.width.0, b.size.height.0))
                            })
                            .child(
                                canvas(move || {
                                    redraw.get();
                                    data.with(|v| {
                                        let Some(layer) = v else {
                                            return Painter::new();
                                        };
                                        let p = layer.placement;
                                        let start = Instant::now();
                                        let size = area.get();
                                        if size.0 <= 0. || size.1 <= 0. {
                                            return Painter::new();
                                        }
                                        if let Err(reason) = layer.validate(start, Ok(p)) {
                                            layer.hidden(reason);
                                            return Painter::new();
                                        }
                                        let painter = drawing::paint(
                                            layer.overlay_marks(),
                                            (p.width, p.height),
                                            size,
                                        );
                                        layer.painted(start, Instant::now());
                                        painter
                                    })
                                })
                                .flex_1(),
                            )
                    }),
            )
            .ok_or(i18n::cannot_create_overlay())?;
            window.set_bounds(frame);
            self.surface = Some(Surface {
                window,
                frame,
                data,
                redraw,
                visible: true,
            });
        }
        Ok(())
    }
}

fn mapped_frame(
    host: &dyn WindowBackend,
    id: Id,
    p: Placement,
) -> Result<WindowFrame, &'static str> {
    let (native, logical, scale) = if let Some(screen) = host.monitor(id) {
        let key = DisplayId::from_name(screen.name.as_bytes());
        let display = desktop::displays()
            .into_iter()
            .find(|d| d.id == key)
            .ok_or(i18n::waiting_for_display())?;
        let origin = display.bounds.origin;
        (
            (screen.left, screen.top),
            (origin.x.0, origin.y.0),
            display.scale_factor,
        )
    } else {
        ((0, 0), (0., 0.), p.dpi as f32 / 96.)
    };
    screen_frame(p, native, logical, scale).ok_or(i18n::display_size_unavailable())
}

fn screen_frame(
    p: Placement,
    native: (i32, i32),
    logical: (f32, f32),
    scale: f32,
) -> Option<WindowFrame> {
    if p.width == 0 || p.height == 0 || !scale.is_finite() || scale <= 0. {
        return None;
    }
    Some(WindowFrame {
        x: Some(px(
            logical.0 + (i64::from(p.left) - i64::from(native.0)) as f32 / scale
        )),
        y: Some(px(
            logical.1 + (i64::from(p.top) - i64::from(native.1)) as f32 / scale
        )),
        width: Some(px(p.width as f32 / scale)),
        height: Some(px(p.height as f32 / scale)),
        animated: Some(false),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mixed_dpi_preserves_the_local_origin_of_a_secondary_display() {
        let p = Placement {
            left: -2200,
            top: 270,
            width: 1200,
            height: 900,
            dpi: 96,
        };
        let frame = screen_frame(p, (-2560, 120), (-1706., 80.), 1.5).unwrap();
        assert_eq!((frame.x, frame.y), (Some(px(-1466.)), Some(px(180.))));
        assert_eq!(
            (frame.width, frame.height),
            (Some(px(800.)), Some(px(600.)))
        );
        assert!(screen_frame(p, (0, 0), (0., 0.), 0.).is_none())
    }
}
