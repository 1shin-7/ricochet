//! The canvas and the pointer both use the same centered board transform.
use super::{controls::*, state::Ui};
use geometry::V;
use lastwar::event_ricochet::laboratory::{COURSES, PITCH, Trial};
use nsh_base::theme;
use nsh_core::{element::stored, prelude::*};
use ricochet::{
    application::Command,
    lab::{Input, LabFrame, SIZE, TRANSFORM},
};
use ricochet_platform::Mark;
use std::sync::LazyLock;

const INK: u32 = 0x0b1629;
const TEAL: u32 = 0x54f4dd;
const CORAL: u32 = 0xff707e;
const SHELL: u32 = 0xffd27d;
const WHITE: u32 = 0xfffaf5;

struct Ground {
    rectangles: Vec<[f32; 4]>,
    triangles: Vec<[V; 3]>,
    edges: Vec<(V, V)>,
}
static TERRAIN: LazyLock<Vec<Ground>> = LazyLock::new(|| {
    (0..COURSES.len())
        .map(|index| {
            let trial = Trial::new(index).unwrap();
            let mut rectangles = vec![
                [0., 0., 24., 1108.],
                [582., 0., 24., 1108.],
                [24., 1084., 558., 24.],
            ];
            let mut triangles = vec![];
            for (y, row) in trial.cells().as_chunks::<20>().0.iter().enumerate() {
                let mut x = 0;
                while x < 20 {
                    let mask = row[x];
                    let V(l, t) = TRANSFORM.screen(V(x as f64, y as f64));
                    if mask == 15 {
                        let first = x;
                        while x < 20 && row[x] == 15 {
                            x += 1;
                        }
                        rectangles.push([
                            l as f32,
                            t as f32,
                            ((x - first) as f64 * PITCH) as f32,
                            PITCH as f32,
                        ]);
                    } else {
                        let corners = [
                            V(l, t),
                            V(l + PITCH, t),
                            V(l + PITCH, t + PITCH),
                            V(l, t + PITCH),
                        ];
                        for i in 0..4 {
                            if mask & (1 << i) != 0 {
                                triangles.push([
                                    V(l + PITCH * 0.5, t + PITCH * 0.5),
                                    corners[i],
                                    corners[(i + 1) % 4],
                                ]);
                            }
                        }
                        x += 1;
                    }
                }
            }
            let edges = trial
                .scene()
                .edges
                .iter()
                .map(|e| (TRANSFORM.screen(e.a), TRANSFORM.screen(e.a + e.d)))
                .collect();
            Ground {
                rectangles,
                triangles,
                edges,
            }
        })
        .collect()
});

fn stroke(p: Painter, a: V, b: V, color: u32, width: f32) -> Painter {
    p.begin_path()
        .stroke_color(rgb(color))
        .line_width(width)
        .move_to(a.0 as f32, a.1 as f32)
        .line_to(b.0 as f32, b.1 as f32)
        .stroke()
}
fn dot(p: Painter, q: V, color: u32, radius: f32) -> Painter {
    p.begin_path()
        .fill_color(rgb(color))
        .arc(q.0 as f32, q.1 as f32, radius, 0., std::f32::consts::TAU)
        .fill()
}

fn placement(area: (f32, f32)) -> (f32, f32, f32) {
    let (w, h) = (SIZE.0 as f32, SIZE.1 as f32);
    let scale = (area.0 / w).min(area.1 / h);
    (
        (area.0 - w * scale) * 0.5,
        (area.1 - h * scale) * 0.5,
        scale,
    )
}
fn hit(area: (f32, f32), x: f32, y: f32) -> Option<V> {
    let (l, t, s) = placement(area);
    if s <= 0. {
        return None;
    }
    let (x, y) = ((x - l) / s, (y - t) / s);
    if !(0.0..=SIZE.0 as f32).contains(&x) || !(0.0..=SIZE.1 as f32).contains(&y) {
        return None;
    }
    Some(TRANSFORM.logical(V(x as f64, y as f64)))
}

fn paint(f: &LabFrame, area: (f32, f32)) -> Painter {
    let (l, t, s) = placement(area);
    if s <= 0. {
        return Painter::new();
    }
    let mut p = Painter::new()
        .save()
        .translate(l, t)
        .scale(s, s)
        .begin_path()
        .move_to(0., 0.)
        .line_to(606., 0.)
        .line_to(606., 1108.)
        .line_to(0., 1108.)
        .close_path()
        .clip();
    p = p.fill_color(rgb(0x132641)).fill_rect(0., 0., 606., 1108.);
    let g = &TERRAIN[f.index];
    p = p.fill_color(rgb(0x365472));
    for &[x, y, w, h] in &g.rectangles {
        p = p.fill_rect(x, y, w, h)
    }
    p = p.begin_path();
    for &[a, b, c] in &g.triangles {
        p = p
            .move_to(a.0 as f32, a.1 as f32)
            .line_to(b.0 as f32, b.1 as f32)
            .line_to(c.0 as f32, c.1 as f32)
            .close_path();
    }
    p = p
        .fill()
        .begin_path()
        .stroke_color(rgb(0xa9c7df))
        .line_width(2.);
    for &(a, b) in &g.edges {
        p = p
            .move_to(a.0 as f32, a.1 as f32)
            .line_to(b.0 as f32, b.1 as f32)
    }
    p = p.stroke();
    for &(center, size) in &f.platforms {
        let a = TRANSFORM.screen(center - size * 0.5);
        let b = TRANSFORM.screen(center + size * 0.5);
        p = p.fill_color(rgb(0xe88647)).fill_rect(
            a.0 as f32,
            a.1 as f32,
            (b.0 - a.0) as f32,
            (b.1 - a.1) as f32,
        );
        p = stroke(p, a, V(b.0, a.1), SHELL, 4.);
        for i in 1..4 {
            p = dot(
                p,
                V(a.0 + (b.0 - a.0) * i as f64 / 4., (b.1 + a.1) * 0.5),
                0x8a482c,
                3.,
            )
        }
    }
    for &target in &f.targets {
        let c = TRANSFORM.screen(target);
        for (color, radius) in [
            (INK, 29.),
            (CORAL, 24.55),
            (WHITE, 17.),
            (CORAL, 13.),
            (INK, 6.),
        ] {
            p = dot(p, c, color, radius)
        }
    }
    let o = TRANSFORM.screen(f.origin);
    let muzzle = o + f.heading * 40.;
    p = dot(dot(p, o, INK, 28.), o, TEAL, 23.);
    p = stroke(stroke(p, o, muzzle, INK, 17.), o, muzzle, TEAL, 10.);
    p = dot(dot(p, o, INK, 12.), o, WHITE, 5.);
    for &m in &f.marks {
        p = match m {
            Mark::Line(a, b, c, w) => stroke(p, a, b, c, w),
            Mark::Dot(a, r, c) => dot(p, a, c, r),
        };
    }
    if let Some(point) = f.contact {
        let q = TRANSFORM.screen(point);
        for d in [V(1., 0.), V(0., 1.)] {
            p = stroke(p, q - d * 14., q + d * 14., WHITE, 3.);
        }
        p = dot(p, q, TEAL, 5.);
    }
    for pair in f.trail.windows(2) {
        p = stroke(
            p,
            TRANSFORM.screen(pair[0]),
            TRANSFORM.screen(pair[1]),
            WHITE,
            4.,
        );
    }
    if let Some(&point) = f.trail.last() {
        let q = TRANSFORM.screen(point);
        p = dot(dot(p, q, SHELL, 17.), q, WHITE, 10.);
    }
    if let Some((q, hit)) = f.impact {
        p = p
            .begin_path()
            .stroke_color(rgb(if hit { TEAL } else { WHITE }))
            .line_width(5.);
        let c = TRANSFORM.screen(q);
        p = p
            .arc(c.0 as f32, c.1 as f32, 20., 0., std::f32::consts::TAU)
            .stroke();
    }
    p.restore()
}

fn busy(ui: Ui) -> bool {
    ui.report.with(|r| {
        r.lab
            .as_ref()
            .is_none_or(|f| f.complete || !f.trail.is_empty())
    })
}

pub fn board(ui: Ui, area: Signal<(f32, f32)>) -> impl IntoElement {
    let held = stored(false);
    let point = move |e: &ResponderEvent| hit(area.get_untracked(), e.location.x.0, e.location.y.0);
    view()
        .w_full()
        .h_full()
        .child(
            canvas(move || {
                ui.report.with(|r| {
                    r.lab
                        .as_ref()
                        .map_or_else(Painter::new, |f| paint(f, area.get()))
                })
            })
            .w_full()
            .h_full(),
        )
        .claim_touches(TouchClaim::on_start())
        .keep_touches(true)
        .on_responder_grant(move |e: &ResponderEvent| {
            if !busy(ui)
                && let Some(q) = point(e)
            {
                held.replace(true);
                ui.send(Command::Trial(Input::Aim(q)));
            }
        })
        .on_responder_move(move |e: &ResponderEvent| {
            if held.get()
                && let Some(q) = point(e)
            {
                ui.send(Command::Trial(Input::Aim(q)));
            }
        })
        .on_responder_release(move |e: &ResponderEvent| {
            if held.replace(false) {
                ui.send(Command::Trial(Input::Release(point(e))))
            }
        })
        .on_responder_terminate(move |_: &ResponderEvent| {
            held.replace(false);
        })
}

pub fn shot_buttons(ui: Ui) -> impl IntoElement {
    view()
        .flex_row()
        .items_center()
        .gap_2()
        .child(icon_button(
            Icon::Target,
            i18n::use_suggested_aim(),
            move || {
                busy(ui)
                    || !ui
                        .report
                        .with(|r| r.lab.as_ref().is_some_and(|f| f.has_advice))
            },
            move || ui.send(Command::Trial(Input::Adopt)),
        ))
        .child(action(
            Icon::Start,
            i18n::fire(),
            true,
            move || busy(ui),
            move || ui.send(Command::Trial(Input::Release(None))),
        ))
}
pub fn controls(ui: Ui) -> impl IntoElement {
    let heading = move || ui.report.with(|r| r.heading.unwrap_or(0.));
    let apply = move |n: f64| ui.send(Command::Trial(Input::Degrees(n / 10.)));
    card()
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_between()
                .child(section(Icon::Target, i18n::test_shot()))
                .child(
                    text(move || {
                        ui.report.with(|r| match &r.lab {
                            Some(f) if f.complete => i18n::all_targets_hit().into(),
                            Some(f) if !f.trail.is_empty() => i18n::in_flight().into(),
                            _ => i18n::targets_left(r.targets),
                        })
                    })
                    .text_sm()
                    .text_color(|| theme().primary),
                ),
        )
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_between()
                .child(label(i18n::aim_direction()))
                .child(
                    text(move || format!("{:.1}°", heading())).text_color(|| theme().foreground),
                ),
        )
        .child(
            view()
                .flex_row()
                .h(px(28.))
                .items_center()
                .px_2()
                .child(rail(
                    i18n::aim_direction(),
                    || 3599.,
                    move || (heading() * 10.).min(3599.),
                    apply,
                    apply,
                )),
        )
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .child(icon_button(
                    Icon::Reset,
                    i18n::reset_level(),
                    || false,
                    move || ui.send(Command::Trial(Input::Reset)),
                ))
                .child(view().flex_1())
                .child(shot_buttons(ui)),
        )
        .child(
            text(move || {
                ui.report.with(|r| {
                    r.lab.as_ref().and_then(|f| f.error).map_or_else(
                        || i18n::bounce_count(r.bounces),
                        |e| i18n::impact_error_px(e),
                    )
                })
            })
            .text_sm()
            .text_color(|| theme().muted_foreground),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pointer_mapping_ignores_bars_and_recovers_board_position() {
        for area in [(320., 860.), (800., 560.)] {
            let (l, t, s) = placement(area);
            let x = l + 303. * s;
            let y = t + 1084. * s;
            assert!((hit(area, x, y).unwrap() - V(10., 42.)).len() < 1e-4);
            assert!(hit(area, 0., 0.).is_none());
        }
    }
}
