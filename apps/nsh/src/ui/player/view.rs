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
                    p.error
                        .set(Some(format!("系统播放器无法打开此视频 · {message}")));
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
                        "播放位置",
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
                .accessibility_label("视频播放控制")
                .flex_row()
                .items_center()
                .gap_1()
                .child(icon_button(
                    Icon::Reset,
                    "回到起点",
                    move || !can_play(),
                    move || p.seek(0),
                ))
                .child(icon_button(
                    Icon::Previous,
                    "上一帧",
                    move || !can_play() || p.position().is_none_or(|(i, _)| i == 0),
                    move || p.step(false),
                ))
                .child(dynamic(move || {
                    let play = running.get();
                    icon_button(
                        if play { Icon::Pause } else { Icon::Start },
                        if play { "暂停" } else { "播放" },
                        move || !can_play(),
                        move || p.play(),
                    )
                }))
                .child(icon_button(
                    Icon::Next,
                    "下一帧",
                    move || !can_play() || p.position().is_none_or(|(i, n)| i + 1 >= n),
                    move || p.step(true),
                ))
                .child(view().flex_1())
                .child(
                    text(move || {
                        if p.buffering.get() {
                            return "缓冲中".to_owned();
                        }
                        if let Some((i, n)) = p.position() {
                            return if small {
                                format!("第 {} 帧", i + 1)
                            } else {
                                format!("第 {} / {} 帧", i + 1, n)
                            };
                        }
                        if p.indexed.get() == Some(false) {
                            "无帧索引".into()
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
                        if silent { "取消静音" } else { "静音" },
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
                        .child(section(Icon::Replay, "视频"))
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
                            "播放速度",
                            ["¼×", "½×", "1×", "1.5×", "2×"],
                            move || p.rate.get(),
                            move |i| p.rate.set(i),
                        ))
                        .child(rule())
                        .child(toggle(
                            "同步分析画面",
                            move || p.enabled.get(),
                            move |on| p.enable(ui, on),
                        ))
                        .child(dynamic(move || {
                            (p.indexed.get() == Some(false))
                                .then(|| label("安装 FFprobe 后可逐帧定位"))
                        })),
                )
                .child(dynamic(move || {
                    p.enabled.get().then(|| {
                        view()
                            .gap_3()
                            .child(diagnostics(ui))
                            .child(disclosure(
                                Icon::Layers,
                                "画面标记",
                                settings::layer_fields(ui, REPLAY, false),
                            ))
                            .child(disclosure(
                                Icon::Target,
                                "瞄准策略",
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
                .child(title("回放"))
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
                    "打开文件",
                    || false,
                    move || {
                        p.pause();
                        ui.pick()
                    },
                ))
                .child(icon_button(
                    Icon::Save,
                    "导出当前分析帧",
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
                                "查看画面"
                            } else {
                                "查看播放选项与图层"
                            },
                            || false,
                            move || panel.set(!opened),
                        )
                    }))
                })
                .child(icon_button(
                    Icon::Close,
                    "关闭视频",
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
