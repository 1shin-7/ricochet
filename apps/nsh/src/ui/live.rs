use super::{controls::*, media, settings, state::Ui};
use nsh_base::{radio, radio_group, theme};
use nsh_core::{
    desktop::WindowFrame, element::desktop::current_window, geometry::Axis, prelude::*,
};
use ricochet::application::{
    Command, Id, Target,
    capture::{Phase, eligible},
};

pub(super) fn size_button(ui: Ui) -> impl IntoElement {
    let compact = computed(move || ui.viewport.get().0 < 600.);
    dynamic(move || {
        let app = current_window();
        let expanded = !compact.get();
        let (icon, title) = if expanded {
            (Icon::Compact, i18n::compact_window())
        } else {
            (Icon::Expand, i18n::expand_window())
        };
        icon_button(
            icon,
            title,
            || false,
            move || {
                let (w, h) = if expanded {
                    let sz = app.state().map_or_else(
                        || {
                            let (w, h) = ui.viewport.get_untracked();
                            size(px(w), px(h))
                        },
                        |s| s.bounds.size,
                    );
                    ui.last_size.replace(Some((sz.width.0, sz.height.0)));
                    (452., sz.height.0.clamp(480., 720.))
                } else {
                    ui.last_size.replace(None).unwrap_or((1180., 810.))
                };
                app.set_bounds(WindowFrame {
                    width: Some(px(w)),
                    height: Some(px(h)),
                    ..Default::default()
                });
            },
        )
    })
}

fn candidates(ui: Ui, rows: Vec<Target>) -> impl IntoElement {
    let mut group = radio_group()
        .accessibility_label(i18n::available_windows())
        .axis(Axis::Vertical)
        .gap_2();
    for target in rows {
        let id = target.id;
        let selected = move || ui.picker.with(|p| p.selection()) == Some(id);
        let disabled = !eligible(&target);
        let subtitle = if disabled {
            i18n::no_process_window(target.pid)
        } else {
            format!(
                "PID {}  ·  {} × {}",
                target.pid, target.width, target.height
            )
        };
        let name = if target.title.trim().is_empty() {
            crate::TARGET_LABEL.to_owned()
        } else {
            target.title
        };
        let accessible = format!("{name}  {subtitle}");
        group = group.child(
            radio()
                .accessibility_label(accessible)
                .checked(selected)
                .disabled(disabled)
                .on_change(move |check: &bool| {
                    if *check {
                        ui.picker.update(|p| p.select(id))
                    }
                })
                .flex_row()
                .items_center()
                .p_3()
                .gap_3()
                .rounded_lg()
                .border_1()
                .border_color(move || {
                    if selected() {
                        theme().primary
                    } else {
                        theme().border
                    }
                })
                .bg(move || {
                    if selected() {
                        theme().accent
                    } else {
                        theme().card
                    }
                })
                .hover(|s| s.bg(|| theme().secondary))
                .focus_visible(|s| s.border_color(|| theme().ring))
                .child(glyph(Icon::Panel, 22., move || {
                    if disabled {
                        theme().input
                    } else {
                        theme().primary
                    }
                }))
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.))
                        .gap_1()
                        .child(
                            text(name)
                                .truncate()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(move || {
                                    if disabled {
                                        theme().muted_foreground
                                    } else {
                                        theme().foreground
                                    }
                                }),
                        )
                        .child(
                            text(subtitle)
                                .text_sm()
                                .text_color(|| theme().muted_foreground),
                        ),
                )
                .child(
                    text(move || {
                        if ui.session(id).is_some() {
                            i18n::added()
                        } else {
                            ""
                        }
                    })
                    .text_sm()
                    .text_color(|| theme().primary),
                )
                .child(choice_mark(selected)),
        )
    }
    group
}
pub fn picker(ui: Ui) -> impl IntoElement {
    // A modal focuses its first control. Keep the checked radio ahead of
    // all footer actions and keep its node mounted when arrow keys move.
    let rows = computed(move || {
        ui.picker.with(|p| match &p.phase {
            Phase::Choice { rows, .. } => Some(rows.clone()),
            _ => None,
        })
    });
    dynamic(move || {
        rows.get().map(|rows| {
            let attached = computed(move || {
                ui.picker
                    .with(|p| p.selection())
                    .is_some_and(|id| ui.session(id).is_some())
            });
            let animation = if nsh_core::element::reduce_motion() {
                nsh_core::ModalAnimation::None
            } else {
                nsh_core::ModalAnimation::Fade
            };
            nsh_base::dialog()
                .auto_focus(true)
                .animation(animation)
                .label(i18n::choose_capture_window())
                .on_cancel(move || ui.dismiss())
                .child(
                    view()
                        .flex_1()
                        .p_3()
                        .items_center()
                        .justify_center()
                        .bg(|| theme().chart_5.opacity(0.48))
                        .child(
                            card()
                                .w_full()
                                .max_w(px(480.))
                                .h(relative(0.8))
                                .max_h(px(432.))
                                .min_h(px(0.))
                                .gap_4()
                                .p_5()
                                .child(title(i18n::choose_window()))
                                .child(
                                    scroll().min_h(px(0.)).flex_1().child(
                                        view()
                                            .on_key_down(move |e: &nsh_core::KeyEvent| {
                                                if e.key.as_ref() == "Enter" && !e.repeat {
                                                    ui.confirm()
                                                }
                                            })
                                            .child(candidates(ui, rows)),
                                    ),
                                )
                                .child(rule())
                                .child(
                                    view()
                                        .flex_row()
                                        .items_center()
                                        .gap_2()
                                        .child(icon_button(
                                            Icon::Refresh,
                                            i18n::rescan(),
                                            || false,
                                            move || ui.scan(),
                                        ))
                                        .child(view().flex_1())
                                        .child(action(
                                            Icon::Close,
                                            i18n::cancel(),
                                            false,
                                            || false,
                                            move || ui.dismiss(),
                                        ))
                                        .child(dynamic(move || {
                                            action(
                                                Icon::Target,
                                                if attached.get() {
                                                    i18n::view_session()
                                                } else {
                                                    i18n::start_capture()
                                                },
                                                true,
                                                || false,
                                                move || ui.confirm(),
                                            )
                                        })),
                                ),
                        ),
                )
        })
    })
}

fn capture(ui: Ui) -> impl IntoElement {
    let state = computed(move || {
        ui.picker.with(|p| match p.phase {
            Phase::Scanning => (i18n::scanning(), true),
            Phase::Unavailable(_) => (i18n::rescan(), false),
            _ if ui.pending_live() => (i18n::connecting(), true),
            _ => (i18n::capture_window(), false),
        })
    });
    labeled_action(
        Icon::Target,
        move || state.get().0,
        true,
        move || state.get().1,
        move || ui.scan(),
    )
}

fn scan_error(ui: Ui) -> impl IntoElement {
    dynamic(move || {
        ui.picker.with(|p| match &p.phase {
            Phase::Unavailable(reason) => Some(
                text(reason.clone())
                    .text_sm()
                    .text_center()
                    .text_color(|| theme().destructive)
                    .number_of_lines(3u32),
            ),
            _ => None,
        })
    })
}

fn process_state(ui: Ui) -> View {
    view()
        .flex_row()
        .items_center()
        .gap_2()
        .child(view().size_2().rounded_full().bg(move || {
            ui.processes.with(|p| match p {
                Some(Ok(ids)) if !ids.is_empty() => theme().primary,
                Some(Err(_)) => theme().destructive,
                _ => theme().input,
            })
        }))
        .child(
            text(move || {
                ui.processes.with(|p| match p {
                    None => i18n::checking_processes().to_string(),
                    Some(Err(_)) => i18n::cannot_list_processes().into(),
                    Some(Ok(ids)) if ids.is_empty() => {
                        i18n::process_not_running(crate::TARGET_LABEL)
                    }
                    Some(Ok(ids)) => i18n::process_count(crate::TARGET_LABEL, ids.len()),
                })
            })
            .text_sm()
            .truncate()
            .min_w(px(0.))
            .text_color(|| theme().muted_foreground),
        )
}
fn sessions(ui: Ui, id: Id, small: bool) -> impl IntoElement {
    let choices = computed(move || {
        ui.sessions.with(|sessions| {
            sessions
                .iter()
                .filter(|(_, s)| s.live)
                .map(|(&id, s)| {
                    (
                        id,
                        format!(
                            "{}  ·  {}",
                            s.name,
                            if s.playing {
                                i18n::capturing()
                            } else {
                                i18n::paused()
                            }
                        ),
                    )
                })
                .collect::<Vec<_>>()
        })
    });
    view()
        .gap_3()
        .when(!small, |s| s.flex_row().items_center())
        .child(
            view()
                .min_w(px(0.))
                .gap_1()
                .when(!small, |v| v.flex_1())
                .child(dynamic(move || {
                    let rows = choices.get();
                    if rows.len() > 1 {
                        select_target(i18n::switch_session(), id, rows, move |id| ui.choose(id))
                            .into_element()
                    } else {
                        text(
                            rows.into_iter()
                                .next()
                                .map(|(_, s)| s)
                                .unwrap_or_else(|| i18n::connecting().into()),
                        )
                        .truncate()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(|| theme().foreground)
                        .into_element()
                    }
                }))
                .child(
                    text(move || {
                        ui.session(id)
                            .map(|_| i18n::overlay_status(ui.layers.status(id)))
                            .unwrap_or_default()
                    })
                    .text_sm()
                    .text_color(|| theme().muted_foreground),
                ),
        )
        .child(dynamic(move || {
            ui.session(id).map(|s| {
                let playing = s.playing;
                view()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(icon_button(
                        if playing { Icon::Pause } else { Icon::Start },
                        if playing {
                            i18n::pause_capture()
                        } else {
                            i18n::resume_capture()
                        },
                        || false,
                        move || ui.send(Command::Play(id, !playing)),
                    ))
                    .child(icon_button(
                        Icon::Stop,
                        i18n::stop_capture(),
                        || false,
                        move || ui.send(Command::Stop(id)),
                    ))
                    .child(icon_button(
                        Icon::Save,
                        i18n::export_current_frame(),
                        move || !s.can_export,
                        move || ui.export(id),
                    ))
            })
        }))
}
fn standby(ui: Ui) -> View {
    view()
        .flex_1()
        .min_h(px(0.))
        .items_center()
        .justify_center()
        .gap_5()
        .pb_6()
        .child(super::motion::reticle(false))
        .child(process_state(ui))
        .child(capture(ui))
        .child(scan_error(ui))
}

fn panel(ui: Ui, id: Id, narrow: bool) -> View {
    let preview = computed(move || ui.options(id).preview);
    view()
        .min_h(px(0.))
        .flex_1()
        .gap_4()
        .child(sessions(ui, id, narrow))
        .child(rule())
        .child(dynamic(move || {
            let visible = preview.get();
            let tools = view()
                .gap_2()
                .pb_4()
                .child(toggle(
                    i18n::live_preview(),
                    move || ui.options(id).preview,
                    move |v| ui.edit(id, |o| o.preview = v),
                ))
                .child(disclosure(
                    Icon::Target,
                    i18n::aim(),
                    settings::prediction_fields(ui, id),
                ))
                .child(disclosure(
                    Icon::Layers,
                    i18n::markers(),
                    settings::layer_fields(ui, id, false),
                ))
                .child(disclosure(
                    Icon::Live,
                    i18n::detection(),
                    media::readings(ui),
                ));
            let body = view().min_h(px(0.)).gap_4();
            if visible && !narrow {
                body.flex_row()
                    .flex_1()
                    .child(media::canvas(ui))
                    .child(scroll().min_h(px(0.)).w(px(310.)).child(tools))
                    .into_element()
            } else {
                scroll()
                    .flex_1()
                    .min_h(px(0.))
                    .child(
                        body.when(visible, |v| {
                            v.child(view().h(px(340.)).child(media::canvas(ui)))
                        })
                        .child(tools),
                    )
                    .into_element()
            }
        }))
}

pub fn workspace(ui: Ui, small: bool) -> impl IntoElement {
    dynamic(move || {
        let id = ui.selected.get();
        if id == 0 {
            return standby(ui);
        }
        let preview = computed(move || ui.options(id).preview);
        view().flex_1().min_h(px(0.)).items_center().child(
            view()
                .w_full()
                .flex_1()
                .min_h(px(0.))
                .gap_4()
                .max_w(move || px(if preview.get() { 1560. } else { 680. }))
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .child(super::motion::reticle(true))
                        .child(view().min_w(px(0.)).flex_1().child(process_state(ui)))
                        .child(capture(ui)),
                )
                .child(scan_error(ui))
                .child(panel(ui, id, small)),
        )
    })
}
