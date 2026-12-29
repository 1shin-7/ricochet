//! All animation is presentation-only. The compositor advances these paths
//! independently of the capture clock and video timeline.
use super::controls::Icon;
use nsh_base::theme;
use nsh_core::{
    canvas::{LineCap, LineJoin},
    element::{AdaptiveColor, Easing, View, animated_value, reduce_motion},
    prelude::*,
};

pub fn enter(content: impl IntoElement) -> View {
    let region = view().flex_1().min_h(px(0.)).min_w(px(0.)).child(content);
    if reduce_motion() {
        return region;
    }
    let phase = animated_value(0.);
    let frame = region
        .bind_opacity(&phase.interpolate(&[0., 1.], &[0.68, 1.]))
        .bind_translate_y(&phase.interpolate(&[0., 1.], &[5., 0.]));
    let _ = phase.timing(1., 160., Easing::EaseOut);
    frame
}

fn trace(
    path: &'static str,
    side: f32,
    length: f32,
    width: f32,
    ink: impl Fn() -> AdaptiveColor + 'static,
    active: impl Fn() -> bool + 'static,
) -> impl IntoElement {
    let offset = animated_value(0.);
    effect(move || {
        if active() && !reduce_motion() {
            offset.set(length * 0.85);
            let _ = offset.timing(0., 255., Easing::EaseOut);
        } else {
            offset.set(0.);
        }
    });
    canvas(move || {
        let ink = nsh_core::element::color(ink());
        Painter::new()
            .scale(side / 24., side / 24.)
            .stroke_color(ink)
            .line_width(width)
            .line_cap(LineCap::Round)
            .line_join(LineJoin::Round)
            .line_dash(&[px(length), px(length)])
            .line_dash_offset(&offset)
            .stroke_svg(path)
    })
    .size(px(side))
}

pub fn route(
    icon: Icon,
    active: impl Fn() -> bool + 'static,
    ink: impl Fn() -> AdaptiveColor + 'static,
) -> impl IntoElement {
    let (path, length) = icon.stroke();
    trace(path, 20., length, 1.85, ink, active)
}

pub fn action_icon(
    icon: Icon,
    side: f32,
    ink: impl Fn() -> AdaptiveColor + 'static,
) -> (impl IntoElement, impl Fn()) {
    let (path, length) = icon.stroke();
    let width = if icon == Icon::Pause { 3.3 } else { 1.9 };
    let press = signal(0u32);
    let artwork = trace(path, side, length, width, ink, move || {
        press.get() != 0 || matches!(icon, Icon::Start | Icon::Pause)
    });
    (artwork, move || press.update(|n| *n = n.wrapping_add(1)))
}

pub fn reticle(live: bool) -> View {
    let size = if live { 32. } else { 76. };
    let frame = trace(
        "M2 8V4Q2 2 4 2H8M16 2H20Q22 2 22 4V8M22 16V20Q22 22 20 22H16M8 22H4Q2 22 2 20V16",
        size,
        13.,
        if live { 1.65 } else { 0.9 },
        || theme().primary,
        || true,
    );
    let region = view()
        .relative()
        .size(px(size))
        .items_center()
        .justify_center()
        .child(frame)
        .child(
            view()
                .absolute()
                .inset_0()
                .items_center()
                .justify_center()
                .when(live, |v| {
                    v.child(view().size_2p5().rounded_full().bg(|| theme().primary))
                })
                .when(!live, |v| {
                    v.child(
                        canvas(move || {
                            Painter::new()
                                .scale(size / 24., size / 24.)
                                .stroke_color(nsh_core::element::color(theme().foreground))
                                .line_width(1.05)
                                .line_cap(LineCap::Round)
                                .line_join(LineJoin::Round)
                                .stroke_svg("M5 16L10 7L14 16L19 7M15 7H19V11")
                        })
                        .size(px(size)),
                    )
                }),
        );
    if reduce_motion() {
        return region;
    }
    let scale = animated_value(if live { 1.32 } else { 1.08 });
    let _ = scale.timing(1., 230., Easing::EaseOut);
    region.bind_scale(&scale)
}
