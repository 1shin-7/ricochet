//! NSH owns keyboard, focus and selection. The unstyled controls share this theme.
use super::state::Ui;
use nsh_base::{
    SelectEntry, SelectItem, SliderValue, button, number_input, radio, radio_group, select, slider,
    switch, theme, tooltip,
};
use nsh_core::{
    element::{AdaptiveColor, ImageSrc, View},
    geometry::Axis,
    prelude::*,
};
use ricochet::application::Id;

#[derive(Clone, Copy, PartialEq)]
pub enum Icon {
    Live,
    Lab,
    Replay,
    Settings,
    Refresh,
    Start,
    Pause,
    Stop,
    Previous,
    Next,
    Open,
    Save,
    Chevron,
    Compact,
    Expand,
    Target,
    Clock,
    Image,
    Panel,
    Layers,
    Reset,
    Close,
    Back,
    Volume,
    Muted,
}
impl Icon {
    // The longest contour controls how far the dashed stroke travels.
    pub(super) fn stroke(self) -> (&'static str, f32) {
        match self {
            Self::Live => (
                "M19.5 12A7.5 7.5 0 1 1 4.5 12A7.5 7.5 0 1 1 19.5 12M12 2v5m0 10v5M2 12h5m10 0h5",
                49.,
            ),
            Self::Lab => (
                "M8 3H16M9 3V10L4 19Q3 21 6 21H18Q21 21 20 19L15 10V3M8 14H16",
                54.,
            ),
            Self::Replay => ("M3 11A9 9 0 1 1 5 18M3 5V11H9M12 7V12L15 14", 53.),
            Self::Settings => (
                "M3 6H7M11 6H21M3 18H7M11 18H21M3 12H13M17 12H21M7 6A2 2 0 1 0 11 6A2 2 0 1 0 7 6M13 12A2 2 0 1 0 17 12A2 2 0 1 0 13 12M7 18A2 2 0 1 0 11 18A2 2 0 1 0 7 18",
                14.,
            ),
            Self::Stop => (
                "M7 5H17Q19 5 19 7V17Q19 19 17 19H7Q5 19 5 17V7Q5 5 7 5Z",
                57.,
            ),
            Self::Target => (
                "M3 9V4H8M16 4H21V9M21 15V20H16M8 20H3V15M16 12A4 4 0 1 1 8 12A4 4 0 1 1 16 12",
                27.,
            ),
            Self::Clock => ("M21 12A9 9 0 1 1 3 12A9 9 0 1 1 21 12M12 7v5l3 2", 58.),
            Self::Image => (
                "M5 4H19Q21 4 21 6V18Q21 20 19 20H5Q3 20 3 18V6Q3 4 5 4ZM4 19L10 13L13 16L17 11L21 16M9 9A1 1 0 1 1 7 9A1 1 0 1 1 9 9",
                68.,
            ),
            Self::Panel => (
                "M4 4H20Q22 4 22 6V16Q22 18 20 18H4Q2 18 2 16V6Q2 4 4 4ZM8 21h8m-4-3v3",
                68.,
            ),
            Self::Refresh => (
                "M3 10a9 9 0 0 1 15-5l2.5 3M21 3v6h-6M21 14A9 9 0 0 1 6 19l-2.5-3M3 21v-6h6",
                28.,
            ),
            Self::Start => ("M6 4v16l14-8Z", 50.),
            Self::Pause => ("M8 5v14m8-14v14", 15.),
            Self::Previous => ("M5 5v14M18 5 8 12l10 7Z", 41.),
            Self::Next => ("M19 5v14M6 5l10 7-10 7Z", 41.),
            Self::Open => (
                "M3 19V5a1 1 0 0 1 1-1h6l3 3h6a1 1 0 0 1 1 1v2M3 19l3-8h16l-3 8Z",
                51.,
            ),
            Self::Save => ("M12 3v12m-5-5 5 5 5-5M4 15v5h16v-5", 29.),
            Self::Chevron => ("m6 9 6 6 6-6", 18.),
            Self::Compact => ("M8 3v5H3m18 0h-5V3M3 16h5v5m8 0v-5h5", 11.),
            Self::Expand => ("M3 9V3h6m6 0h6v6M3 15v6h6m6 0h6v-6", 13.),
            Self::Layers => ("m12 3 10 5-10 5L2 8Zm-10 9 10 5 10-5M2 16l10 5 10-5", 47.),
            Self::Reset => ("M3 4v6h6M3 10a9 9 0 1 1 2 8", 52.),
            Self::Volume => (
                "M3 9h4l5-4v14l-5-4H3ZM15 9a4 4 0 0 1 0 6M18 6a8 8 0 0 1 0 12",
                44.,
            ),
            Self::Muted => ("M3 9h4l5-4v14l-5-4H3ZM16 9l6 6m0-6-6 6", 44.),
            Self::Back => ("M20 12H4l7-7M4 12l7 7", 27.),
            Self::Close => ("m6 6 12 12M6 18 18 6", 18.),
        }
    }
    fn markup(self) -> String {
        let path = self.stroke().0;
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="{path}"/></svg>"#
        )
    }
}
pub fn app_icon(size: f32) -> impl IntoElement {
    const MARK: &str = include_str!(concat!(env!("OUT_DIR"), "/launcher.svg"));
    image(ImageSrc::svg_markup(MARK)).size(px(size))
}

pub fn glyph(
    icon: Icon,
    size: f32,
    tint: impl Fn() -> AdaptiveColor + 'static,
) -> impl IntoElement {
    image(ImageSrc::svg_markup(&icon.markup()))
        .size(px(size))
        .tint_color(tint)
}
pub fn title(value: &'static str) -> impl IntoElement {
    text(value)
        .text_xl()
        .font_weight(FontWeight::BOLD)
        .text_color(|| theme().foreground)
}
pub fn label(value: &'static str) -> impl IntoElement {
    text(value)
        .text_sm()
        .text_color(|| theme().muted_foreground)
}
pub fn section(icon: Icon, value: &'static str) -> impl IntoElement {
    view()
        .flex_row()
        .items_center()
        .gap_2()
        .child(glyph(icon, 18., || theme().primary))
        .child(
            text(value)
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(|| theme().foreground),
        )
}
pub fn card() -> View {
    view()
        .bg(|| theme().card)
        .rounded(|| theme().radius)
        .border_1()
        .border_color(|| theme().border)
        .p_4()
        .gap_3()
        .min_w(px(0.))
}
pub fn rule() -> View {
    view().h(px(1.)).bg(|| theme().border)
}
pub fn icon_button(
    icon: Icon,
    name: &'static str,
    disabled: impl Fn() -> bool + Copy + 'static,
    call: impl Fn() + 'static,
) -> impl IntoElement {
    let ink = move || {
        if disabled() {
            theme().muted_foreground.opacity(0.4)
        } else {
            theme().foreground
        }
    };
    let (symbol, animate) = super::motion::action_icon(icon, 18., ink);
    button()
        .accessibility_label(name)
        .disabled(disabled)
        .size_9()
        .items_center()
        .justify_center()
        .rounded(|| theme().radius)
        .border_1()
        .border_color(transparent_black())
        .hover(|s| s.bg(|| theme().secondary))
        .transition_colors()
        .active(|s| s.bg(|| theme().muted))
        .focus_visible(|s| s.border_color(|| theme().ring))
        .on_press(move || {
            animate();
            call();
        })
        .child(symbol)
        .tooltip(
            tooltip()
                .placement(Placement::Bottom)
                .rounded_md()
                .px_2()
                .py_1()
                .bg(|| theme().popover)
                .border_1()
                .border_color(|| theme().border)
                .child(
                    text(name)
                        .text_sm()
                        .text_color(|| theme().popover_foreground),
                ),
        )
}
pub fn action(
    icon: Icon,
    name: &'static str,
    primary: bool,
    disabled: impl Fn() -> bool + Copy + 'static,
    call: impl Fn() + 'static,
) -> impl IntoElement {
    labeled_action(icon, move || name, primary, disabled, call)
}

pub fn labeled_action(
    icon: Icon,
    name: impl Fn() -> &'static str + Copy + 'static,
    primary: bool,
    disabled: impl Fn() -> bool + Copy + 'static,
    call: impl Fn() + 'static,
) -> impl IntoElement {
    let ink = move || {
        if disabled() {
            theme().muted_foreground
        } else if primary {
            theme().primary_foreground
        } else {
            theme().foreground
        }
    };
    let (symbol, animate) = super::motion::action_icon(icon, 16., ink);
    button()
        .accessibility_label(move || SharedString::from(name()))
        .disabled(disabled)
        .on_press(move || {
            animate();
            call();
        })
        .flex_row()
        .items_center()
        .justify_center()
        .gap_2()
        .px_4()
        .py_2p5()
        .rounded(|| theme().radius)
        .border_1()
        .border_color(transparent_black())
        .focus_visible(|s| s.border_color(|| theme().ring))
        .bg(move || {
            if primary && !disabled() {
                theme().primary
            } else {
                theme().secondary
            }
        })
        .transition_colors()
        .hover(|s| s.brightness(1.08))
        .active(|s| s.brightness(0.94))
        .child(symbol)
        .child(
            text(name)
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(ink),
        )
}
pub fn disclosure(icon: Icon, name: &'static str, body: impl IntoElement) -> impl IntoElement {
    let open = signal(false);
    nsh_base::collapsible()
        .open(open)
        .reveal(|| !nsh_core::element::reduce_motion())
        .child(
            button()
                .accessibility_label(name)
                .accessibility_state(move || nsh_core::AccessibilityState {
                    expanded: Some(open.get()),
                    ..Default::default()
                })
                .on_press(move || open.set(!open.get_untracked()))
                .flex_row()
                .items_center()
                .gap_2()
                .py_3()
                .px_2()
                .rounded(|| theme().radius)
                .border_1()
                .border_color(transparent_black())
                .hover(|s| s.bg(|| theme().secondary))
                .focus_visible(|s| s.border_color(|| theme().ring))
                .child(section(icon, name))
                .child(view().flex_1())
                .child(
                    view()
                        .transition_transform()
                        .rotate(move || deg(if open.get() { 180. } else { 0. }))
                        .child(glyph(Icon::Chevron, 16., || theme().muted_foreground)),
                ),
        )
        .content(
            view()
                .p_3()
                .bg(|| theme().card)
                .rounded(|| theme().radius)
                .child(body),
        )
}

pub fn toggle(
    name: &'static str,
    value: impl Fn() -> bool + Copy + 'static,
    change: impl Fn(bool) + 'static,
) -> impl IntoElement {
    switch()
        .accessibility_label(name)
        .checked(value)
        .on_change(move |v: &bool| change(*v))
        .flex_row_reverse()
        .items_center()
        .justify_between()
        .gap_2()
        .py_2()
        .rounded_md()
        .border_1()
        .border_color(transparent_black())
        .focus_visible(|s| s.border_color(|| theme().ring))
        .track_style(|s| {
            s.w(px(38.))
                .p(px(3.))
                .rounded_full()
                .bg(|| theme().muted)
                .transition_colors()
                .checked(|s| s.bg(|| theme().primary))
        })
        .thumb_style(|s| {
            s.size(px(16.))
                .rounded_full()
                .bg(|| theme().card)
                .transition_transform()
                .checked(|s| s.translate_x(px(16.)).bg(|| theme().primary_foreground))
        })
        .child(text(name).text_sm().text_color(|| theme().foreground))
}
/// Native radio owns selection and keyboard navigation. This is only the
/// shared indicator used by text, appearance and window choices.
pub fn choice_mark(checked: impl Fn() -> bool + Copy + 'static) -> View {
    view()
        .size(px(14.))
        .rounded_full()
        .items_center()
        .justify_center()
        .border_1()
        .border_color(move || {
            if checked() {
                theme().primary
            } else {
                theme().input
            }
        })
        .child(
            view()
                .size_2()
                .rounded_full()
                .bg(|| theme().primary)
                .opacity(move || if checked() { 1f32 } else { 0. }),
        )
}
pub fn select_target(
    label: &'static str,
    id: Id,
    rows: Vec<(Id, String)>,
    choose: impl Fn(Id) + 'static,
) -> impl IntoElement {
    let name = rows
        .iter()
        .find(|(i, _)| *i == id)
        .map(|(_, n)| n.clone())
        .unwrap_or_else(|| label.to_owned());
    let items = rows
        .into_iter()
        .map(|(i, label)| SelectItem::new(i.to_string(), label))
        .collect::<Vec<_>>();
    select()
        .items(items)
        .value(Some(SharedString::from(id.to_string())))
        .accessibility_label(label)
        .offset(px(4.))
        .on_change(move |value: &Option<SharedString>| {
            if let Some(id) = value.as_ref().and_then(|v| v.parse().ok()) {
                choose(id)
            }
        })
        .popup_style(|s| {
            s.p_1()
                .rounded(|| theme().radius)
                .border_1()
                .border_color(|| theme().border)
                .bg(|| theme().popover)
                .text_color(|| theme().popover_foreground)
                .shadow_md()
        })
        .item_class("rounded-md focus:bg-accent selected:font-medium")
        .trigger(
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .py_2()
                .px_3()
                .rounded_md()
                .border_1()
                .border_color(|| theme().input)
                .hover(|s| s.bg(|| theme().secondary))
                .child(
                    text(name)
                        .text_sm()
                        .flex_1()
                        .truncate()
                        .text_color(|| theme().foreground),
                )
                .child(glyph(Icon::Chevron, 16., || theme().muted_foreground)),
        )
        .render_item(|item: &SelectEntry| {
            view()
                .px_3()
                .py_2()
                .child(text(item.title.clone()).text_sm().truncate())
        })
}

pub fn radios<const N: usize>(
    name: &'static str,
    choices: [&'static str; N],
    value: impl Fn() -> usize + Copy + 'static,
    change: impl Fn(usize) + Copy + 'static,
) -> impl IntoElement {
    let mut buttons = radio_group()
        .accessibility_label(name)
        .axis(Axis::Horizontal)
        .flex_row()
        .flex_wrap()
        .gap_2();
    for (i, item) in choices.into_iter().enumerate() {
        let checked = move || value() == i;
        buttons = buttons.child(
            radio()
                .accessibility_label(item)
                .checked(checked)
                .on_change(move |v: &bool| {
                    if *v {
                        change(i)
                    }
                })
                .flex_row()
                .items_center()
                .gap_2()
                .rounded_md()
                .py_2()
                .px_2()
                .border_1()
                .border_color(move || {
                    if checked() {
                        theme().primary
                    } else {
                        theme().border
                    }
                })
                .bg(move || {
                    if checked() {
                        theme().accent
                    } else {
                        theme().card
                    }
                })
                .hover(|s| s.bg(|| theme().secondary))
                .focus_visible(|s| s.border_color(|| theme().ring))
                .child(choice_mark(checked))
                .child(text(item).text_sm().text_color(move || {
                    if checked() {
                        theme().accent_foreground
                    } else {
                        theme().foreground
                    }
                })),
        )
    }
    view().gap_2().child(label(name)).child(buttons)
}
/// Drag updates are separate from commits so model, video and numeric controls can budget their work independently.
pub fn rail(
    name: &'static str,
    max: impl Fn() -> f64 + Copy + 'static,
    value: impl Fn() -> f64 + Copy + 'static,
    drag: impl Fn(f64) + 'static,
    commit: impl Fn(f64) + Copy + 'static,
) -> impl IntoElement {
    let draft = signal(None::<f64>);
    slider()
        .flex_1()
        .flex_row()
        .items_center()
        .accessibility_label(name)
        .min(0.)
        .max(max)
        .step(1.)
        // While the thumb is held, decoded frames must not move it back.
        .value(move || SliderValue::Single(draft.get().unwrap_or_else(value)))
        .on_change(move |v: &SliderValue| {
            draft.set(Some(v.end()));
            drag(v.end())
        })
        .on_change_end(move |v: &SliderValue| {
            draft.set(None);
            commit(v.end())
        })
        .track_style(|s| {
            s.h(px(6.))
                .flex_1()
                .px(px(8.))
                .rounded_full()
                .bg(|| theme().muted)
        })
        .indicator_style(|s| s.h_full())
        .range_style(|s| s.ml(-px(8.)).rounded_full().bg(|| theme().primary))
        .thumb_style(|s| {
            s.size(px(15.))
                .rounded_full()
                .bg(|| theme().primary)
                .border_2()
                .border_color(|| theme().card)
        })
}
pub fn reflections(ui: Ui, id: Id) -> impl IntoElement {
    let limit = move || ui.options(id).policy.limit as f64;
    let typed = signal(None::<f64>);
    let apply = move |v: f64| {
        let n = v.round().clamp(0., 24.) as usize;
        if n != ui.options(id).policy.limit {
            ui.edit(id, |o| o.policy.limit = n)
        }
        typed.set(None);
    };
    let focus = signal(false);
    let number = number_input()
        .value(move || typed.get().unwrap_or_else(limit))
        .min(0.)
        .max(24.)
        .step(1.)
        .accessibility_label("最大反射次数")
        .on_focus(move || focus.set(true))
        .on_change(move |v: &Option<f64>| {
            if focus.get() {
                typed.set(*v)
            } else if let Some(n) = *v {
                apply(n)
            }
        })
        .on_submit(move |v: &Option<f64>| apply(v.unwrap_or_else(limit)))
        .on_blur(move || {
            focus.set(false);
            apply(typed.get().unwrap_or_else(limit));
        })
        .w(px(110.))
        .h(px(34.))
        .flex_row()
        .border_1()
        .rounded(|| theme().radius)
        .border_color(|| theme().input)
        .input_style(|s| s.flex_1().text_center().text_color(|| theme().foreground))
        .decrement_button_style(|s| s.w(px(30.)).items_center().justify_center())
        .increment_button_style(|s| s.w(px(30.)).items_center().justify_center())
        .decrement_button(text("−").text_color(|| theme().primary))
        .increment_button(text("+").text_color(|| theme().primary));
    view().gap_2().child(label("最大反射次数")).child(
        view()
            .flex_row()
            .items_center()
            .gap_3()
            .child(rail(
                "最大反射次数",
                || 24.,
                limit,
                move |v| typed.set(Some(v)),
                apply,
            ))
            .child(number),
    )
}

#[cfg(test)]
mod tests {
    use super::Icon::*;
    #[test]
    fn vector_assets_decode_with_visible_strokes() {
        for icon in [
            Live, Lab, Replay, Settings, Refresh, Start, Pause, Stop, Previous, Next, Open, Save,
            Chevron, Compact, Expand, Target, Clock, Image, Panel, Layers, Reset, Close, Back,
            Volume, Muted,
        ] {
            let mask = nsh_core::svg::rasterize(icon.markup().as_bytes(), 18).unwrap();
            let ink = mask
                .pixels
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|p| p[3] > 100)
                .count();
            assert!(ink > 8 && ink < (mask.width * mask.height) as usize / 2);
        }
    }
}
