use super::{controls::*, preferences::Mode, state::Ui};
use lastwar::targeting::Priority;
use nsh_base::{button, radio, radio_group, tab, tabs, theme};
use nsh_core::{geometry::Axis, prelude::*};
use ricochet::application::Id;

pub fn prediction_fields(ui: Ui, id: Id) -> View {
    view()
        .gap_4()
        .child(radios(
            i18n::target_selection(),
            [i18n::widest_margin(), i18n::nearest()],
            move || ui.options(id).policy.nearest as usize,
            move |i| ui.edit(id, |o| o.policy.nearest = i == 1),
        ))
        .child(radios(
            i18n::bounce_preference(),
            [i18n::fewer(), i18n::more(), i18n::maximum()],
            move || match ui.options(id).policy.priority {
                Priority::Fewer => 0,
                Priority::More => 1,
                Priority::Full => 2,
            },
            move |i| {
                ui.edit(id, |o| {
                    o.policy.priority = [Priority::Fewer, Priority::More, Priority::Full][i]
                })
            },
        ))
        .child(rule())
        .child(reflections(ui, id))
}

pub fn layer_fields(ui: Ui, id: Id, model: bool) -> View {
    let advice = computed(move || ui.options(id).advice);
    view()
        .gap_1()
        .child(toggle(
            i18n::predicted_path(),
            move || ui.options(id).lines,
            move |v| ui.edit(id, |o| o.lines = v),
        ))
        .child(toggle(
            i18n::show_path_at_release(),
            move || ui.options(id).shots,
            move |v| ui.edit(id, |o| o.shots = v),
        ))
        .child(toggle(
            i18n::hide_prediction_during_flight(),
            move || ui.options(id).hide_when_firing,
            move |v| ui.edit(id, |o| o.hide_when_firing = v),
        ))
        .child(toggle(
            i18n::aim_guidance(),
            move || ui.options(id).advice,
            move |v| ui.edit(id, |o| o.advice = v),
        ))
        .child(dynamic(move || {
            advice.get().then(|| {
                toggle(
                    i18n::platform_release_zone(),
                    move || ui.options(id).positions,
                    move |v| ui.edit(id, |o| o.positions = v),
                )
            })
        }))
        .when(!model, |s| {
            s.child(rule())
                .child(toggle(
                    i18n::target_markers(),
                    move || ui.options(id).targets,
                    move |v| ui.edit(id, |o| o.targets = v),
                ))
                .child(toggle(
                    i18n::wall_outlines(),
                    move || ui.options(id).walls,
                    move |v| ui.edit(id, |o| o.walls = v),
                ))
        })
}

fn swatch(dark: bool) -> View {
    let role = move |c: AdaptiveColor| if dark { c.dark } else { c.light };
    view()
        .flex_1()
        .bg(move || role(theme().background))
        .gap_1()
        .p_2()
        .child(view().h_2().rounded_sm().bg(move || role(theme().primary)))
        .child(
            view()
                .flex_1()
                .rounded_sm()
                .bg(move || role(theme().card))
                .border_1()
                .border_color(move || role(theme().border)),
        )
}
fn appearance(ui: Ui) -> View {
    let mut modes = radio_group()
        .accessibility_label(i18n::color_mode())
        .axis(Axis::Horizontal)
        .flex_row()
        .flex_wrap()
        .gap_3();
    for (mode, name) in [
        (Mode::System, i18n::system()),
        (Mode::Light, i18n::light()),
        (Mode::Dark, i18n::dark()),
    ] {
        let selected = move || ui.prefs.get().mode == mode;
        let sample = view()
            .flex_row()
            .h(px(64.))
            .rounded_md()
            .overflow_hidden()
            .when(mode != Mode::Dark, |v| v.child(swatch(false)))
            .when(mode != Mode::Light, |v| v.child(swatch(true)));
        modes = modes.child(
            radio()
                .checked(selected)
                .accessibility_label(name)
                .on_change(move |checked: &bool| {
                    if *checked {
                        ui.appearance(mode)
                    }
                })
                .flex_1()
                .min_w(px(104.))
                .rounded(|| theme().radius)
                .p_2()
                .gap_2()
                .border_1()
                .bg(move || {
                    if selected() {
                        theme().accent
                    } else {
                        theme().card
                    }
                })
                .border_color(move || {
                    if selected() {
                        theme().primary
                    } else {
                        theme().border
                    }
                })
                .hover(|s| s.bg(|| theme().secondary))
                .focus_visible(|s| s.border_color(|| theme().ring))
                .child(sample)
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .justify_center()
                        .gap_2()
                        .child(choice_mark(selected))
                        .child(text(name).text_sm().text_color(move || {
                            if selected() {
                                theme().accent_foreground
                            } else {
                                theme().foreground
                            }
                        })),
                ),
        )
    }
    card()
        .child(section(Icon::Panel, i18n::color_mode()))
        .child(modes)
}

fn sections() -> [(&'static str, Icon); 3] {
    [
        (i18n::aim(), Icon::Target),
        (i18n::markers(), Icon::Layers),
        (i18n::appearance(), Icon::Panel),
    ]
}
fn menu(ui: Ui) -> impl IntoElement {
    let mut anchors = tabs()
        .orientation(Axis::Horizontal)
        .flex_row()
        .accessibility_label(i18n::settings_categories())
        .gap_2()
        .indicator_style(|s| s.bottom(px(0.)).h(px(2.)).bg(|| theme().primary));
    for (i, (name, icon)) in sections().into_iter().enumerate() {
        let current = move || ui.sector.get() == i;
        let ink = move || {
            if current() {
                theme().primary
            } else {
                theme().muted_foreground
            }
        };
        anchors = anchors.child(
            tab()
                .selected(current)
                .accessibility_label(name)
                .on_press(move |_: &()| ui.sector.set(i))
                .py_3()
                .px_3()
                .rounded_lg()
                .flex_row()
                .items_center()
                .gap_2()
                .border_1()
                .border_color(transparent_black())
                .focus_visible(|s| s.border_color(|| theme().ring))
                .hover(|s| s.bg(|| theme().secondary))
                .child(glyph(icon, 16., ink))
                .child(text(name).text_sm().text_color(ink)),
        )
    }
    anchors
}
fn index(ui: Ui, details: Signal<bool>) -> impl IntoElement {
    let mut list = card().gap_1().p_2();
    for (i, (name, icon)) in sections().into_iter().enumerate() {
        list = list.child(
            button()
                .accessibility_label(name)
                .flex_row()
                .items_center()
                .justify_between()
                .on_press(move || {
                    ui.sector.set(i);
                    details.set(true)
                })
                .p_3()
                .rounded_md()
                .hover(|s| s.bg(|| theme().secondary))
                .focus_visible(|s| s.bg(|| theme().accent))
                .child(section(icon, name))
                .child(
                    view()
                        .rotate(deg(-90.))
                        .child(glyph(Icon::Chevron, 16., || theme().muted_foreground)),
                ),
        )
    }
    scroll().flex_1().min_h(px(0.)).child(list)
}
fn panel(ui: Ui) -> impl IntoElement {
    scroll().flex_1().min_h(px(0.)).min_w(px(0.)).child(
        view()
            .gap_4()
            .pb_4()
            .max_w(px(710.))
            .child(dynamic(move || match ui.sector.get() {
                0 => view()
                    .gap_3()
                    .child(label(i18n::session_settings()))
                    .child(card().child(prediction_fields(ui, 0))),
                1 => view()
                    .gap_3()
                    .child(label(i18n::session_settings()))
                    .child(card().child(layer_fields(ui, 0, false)))
                    .child(
                        card()
                            .child(section(Icon::Image, i18n::live_capture()))
                            .child(toggle(
                                i18n::show_live_preview(),
                                move || ui.options(0).preview,
                                move |v| ui.edit(0, |o| o.preview = v),
                            )),
                    ),
                _ => appearance(ui),
            })),
    )
}
pub fn workspace(ui: Ui, small: bool) -> impl IntoElement {
    let details = signal(false);
    view()
        .flex_1()
        .min_h(px(0.))
        .gap_4()
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .child(dynamic(move || {
                    details.get().then(|| {
                        icon_button(
                            Icon::Back,
                            i18n::back_to_settings(),
                            || false,
                            move || details.set(false),
                        )
                    })
                }))
                .child(dynamic(move || {
                    title(if small && details.get() {
                        sections()[ui.sector.get()].0
                    } else {
                        i18n::settings()
                    })
                })),
        )
        .child(dynamic(move || {
            let err = ui.preference_error.get();
            (!err.is_empty()).then(|| text(err).text_sm().text_color(|| theme().destructive))
        }))
        .child(dynamic(move || {
            if small && !details.get() {
                index(ui, details).into_element()
            } else {
                view()
                    .flex_1()
                    .min_h(px(0.))
                    .gap_4()
                    .w_full()
                    .max_w(px(730.))
                    .when(!small, |v| v.child(menu(ui)))
                    .child(dynamic(move || {
                        ui.sector.get();
                        super::motion::enter(panel(ui))
                    }))
                    .into_element()
            }
        }))
}
