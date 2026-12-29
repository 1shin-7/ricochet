use super::{controls::*, settings, state::Ui};
use nsh_base::{button, theme, toolbar};
use nsh_core::{
    element::{ImageSrc, stored},
    prelude::*,
};
use ricochet::application::{Command, Cue, Id, LAB, REPLAY};

pub fn canvas(ui: Ui) -> impl IntoElement {
    let available = computed(move || ui.report.with(|r| r.image.is_some()));
    let lab = computed(move || ui.report.with(|r| r.lab.is_some()));
    let area = signal((0., 0.));
    view()
        .relative()
        .on_layout(move |b: &Bounds<Points>| area.set((b.size.width.0, b.size.height.0)))
        .flex_1()
        .min_h(px(0.))
        .min_w(px(0.))
        .rounded(|| theme().radius)
        .overflow_hidden()
        .bg(|| theme().chart_5)
        .items_center()
        .justify_center()
        .child(dynamic(move || {
            if lab.get() {
                super::lab::board(ui, area).into_element()
            } else if available.get() {
                image(move || {
                    ui.report
                        .with(|r| r.image.clone())
                        .unwrap_or_else(|| ImageSrc::rgba(1, 1, vec![0; 4]))
                })
                .w_full()
                .h_full()
                .object_fit(ResizeMode::Contain)
                .into_element()
            } else {
                view()
                    .items_center()
                    .gap_3()
                    .child(glyph(Icon::Image, 32., || theme().input))
                    .child(
                        text(i18n::waiting_for_a_frame())
                            .text_color(|| theme().muted_foreground.dark),
                    )
                    .into_element()
            }
        }))
        .child(dynamic(move || {
            (!lab.get()).then(|| {
                nsh_core::prelude::canvas(move || {
                    ui.report.with(|r| {
                        let Some(layer) = &r.layer else {
                            return Painter::new();
                        };
                        super::drawing::paint(&layer.marks, (r.width, r.height), area.get())
                    })
                })
                .absolute()
                .inset_0()
            })
        }))
}

pub fn legend() -> View {
    let mut list = view()
        .flex_row()
        .flex_wrap()
        .gap_3()
        .bg(|| theme().chart_5)
        .rounded_lg()
        .px_3()
        .py_2();
    for (color, caption) in [
        (theme().chart_1, i18n::trajectory()),
        (theme().chart_2, i18n::aim_guidance()),
        (theme().chart_3, i18n::waiting_for_platform()),
        (theme().chart_4, i18n::release_now()),
    ] {
        list = list.child(
            view()
                .gap_2()
                .flex_row()
                .items_center()
                .child(view().w(px(14.)).h(px(3.)).rounded_full().bg(color))
                .child(
                    text(caption)
                        .text_sm()
                        .text_color(|| theme().foreground.dark),
                ),
        )
    }
    list
}
fn metric(name: &'static str, value: impl Fn() -> String + 'static) -> View {
    view()
        .flex_row()
        .items_center()
        .gap_2()
        .justify_between()
        .child(label(name))
        .child(
            text(value)
                .text_sm()
                .text_color(|| theme().foreground)
                .font_weight(FontWeight::MEDIUM),
        )
}
pub fn diagnostics(ui: Ui) -> impl IntoElement {
    disclosure(Icon::Live, i18n::detection(), readings(ui))
}
pub fn readings(ui: Ui) -> impl IntoElement {
    let ready = computed(move || ui.report.with(|r| r.width != 0));
    let aligned = computed(move || {
        ui.id() != REPLAY || !ui.player.active() || ui.report.with(|r| ui.player.matches(r.us))
    });
    let field = move |format: fn(&super::state::Report) -> String| {
        move || {
            if aligned.get() {
                ui.report.with(format)
            } else {
                "—".to_owned()
            }
        }
    };
    dynamic(move || {
        ready.get().then(|| {
            view()
                .gap_3()
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .child(label(i18n::scene()))
                        .child(
                            text(field(|r| r.title.clone()))
                                .flex_1()
                                .text_right()
                                .truncate()
                                .text_sm()
                                .text_color(|| theme().primary),
                        ),
                )
                .child(metric(i18n::frame_size(), move || {
                    ui.report.with(|r| format!("{} × {}", r.width, r.height))
                }))
                .child(metric(
                    i18n::analysis_time(),
                    field(|r| format!("{:.2} ms", r.micros as f64 / 1000.)),
                ))
                .child(rule())
                .child(metric(
                    i18n::walls_targets(),
                    field(|r| format!("{} / {}", r.edges, r.targets)),
                ))
                .child(metric(
                    i18n::aim_angle(),
                    field(|r| r.heading.map_or_else(|| "—".into(), |n| format!("{n:.1}°"))),
                ))
                .child(metric(i18n::bounces(), field(|r| r.bounces.to_string())))
                .child(metric(
                    i18n::ammo_left(),
                    field(|r| r.ammo.map_or_else(|| "—".into(), |n| n.to_string())),
                ))
        })
    })
}
pub(super) fn timestamp(us: u64) -> String {
    format!(
        "{:02}:{:02}.{:03}",
        us / 60_000_000,
        us / 1_000_000 % 60,
        us / 1_000 % 1000
    )
}
fn nearby(cues: &[Cue], index: usize) -> &[Cue] {
    let passed = cues.partition_point(|c| c.index <= index);
    let start = passed.saturating_sub(3).min(cues.len().saturating_sub(5));
    &cues[start..(start + 5).min(cues.len())]
}
fn events(ui: Ui) -> impl IntoElement {
    // Track only the nearest events. A long recording never becomes a tree of per-frame controls.
    let slice = computed(move || {
        ui.timeline_epoch.get();
        let pos = ui.report.with(|r| r.position.0);
        ui.timeline.with(|cues| nearby(cues, pos).to_vec())
    });
    dynamic(move || {
        let rows = slice.get();
        if rows.is_empty() {
            return None;
        }
        let mut list = card()
            .gap_1()
            .child(section(Icon::Clock, i18n::nearby_events()));
        for cue in rows {
            let pos = cue.index;
            let selected = move || ui.report.with(|r| r.position.0 == pos);
            list = list.child(
                button()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .px_2()
                    .py_2()
                    .rounded_md()
                    .bg(move || {
                        if selected() {
                            theme().accent
                        } else {
                            theme().card
                        }
                    })
                    .hover(|s| s.bg(|| theme().secondary))
                    .focus_visible(|s| s.bg(|| theme().accent))
                    .on_press(move || ui.send(Command::Seek(REPLAY, pos)))
                    .child(glyph(Icon::Start, 12., || theme().primary))
                    .child(
                        text(timestamp(cue.us))
                            .text_sm()
                            .text_color(|| theme().primary),
                    )
                    .child(
                        text(cue.label)
                            .text_sm()
                            .flex_1()
                            .truncate()
                            .text_color(|| theme().foreground),
                    ),
            )
        }
        Some(list)
    })
}
fn inspector(ui: Ui, id: Id, small: bool) -> impl IntoElement {
    let dump = computed(move || ui.report.with(|r| r.position.1 > 0));
    scroll()
        .min_h(px(0.))
        .when(small, |v| v.flex_1())
        .when(!small, |v| v.w(px(324.)))
        .child(
            view()
                .gap_3()
                .pb_3()
                .when(id == LAB, |v| v.child(super::lab::controls(ui)))
                .when(id != LAB, |v| v.child(diagnostics(ui)))
                .when(id == REPLAY, |v| v.child(events(ui)))
                .child(dynamic(move || {
                    let model = id != LAB && dump.get();
                    view()
                        .gap_3()
                        .child(disclosure(
                            Icon::Layers,
                            i18n::markers(),
                            settings::layer_fields(ui, id, model),
                        ))
                        .when(id == LAB || !dump.get(), |v| {
                            v.child(disclosure(
                                Icon::Target,
                                i18n::aim(),
                                settings::prediction_fields(ui, id),
                            ))
                        })
                })),
        )
}

/// A model seek costs one render. Keep at most one intermediate request in
/// flight, then send the pointer-up position even if that render is late.
fn model_rail(
    ui: Ui,
    id: Id,
    max: impl Fn() -> f64 + Copy + 'static,
    current: impl Fn() -> f64 + Copy + 'static,
) -> impl IntoElement {
    let pending = stored(None::<usize>);
    rail(
        i18n::replay_frame(),
        max,
        current,
        move |v| {
            let target = v.round() as usize;
            let displayed = current().round() as usize;
            pending.with(|sent| {
                if sent.is_none_or(|frame| frame == displayed) && target != displayed {
                    *sent = Some(target);
                    ui.send(Command::Seek(id, target));
                }
            });
        },
        move |v| {
            let target = v.round() as usize;
            if pending.replace(None) != Some(target) {
                ui.send(Command::Seek(id, target))
            }
        },
    )
}
fn timeline(ui: Ui, id: Id) -> impl IntoElement {
    let length = computed(move || ui.report.with(|r| r.position.1));
    dynamic(move || {
        let count = length.get();
        let bar = if count > 1 {
            model_rail(
                ui,
                id,
                move || (count - 1) as f64,
                move || ui.report.with(|r| r.position.0 as f64),
            )
            .into_element()
        } else {
            return None;
        };
        Some(
            view()
                .flex_row()
                .items_center()
                .gap_3()
                .h(px(21.))
                .px_2()
                .child(bar)
                .child(
                    text(move || {
                        if id != LAB {
                            ui.report
                                .with(|r| format!("{} / {count}", r.position.0 + 1))
                        } else {
                            ui.report.with(|r| timestamp(r.us))
                        }
                    })
                    .text_sm()
                    .text_color(|| theme().muted_foreground),
                ),
        )
    })
}
fn playback(ui: Ui, id: Id, compact_lab: bool) -> impl IntoElement {
    let visible = computed(move || {
        ui.session(id)
            .is_some_and(|s| s.can_seek || s.can_step || s.can_rewind)
    });
    dynamic(move || {
        visible.get().then(|| {
            view().gap_1().child(timeline(ui, id)).child(
                toolbar()
                    .accessibility_label(i18n::playback_controls())
                    .flex_row()
                    .items_center()
                    .gap_1()
                    .child(dynamic(move || {
                        ui.session(id).filter(|s| s.can_seek).map(|_| {
                            icon_button(
                                Icon::Reset,
                                i18n::go_to_start(),
                                || false,
                                move || ui.send(Command::Seek(id, 0)),
                            )
                        })
                    }))
                    .child(icon_button(
                        Icon::Previous,
                        i18n::previous_frame(),
                        move || !ui.session(id).is_some_and(|s| s.can_rewind),
                        move || ui.send(Command::Step(id, -1)),
                    ))
                    .child(dynamic(move || {
                        let playing = ui.session(id).is_some_and(|s| s.playing);
                        icon_button(
                            if playing { Icon::Pause } else { Icon::Start },
                            if playing { i18n::pause() } else { i18n::play() },
                            move || !playing && !ui.session(id).is_some_and(|s| s.can_step),
                            move || ui.send(Command::Play(id, !playing)),
                        )
                    }))
                    .child(icon_button(
                        Icon::Next,
                        i18n::next_frame(),
                        move || !ui.session(id).is_some_and(|s| s.can_step),
                        move || ui.send(Command::Step(id, 1)),
                    ))
                    .child(view().flex_1())
                    .when(compact_lab, |v| v.child(super::lab::shot_buttons(ui)))
                    .when(id != LAB, |v| {
                        v.child(
                            text(move || ui.report.with(|r| timestamp(r.us)))
                                .text_sm()
                                .text_color(|| theme().primary)
                                .pr_2(),
                        )
                    }),
            )
        })
    })
}
fn samples(ui: Ui) -> impl IntoElement {
    dynamic(move || {
        let rows = lastwar::event_ricochet::laboratory::COURSES
            .iter()
            .enumerate()
            .map(|(i, &(key, name))| (i as Id, i18n::course(key, name).to_owned()))
            .collect();
        select_target(i18n::lab_level(), ui.sample.get() as Id, rows, move |id| {
            ui.load_sample(id as usize)
        })
    })
}

fn empty(ui: Ui) -> impl IntoElement {
    view()
        .flex_1()
        .justify_center()
        .items_center()
        .gap_5()
        .child(glyph(Icon::Open, 56., || theme().primary))
        .child(action(
            Icon::Open,
            i18n::open_file(),
            true,
            || false,
            move || ui.pick(),
        ))
}

pub fn workspace(ui: Ui, lab: bool, small: bool) -> impl IntoElement {
    dynamic(move || {
        if !lab && ui.player.active() {
            super::player::workspace(ui, small).into_element()
        } else {
            models(ui, lab, small).into_element()
        }
    })
}
fn models(ui: Ui, lab: bool, small: bool) -> impl IntoElement {
    let id = if lab { LAB } else { REPLAY };
    let inspector_open = signal(false);
    let loaded = computed(move || lab || ui.session(id).is_some() || ui.pending.get() == Some(id));
    view()
        .flex_1()
        .min_h(px(0.))
        .min_w(px(0.))
        .gap_3()
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .child(title(if lab { i18n::lab() } else { i18n::replay() }))
                .when(lab, |v| {
                    v.child(view().flex_1().max_w(px(246.)).child(samples(ui)))
                })
                .when(!lab, |v| {
                    v.child(
                        text(move || ui.session(id).map_or_else(String::new, |s| s.name))
                            .flex_1()
                            .min_w(px(0.))
                            .truncate()
                            .text_sm()
                            .text_color(|| theme().muted_foreground),
                    )
                })
                .child(dynamic(move || {
                    loaded.get().then(|| {
                        view()
                            .flex_row()
                            .gap_1()
                            .when(!lab, |v| {
                                v.child(icon_button(
                                    Icon::Open,
                                    i18n::open_file(),
                                    || false,
                                    move || ui.pick(),
                                ))
                            })
                            .child(icon_button(
                                Icon::Save,
                                i18n::export_current_frame(),
                                move || !ui.session(id).is_some_and(|s| s.can_export),
                                move || ui.export(id),
                            ))
                            .when(small, |v| {
                                v.child(dynamic(move || {
                                    let open = inspector_open.get();
                                    icon_button(
                                        if open { Icon::Image } else { Icon::Layers },
                                        if open {
                                            i18n::view_frame()
                                        } else {
                                            i18n::analysis_and_layers()
                                        },
                                        || false,
                                        move || inspector_open.set(!open),
                                    )
                                }))
                            })
                            .when(!lab, |v| {
                                v.child(icon_button(
                                    Icon::Close,
                                    i18n::close_file(),
                                    || false,
                                    move || ui.send(Command::Stop(id)),
                                ))
                            })
                    })
                })),
        )
        .child(dynamic(move || {
            if !loaded.get() {
                return empty(ui).into_element();
            }
            let panel = small && inspector_open.get();
            view()
                .flex_1()
                .min_h(px(0.))
                .gap_3()
                .child(
                    view()
                        .flex_1()
                        .min_h(px(0.))
                        .flex_row()
                        .gap_4()
                        .when(!panel, |v| {
                            v.child(
                                view()
                                    .flex_1()
                                    .min_h(px(0.))
                                    .min_w(px(0.))
                                    .gap_2()
                                    .child(canvas(ui))
                                    .child(legend()),
                            )
                        })
                        .when(!small || panel, |v| v.child(inspector(ui, id, small))),
                )
                .child(playback(ui, id, lab && small && !panel))
                .into_element()
        }))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nearest_events_follow_scrubbing_backwards_and_stop_at_recording_boundaries() {
        let cues = (0..12)
            .map(|n| Cue {
                index: n * 10,
                us: n as u64 * 2000,
                label: String::new(),
            })
            .collect::<Vec<_>>();
        let at = |i| nearby(&cues, i).iter().map(|c| c.index).collect::<Vec<_>>();
        assert_eq!(at(110), [70, 80, 90, 100, 110]);
        assert_eq!(at(51), [30, 40, 50, 60, 70]);
        assert_eq!(at(0), [0, 10, 20, 30, 40]);
        assert_eq!(nearby(&cues[..2], 11).len(), 2);
        assert!(nearby(&[], 123).is_empty());
    }
}
