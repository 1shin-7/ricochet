use super::{Clip, Player, Ui};
use crate::ui::{
    controls::*,
    media::{diagnostics, legend, timestamp},
    settings,
};
use nsh_base::{theme, toolbar};
use nsh_core::prelude::*;
use ricochet::application::REPLAY;
use std::time::Instant;

fn draw(player: Player, area: (f32, f32)) -> Painter {
    player.epoch.get();
    if !player.enabled.get() || player.error.with(Option::is_some) {
        return Painter::new();
    }
    player.drawing.with(|d| {
        if !player.matches(d.at) {
            return Painter::new();
        }
        crate::ui::drawing::paint(&d.marks, d.size, area)
    })
}

fn stage(p: Player, clip: &Clip) -> impl IntoElement {
    let area = signal((0_f32, 0_f32));
    let serial = clip.serial;
    let source = clip.path.to_string_lossy().into_owned();
    view()
        .relative()
        .flex_1()
        .min_h(px(0.))
        .min_w(px(0.))
        .rounded(|| theme().radius)
        .overflow_hidden()
        .bg(|| theme().chart_5)
        .on_layout(move |b: &Bounds<Points>| area.set((b.size.width.0, b.size.height.0)))
        .child(
            video(source)
                .element_ref(&p.node)
                .controls(false)
                .paused(move || !p.transport.get().running)
                .muted(p.muted)
                .rate(move || [0.25_f32, 0.5, 1., 1.5, 2.][p.rate.get()])
                .progress_interval(20.)
                .object_fit(ResizeMode::Contain)
                .on_load(move |info: &VideoInfo| {
                    if !p.current(serial) {
                        return;
                    }
                    p.error.set(None);
                    p.size
                        .set((info.size.width.0 as u32, info.size.height.0 as u32));
                    p.transport.update(|t| t.loaded(info.duration));
                    let t = p.transport.get_untracked();
                    if t.us > 0 {
                        p.node.seek(t.us as f64 / 1e6)
                    }
                })
                .on_progress(move |e: &VideoProgress| {
                    if p.current(serial) {
                        p.transport
                            .update(|t| t.progress(e.current_time, e.duration, Instant::now()));
                    }
                })
                .on_end(move |_: &()| {
                    if p.current(serial) && p.transport.get_untracked().running {
                        p.transport.update(|t| t.finish());
                    }
                })
                .on_buffer(move |v: &bool| {
                    if p.current(serial) {
                        p.buffering.set(*v)
                    }
                })
                .on_error(move |message: &str| {
                    if !p.current(serial) {
                        return;
                    }
                    p.transport.update(|t| t.pause());
                    p.buffering.set(false);
                    p.error.set(Some(i18n::playback_failed(message)));
                })
                .w_full()
                .h_full(),
        )
        .child(canvas(move || draw(p, area.get())).absolute().inset_0())
        .child(dynamic(move || {
            p.error.get().map(move |error| {
                view()
                    .absolute()
                    .inset_0()
                    .items_center()
                    .justify_center()
                    .p_6()
                    .child(text(error).text_color(|| theme().foreground.dark))
            })
        }))
}

fn controls(p: Player, small: bool) -> impl IntoElement {
    let can_play = move || p.transport.get().loaded && p.error.with(Option::is_none);
    let running = computed(move || p.transport.get().running);
    let range = computed(move || p.transport.get().duration);
    let muted = move || p.muted.get();
    let time = move || timestamp(p.transport.get().us);
    view()
        .gap_2()
        .py_1()
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_3()
                .child(
                    text(time)
                        .w(px(80.))
                        .text_right()
                        .text_sm()
                        .text_color(|| theme().primary),
                )
                .child(dynamic(move || {
                    let duration = range.get();
                    if duration == 0 {
                        return view().flex_1().child(rule()).into_element();
                    }
                    rail(
                        i18n::position(),
                        move || (duration as f64 / 1000.).ceil(),
                        move || p.transport.get().us as f64 / 1000.,
                        move |ms| p.scrub(ms, false),
                        move |ms| p.scrub(ms, true),
                    )
                    .into_element()
                }))
                .child(
                    text(move || timestamp(range.get()))
                        .w(px(83.))
                        .text_sm()
                        .text_color(|| theme().muted_foreground),
                ),
        )
        .child(
            toolbar()
                .accessibility_label(i18n::video_controls())
                .flex_row()
                .items_center()
                .gap_1()
                .child(icon_button(
                    Icon::Reset,
                    i18n::go_to_start(),
                    move || !can_play(),
                    move || p.seek(0),
                ))
                .child(icon_button(
                    Icon::Previous,
                    i18n::previous_frame(),
                    move || !can_play() || p.position().is_none_or(|(i, _)| i == 0),
                    move || p.step(false),
                ))
                .child(dynamic(move || {
                    let play = running.get();
                    icon_button(
                        if play { Icon::Pause } else { Icon::Start },
                        if play { i18n::pause() } else { i18n::play() },
                        move || !can_play(),
                        move || p.play(),
                    )
                }))
                .child(icon_button(
                    Icon::Next,
                    i18n::next_frame(),
                    move || !can_play() || p.position().is_none_or(|(i, n)| i + 1 >= n),
                    move || p.step(true),
                ))
                .child(view().flex_1())
                .child(
                    text(move || {
                        if p.buffering.get() {
                            return i18n::buffering().to_owned();
                        }
                        if let Some((i, n)) = p.position() {
                            return if small {
                                i18n::frame(i + 1)
                            } else {
                                i18n::frame_progress(i + 1, n)
                            };
                        }
                        if p.indexed.get() == Some(false) {
                            i18n::no_frame_index().into()
                        } else {
                            String::new()
                        }
                    })
                    .text_sm()
                    .text_color(|| theme().muted_foreground),
                )
                .child(dynamic(move || {
                    let silent = muted();
                    icon_button(
                        if silent { Icon::Muted } else { Icon::Volume },
                        if silent { i18n::unmute() } else { i18n::mute() },
                        || false,
                        move || p.muted.set(!silent),
                    )
                })),
        )
}

fn inspector(ui: Ui, small: bool) -> impl IntoElement {
    let p = ui.player;
    scroll()
        .min_h(px(0.))
        .when(small, |v| v.flex_1())
        .when(!small, |v| v.w(px(324.)))
        .child(
            view()
                .gap_3()
                .pb_3()
                .child(
                    card()
                        .child(section(Icon::Replay, i18n::video()))
                        .child(
                            text(move || {
                                let (w, h) = p.size.get();
                                if w > 0 && h > 0 {
                                    format!("{w} × {h}")
                                } else {
                                    String::new()
                                }
                            })
                            .text_sm()
                            .text_color(|| theme().muted_foreground),
                        )
                        .child(radios(
                            i18n::speed(),
                            ["¼×", "½×", "1×", "1.5×", "2×"],
                            move || p.rate.get(),
                            move |i| p.rate.set(i),
                        ))
                        .child(rule())
                        .child(toggle(
                            i18n::sync_analysis(),
                            move || p.enabled.get(),
                            move |on| p.enable(ui, on),
                        ))
                        .child(dynamic(move || {
                            (p.indexed.get() == Some(false)).then(|| label(i18n::frame_step_hint()))
                        })),
                )
                .child(dynamic(move || {
                    p.enabled.get().then(|| {
                        view()
                            .gap_3()
                            .child(diagnostics(ui))
                            .child(disclosure(
                                Icon::Layers,
                                i18n::markers(),
                                settings::layer_fields(ui, REPLAY, false),
                            ))
                            .child(disclosure(
                                Icon::Target,
                                i18n::aim(),
                                settings::prediction_fields(ui, REPLAY),
                            ))
                    })
                })),
        )
}

pub(in crate::ui) fn workspace(ui: Ui, small: bool) -> impl IntoElement {
    let p = ui.player;
    let clip = p.clip.get().expect("mounted only for a video");
    let name = clip
        .path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let panel = signal(false);
    view()
        .flex_1()
        .min_w(px(0.))
        .min_h(px(0.))
        .gap_3()
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .child(title(i18n::replay()))
                .child(
                    text(name)
                        .flex_1()
                        .min_w(px(0.))
                        .truncate()
                        .text_sm()
                        .text_color(|| theme().muted_foreground),
                )
                .child(icon_button(
                    Icon::Open,
                    i18n::open_file(),
                    || false,
                    move || {
                        p.pause();
                        ui.pick()
                    },
                ))
                .child(icon_button(
                    Icon::Save,
                    i18n::export_current_frame(),
                    move || {
                        let t = p.transport.get();
                        p.error.with(Option::is_some)
                            || !p.enabled.get()
                            || t.running
                            || t.dragging
                            || !ui.session(REPLAY).is_some_and(|s| s.can_export)
                            || ui.report.with(|r| !p.matches(r.us))
                    },
                    move || ui.export(REPLAY),
                ))
                .when(small, |v| {
                    v.child(dynamic(move || {
                        let opened = panel.get();
                        icon_button(
                            if opened { Icon::Image } else { Icon::Layers },
                            if opened {
                                i18n::view_frame()
                            } else {
                                i18n::playback_options_and_layers()
                            },
                            || false,
                            move || panel.set(!opened),
                        )
                    }))
                })
                .child(icon_button(
                    Icon::Close,
                    i18n::close_video(),
                    || false,
                    move || p.close(ui),
                )),
        )
        .child(
            view()
                .flex_1()
                .min_h(px(0.))
                .flex_row()
                .gap_4()
                .child(
                    view()
                        .flex_1()
                        .min_h(px(0.))
                        .min_w(px(0.))
                        .gap_2()
                        .child(
                            view()
                                .min_h(px(0.))
                                .flex_1()
                                .when(small, |v| v.style_when(move || panel.get(), |s| s.hidden()))
                                .child(stage(p, &clip)),
                        )
                        .child(dynamic(move || (!small && p.enabled.get()).then(legend)))
                        .when(small, |v| {
                            v.child(dynamic(move || panel.get().then(|| inspector(ui, true))))
                        }),
                )
                .when(!small, |v| v.child(inspector(ui, false))),
        )
        .child(controls(p, small))
}
