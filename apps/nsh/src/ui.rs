//! Window composition. Each route owns its controls, while the coordinator keeps
//! independent live sessions running across navigation.
mod controls;
mod drawing;
mod lab;
mod layers;
mod live;
mod media;
mod motion;
pub(super) mod player;
mod preferences;
mod settings;
mod state;

use crate::platform::{AppOptions, AppSource, Root, run_app, set_ui_sets};
use controls::*;
use nsh_base::{tab, tabs, theme};
use nsh_core::desktop::{WindowAttributes, WindowKind};
use nsh_core::element::desktop;
use nsh_core::prelude::*;
use ricochet::application::Options;
use state::Ui;
use std::{process::ExitCode, time::Duration};

fn root() -> Root {
    let grants = nsh_core::access::Capabilities::from_json(&serde_json::json!({
        "windows":{"kinds":["normal","overlay"],"overlay":true},
        "application":true,"picker":true,"audio":true,
        "fs":{"read":["/"]}
    }))
    .expect("desktop capabilities");
    Root::of::<Studio>().capabilities(grants)
}

pub fn launch() -> ExitCode {
    let mut registry = Registry::ui_set("ricochet/studio");
    registry.register::<Studio>();
    set_ui_sets(vec![nsh_base::registry(), registry]);
    run_app(
        AppSource::Rust(root()),
        AppOptions {
            data_dir: ricochet_platform::app_data_dir("Ricochet"),
            app_id: "dev.ricochet.studio".into(),
            title: "Ricochet".into(),
            ..Default::default()
        },
    )
}
#[derive(Clone, Copy, PartialEq)]
enum Page {
    Live,
    Lab,
    Replay,
    Settings,
}

fn navigation(ui: Ui, small: bool) -> impl IntoElement {
    let mut list = tabs()
        .orientation(nsh_core::geometry::Axis::Vertical)
        .accessibility_label(i18n::navigation())
        .flex_col()
        .gap_1()
        .indicator_style(|s| {
            s.left(px(0.))
                .right(px(0.))
                .rounded(|| theme().radius)
                .bg(|| theme().sidebar_accent)
        });
    for (page, icon, name) in [
        (Page::Live, Icon::Target, i18n::capture()),
        (Page::Lab, Icon::Lab, i18n::lab()),
        (Page::Replay, Icon::Replay, i18n::replay()),
        (Page::Settings, Icon::Settings, i18n::settings()),
    ] {
        let selected = move || ui.page.get() == page;
        let ink = move || {
            if selected() {
                theme().sidebar_accent_foreground
            } else {
                theme().sidebar_foreground
            }
        };
        list = list.child(
            tab()
                .selected(selected)
                .accessibility_label(name)
                .on_press(move |_: &()| ui.go(page))
                .flex_row()
                .items_center()
                .gap_3()
                .py_3()
                .when(small, |v| {
                    v.justify_center().tooltip(
                        nsh_base::tooltip()
                            .placement(Placement::Right)
                            .px_2()
                            .py_1()
                            .rounded_md()
                            .bg(|| theme().popover)
                            .child(
                                text(name)
                                    .text_sm()
                                    .text_color(|| theme().popover_foreground),
                            ),
                    )
                })
                .when(!small, |v| v.px_3())
                .rounded(|| theme().radius)
                .border_1()
                .border_color(transparent_black())
                .focus_visible(|s| s.border_color(|| theme().ring))
                .hover(|s| s.bg(|| theme().sidebar_accent.opacity(0.60)))
                .child(motion::route(icon, selected, ink))
                .when(!small, |v| {
                    v.child(
                        text(name)
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(ink),
                    )
                }),
        );
    }
    view()
        .bg(|| theme().sidebar)
        .border_r_1()
        .border_color(|| theme().sidebar_border)
        .w(px(if small { 60. } else { 164. }))
        .gap_5()
        .py_4()
        .when(small, |v| v.px_2())
        .when(!small, |v| v.px_3())
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .py_2()
                .when(small, |v| v.justify_center())
                .when(!small, |v| v.pl_2())
                .child(app_icon(28.))
                .when(!small, |v| {
                    v.child(
                        text("Ricochet")
                            .text_lg()
                            .font_weight(FontWeight::BOLD)
                            .text_color(|| theme().foreground),
                    )
                }),
        )
        .child(list)
        .child(view().flex_1())
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_center()
                .gap_2()
                .when(small, |v| v.flex_col())
                .child(dynamic(move || {
                    let n = ui.active();
                    (n != 0 && ui.page.get() != Page::Live).then(|| {
                        view()
                            .flex_row()
                            .items_center()
                            .gap_2()
                            .child(view().size_2().rounded_full().bg(|| theme().primary))
                            .when(!small, |v| {
                                v.child(
                                    text(i18n::capture_count(n))
                                        .text_sm()
                                        .text_color(|| theme().sidebar_foreground),
                                )
                            })
                    })
                }))
                .when(!small, |v| v.child(view().flex_1()))
                .child(live::size_button(ui)),
        )
}
fn notice(ui: Ui) -> impl IntoElement {
    dynamic(move || {
        let current = ui.id();
        let message = ui.errors.with(|errors| {
            errors
                .get_key_value(&current)
                .or_else(|| errors.get_key_value(&0))
                .map(|(&id, s)| (id, s.clone()))
        });
        message.map(|(id, s)| {
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .rounded_lg()
                .bg(|| theme().secondary)
                .pl_3()
                .child(
                    text(s)
                        .text_sm()
                        .text_color(|| theme().secondary_foreground)
                        .flex_1()
                        .number_of_lines(3u32),
                )
                .child(icon_button(
                    Icon::Close,
                    i18n::dismiss(),
                    || false,
                    move || ui.notice(id, String::new()),
                ))
        })
    })
}

#[component]
pub fn Studio() -> impl IntoElement {
    i18n::set_locale(nsh_core::element::locale().as_str());
    nsh_core::element::set_tokens(
        nsh_base::tokens_of(Some(include_str!("ui/theme.json"))).expect("Ricochet theme"),
    );
    main_window()
}

// In NSH v2 the application root is an invisible host. A plain view cannot
// substitute for the window returned by this factory.
fn main_window() -> desktop::Window {
    let mut attributes = WindowAttributes::default();
    attributes.min_size = Some(Some(size(px(410.), px(460.))));
    desktop::window()
        .id("main")
        .kind(WindowKind::Normal)
        .title("Ricochet")
        .attributes(attributes)
        .default_size(size(px(1180.), px(810.)))
        .on_open_change(|change| {
            if !change.open {
                desktop::quit()
            }
        })
        .content(workbench)
}

fn workbench() -> impl IntoElement {
    let ui = Ui::new(std::sync::Arc::new(crate::host()));
    nsh_core::element::on_key("mod+o", move |_| {
        if ui.picker.with_untracked(|p| p.selection().is_none()) {
            ui.pick()
        }
    });
    let tick = set_interval(Duration::from_millis(16), move || ui.tick());
    cleanup(move || tick.cancel());
    let small = computed(move || ui.viewport.get().0 < 940.);
    view()
        .flex_1()
        .on_layout(move |b: &Bounds<Points>| {
            let next = (b.size.width.0, b.size.height.0);
            if next != ui.viewport.get_untracked() {
                ui.viewport.set(next)
            }
        })
        .bg(|| theme().background)
        .child(live::picker(ui))
        .text_color(|| theme().foreground)
        .child(dynamic(move || {
            let small = small.get();
            view()
                .flex_1()
                .min_h(px(0.))
                .flex_row()
                .child(navigation(ui, small))
                .child(
                    view()
                        .flex_1()
                        .min_h(px(0.))
                        .min_w(px(0.))
                        .gap_3()
                        .when(small, |s| s.p_3())
                        .when(!small, |s| s.px_6().py_5())
                        .child(notice(ui))
                        .child(dynamic(move || {
                            motion::enter(match ui.page.get() {
                                Page::Live => live::workspace(ui, small).into_element(),
                                Page::Lab => media::workspace(ui, true, small).into_element(),
                                Page::Replay => media::workspace(ui, false, small).into_element(),
                                Page::Settings => settings::workspace(ui, small).into_element(),
                            })
                        })),
                )
        }))
}

#[cfg(test)]
mod startup {
    use super::*;
    use nsh_core::{
        access::{Access, MediaFiles, TrustedPaths},
        desktop::{WindowAttributes, WindowKind},
    };
    #[test]
    fn desktop_root_allows_main_and_click_through_layers_with_local_video() {
        let access = Access {
            declared: root()
                .capabilities_ref()
                .cloned()
                .unwrap_or_else(nsh_core::access::Capabilities::all),
            granted: None,
        };
        for (count, kind) in [WindowKind::Normal, WindowKind::Overlay, WindowKind::Overlay]
            .into_iter()
            .enumerate()
        {
            access
                .check_window(kind, &WindowAttributes::for_kind(kind), count)
                .unwrap();
        }
        let video = test_data::level("shuttle.mp4");
        let roots = MediaFiles::new(&access, None, &TrustedPaths::default(), true);
        let source = access
            .media_url(video.to_str().unwrap(), None, Some(&roots))
            .unwrap();
        assert_eq!(
            std::fs::canonicalize(source.as_ref()).unwrap(),
            video.canonicalize().unwrap()
        );
        assert!(
            access
                .media_url("https://example.org/test.mp4", None, Some(&roots))
                .is_none()
        );
    }
}
