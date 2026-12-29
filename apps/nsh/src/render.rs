use crate::application::Options;
use geometry::*;
use image::{Rgba, RgbaImage};
use lastwar::{Kind, Transform, journal::Snapshot, session::Engine};
use ricochet_platform::Mark;
use runtime::Surface;
pub struct Preview {
    pub lab: Option<std::sync::Arc<crate::lab::LabFrame>>,
    pub layer: Option<std::sync::Arc<crate::presentation::Layer>>,
    pub marks: Vec<Mark>,
    pub pic: RgbaImage,
    pub dimensions: (u32, u32),
    pub us: u64,
    pub label: String,
    pub edges: usize,
    pub enemies: usize,
    pub bounces: usize,
    pub heading: Option<f64>,
    pub ammo: Option<u8>,
    pub micros: u128,
    pub position: (usize, usize),
}
struct Canvas<'a> {
    marks: Option<Vec<Mark>>,
    pic: &'a mut RgbaImage,
    t: Transform,
}
const PATH: u32 = 0xffdf68;
const DARK: u32 = 0x14222c;
const LINE: u32 = 0x67f2ec;
const READY: u32 = 0x52e69c;
const WAIT: u32 = 0xffaf46;
impl Canvas<'_> {
    fn pixel(&mut self, x: i32, y: i32, color: u32) {
        if let Some(p) = self.pic.get_pixel_mut_checked(x as u32, y as u32) {
            let [_, r, g, b] = color.to_be_bytes();
            *p = Rgba([r, g, b, 255]);
        }
    }
    fn dot(&mut self, point: V, radius: f64, color: u32) {
        if !radius.is_finite() || radius <= 0. {
            return;
        }
        let r = radius.ceil().min(50.) as i32;
        let (x, y) = (point.0.round() as i32, point.1.round() as i32);
        for j in -r..=r {
            for i in -r..=r {
                if (i * i + j * j) as f64 <= radius * radius {
                    self.pixel(x.saturating_add(i), y.saturating_add(j), color)
                }
            }
        }
    }
    fn segment(&mut self, a: V, b: V, color: u32, width: f32) {
        self.line((a.0, a.1), (b.0, b.1), color, width)
    }
    fn path(&mut self, trace: &Trace) {
        for pair in trace.points.windows(2) {
            self.segment(pair[0], pair[1], DARK, 6.);
            self.segment(pair[0], pair[1], PATH, 3.);
        }
        for (i, p) in trace.points.iter().enumerate() {
            self.circle((p.0, p.1), 7., DARK);
            self.circle((p.0, p.1), 5., PATH);
            if i + 1 < trace.points.len() {
                self.circle((p.0, p.1), 3., DARK)
            }
        }
    }
    fn shot(&mut self, trace: &Trace) {
        for pair in trace.points.windows(2) {
            self.segment(pair[0], pair[1], DARK, 4.5);
            self.segment(pair[0], pair[1], 0xff96dc, 2.5);
        }
        if let Some(p) = trace.points.last() {
            self.circle((p.0, p.1), 6., DARK);
            self.circle((p.0, p.1), 4., 0xff96dc);
        }
    }
    fn anchor(&mut self, area: (u32, u32), range: (V, V), size: V, r: Ray, ready: bool) {
        let ink = if ready { READY } else { WAIT };
        let (a, b) = range;
        let center = (a + b) * 0.5;
        let across = V(size.0, 0.);
        let down = V(0., size.1);
        let p = center - size * 0.5;
        for (color, width) in [(DARK, 5.), (ink, 2.5)] {
            for (a, b) in [
                (p, p + across),
                (p, p + down),
                (p + across, p + size),
                (p + down, p + size),
                (a, b),
            ] {
                self.segment(a, b, color, width);
            }
        }
        let d = r.direction.unit();
        let start = self.t.screen(r.origin);
        let edge = |p: f64, v: f64, end: u32| {
            if v.abs() < 1e-9 {
                f64::INFINITY
            } else {
                ((if v > 0. { end as f64 } else { 0. }) - p) / v
            }
        };
        let pixels = edge(start.0, d.0, area.0).min(edge(start.1, d.1, area.1));
        if !pixels.is_finite() || pixels <= 0. {
            return;
        }
        let length = pixels / self.t.pitch;
        let count = (pixels / 21.).ceil().clamp(1., 512.) as usize;
        let step = length / count as f64;
        if let Some(marks) = &mut self.marks {
            marks.reserve(count * 2 + 3);
        }
        for (color, width) in [(DARK, 5.), (ink, 2.8)] {
            for i in 0..count {
                let end = r.origin + d * ((i + 1) as f64 * step);
                let begin = r.origin + d * ((i as f64 + 0.36) * step);
                self.segment(begin, end, color, width);
            }
        }
        for turn in [-0.62, 0.62] {
            let end = r.origin + d * length.min(65. / self.t.pitch);
            self.segment(end, end - d.rotated(turn) * (12. / self.t.pitch), ink, 3.);
        }
        self.circle((r.origin.0, r.origin.1), 5., ink);
    }
    fn arrow(&mut self, origin: V, d: V, len: f64) {
        for i in 0..6 {
            self.segment(
                origin + d * (i as f64 * len / 6.),
                origin + d * ((i as f64 + 0.58) * len / 6.),
                LINE,
                4.,
            )
        }
        for a in [-0.5, 0.5] {
            self.segment(
                origin + d * len,
                origin + d * len - d.rotated(a) * (0.19 * len),
                LINE,
                4.,
            )
        }
    }
}
impl Surface for Canvas<'_> {
    fn line(&mut self, a: (f64, f64), b: (f64, f64), color: u32, width: f32) {
        let start = self.t.screen(V(a.0, a.1));
        let end = self.t.screen(V(b.0, b.1));
        if let Some(marks) = &mut self.marks {
            marks.push(Mark::Line(start, end, color, width));
        }
        if self.pic.is_empty() {
            return;
        }
        let delta = end - start;
        let steps = (delta.len().ceil() as usize).clamp(1, 32768);
        for i in 0..=steps {
            self.dot(
                start + delta * (i as f64 / steps as f64),
                width as f64 / 2.,
                color,
            )
        }
    }
    fn circle(&mut self, at: (f64, f64), radius: f32, argb: u32) {
        let p = self.t.screen(V(at.0, at.1));
        if let Some(marks) = &mut self.marks {
            marks.push(Mark::Dot(p, radius, argb));
        }
        if !self.pic.is_empty() {
            self.dot(p, radius as f64, argb)
        }
    }
}
pub(crate) fn frozen(marks: &mut Vec<Mark>, t: Transform, trace: &Trace) {
    let mut empty = RgbaImage::default();
    let mut canvas = Canvas {
        marks: Some(std::mem::take(marks)),
        pic: &mut empty,
        t,
    };
    canvas.shot(trace);
    *marks = canvas.marks.unwrap();
}
fn angle(ray: Option<Ray>) -> Option<f64> {
    ray.map(|r| {
        r.direction
            .1
            .atan2(r.direction.0)
            .to_degrees()
            .rem_euclid(360.)
    })
}
pub(crate) fn preview(
    pic: RgbaImage,
    dimensions: (u32, u32),
    engine: &Engine,
    trace: Option<&Trace>,
    options: Options,
    micros: u128,
    overlay: bool,
) -> Preview {
    compose(
        pic,
        dimensions,
        engine,
        Traces {
            source: trace,
            projected: None,
        },
        options,
        micros,
        overlay,
    )
    .0
}

pub(crate) struct Traces<'a> {
    pub source: Option<&'a Trace>,
    pub projected: Option<&'a Trace>,
}

/// Source measurements always describe the acquired frame. A second list of
/// marks is needed only when both a preview and a different live path are shown.
pub(crate) fn compose(
    mut pic: RgbaImage,
    dimensions: (u32, u32),
    engine: &Engine,
    traces: Traces<'_>,
    options: Options,
    micros: u128,
    overlay: bool,
) -> (Preview, Option<Vec<Mark>>) {
    let trace = traces.source;
    let mut alternate = None;
    let label = match engine.kind {
        Kind::Ricochet => i18n::high_noon(),
        Kind::Search => i18n::world_map_search(),
        Kind::Overlay => i18n::special_event(),
        Kind::Formation => i18n::formation(),
        Kind::Unknown => i18n::unconfirmed_scene(),
    }
    .to_owned();
    let (mut edges, mut enemies, mut ammo, mut heading) = (0, 0, None, None);
    let mut marks = vec![];
    if let Some(b) = &engine.last {
        edges = b.scene.edges.len();
        enemies = b.targets.len();
        ammo = b.ammo;
        heading = angle(b.aim);
        if options.lines || options.advice || options.targets || options.walls || options.shots {
            let shot = engine.shot();
            let visible = options.lines && !(options.hide_when_firing && shot.is_some());
            let projected = traces.projected.filter(|_| visible);
            let main = if options.preview {
                trace
            } else {
                projected.or(trace)
            };
            let capacity = if options.walls {
                b.scene.edges.len()
            } else {
                0
            } + if options.targets {
                8 * b.targets.len()
            } else {
                0
            } + if visible {
                main.map_or(0, |t| 5 * t.points.len())
            } else {
                0
            };
            let mut surface = Canvas {
                marks: overlay.then(|| Vec::with_capacity(capacity)),
                pic: &mut pic,
                t: b.transform,
            };
            if options.walls {
                for e in &b.scene.edges {
                    surface.segment(e.a, e.a + e.d, 0xd695ff, 3.);
                }
            }
            if let Some(path) = projected.filter(|_| options.preview) {
                let mut empty = RgbaImage::default();
                let mut live = Canvas {
                    marks: surface.marks.as_ref().map(|prefix| {
                        let mut marks =
                            Vec::with_capacity(capacity.max(prefix.len() + path.points.len() * 5));
                        marks.extend_from_slice(prefix);
                        marks
                    }),
                    pic: &mut empty,
                    t: b.transform,
                };
                live.path(path);
                alternate = live.marks;
            }
            if let Some(t) = main.filter(|_| visible) {
                surface.path(t)
            }
            let shared_from = surface.marks.as_ref().map_or(0, Vec::len);
            if let Some(shot) = shot.filter(|_| options.shots) {
                surface.shot(shot)
            }
            let mut recolor = None;
            if options.advice {
                if let Some(w) = engine.window.as_ref().filter(|_| options.positions) {
                    let ready = w.ready_for(main);
                    if alternate.is_some() && ready != w.ready_for(projected) {
                        recolor = Some(if ready { (READY, WAIT) } else { (WAIT, READY) });
                    }
                    surface.anchor(
                        dimensions,
                        (w.a, w.b),
                        b.body.map_or(V(4., 1.), |p| p.size),
                        w.ray,
                        ready,
                    );
                } else if engine.plan_id().is_none()
                    && let (Some(p), Some(a)) = (engine.pivot, &engine.advice)
                {
                    surface.arrow(p, a.dir, 4.)
                }
            }
            if options.targets {
                for t in &b.targets {
                    let p = t.center;
                    for dx in [-1., 1.] {
                        for dy in [-1., 1.] {
                            let c = p + V(1.4 * dx, 2.45 * dy);
                            surface.segment(c, c - V(dx * 0.5, 0.), LINE, 3.);
                            surface.segment(c, c - V(0., dy * 0.5), LINE, 3.);
                        }
                    }
                }
            }
            marks = surface.marks.unwrap_or_default();
            if let Some(live) = &mut alternate {
                let from = live.len();
                live.extend_from_slice(&marks[shared_from..]);
                // Reuse anchor geometry. Readiness depends on the visible path.
                if let Some((old, new)) = recolor {
                    for m in &mut live[from..] {
                        let (Mark::Dot(_, _, ink) | Mark::Line(_, _, ink, _)) = m;
                        if *ink == old {
                            *ink = new;
                        }
                    }
                }
            }
        }
    }
    (
        Preview {
            lab: None,
            layer: None,
            marks,
            dimensions,
            us: engine.stamp().map_or(0, |s| s.us),
            label,
            pic,
            edges,
            enemies,
            ammo,
            heading,
            bounces: trace.map_or(0, |p| p.normals.len()),
            micros,
            position: (0, 0),
        },
        alternate,
    )
}
pub(crate) fn recorded(s: &Snapshot, options: Options) -> Preview {
    let start = std::time::Instant::now();
    let mut pic = RgbaImage::from_pixel(700, 1120, Rgba([19, 29, 44, 255]));
    let scale = (640. / s.scene.size.0).min(1060. / s.scene.size.1);
    let mut canvas = Canvas {
        marks: None,
        pic: &mut pic,
        t: Transform {
            left: 350. - s.scene.size.0 * scale / 2.,
            floor: 560. + (42. - s.scene.size.1 / 2.) * scale,
            pitch: scale,
        },
    };
    for e in &s.scene.edges {
        canvas.segment(e.a, e.a + e.d, 0x94acc7, 4.)
    }
    let unit = s.scene.size.0 / 20.;
    for body in [s.player, s.other].into_iter().flatten() {
        for edge in body.edges() {
            canvas.segment(edge.a, edge.a + edge.d, 0x51c9ff, 4.)
        }
    }
    for t in &s.targets {
        canvas.circle(
            (t.center.0, t.center.1),
            (t.radius * scale).min(50.) as f32,
            0xff856b,
        )
    }
    if options.lines && !(options.hide_when_firing && s.layers.shot.is_some()) {
        canvas.path(s.layers.presented.as_ref().unwrap_or(&s.trace));
    }
    if let Some(t) = s.layers.shot.as_ref().filter(|_| options.shots) {
        canvas.shot(t);
    }
    if options.advice {
        if let Some((a, b, r, ready)) = s.release.filter(|_| options.positions) {
            canvas.anchor(
                (700, 1120),
                (a, b),
                s.player.map_or(V(4., 1.) * unit, |p| p.size),
                r,
                ready,
            )
        } else if let Some(r) = s.advice {
            canvas.arrow(r.origin, r.direction, 4. * unit)
        }
    }
    Preview {
        lab: None,
        layer: None,
        marks: vec![],
        dimensions: pic.dimensions(),
        us: s.us.max(0) as u64,
        label: String::new(),
        pic,
        edges: s.scene.edges.len(),
        enemies: s.targets.len(),
        bounces: s.trace.normals.len(),
        ammo: None,
        heading: angle(Some(s.ray)),
        micros: start.elapsed().as_micros(),
        position: (0, 0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn firing_switch_hides_only_prediction_and_keeps_the_shot_and_scene() {
        let mut engine = Engine::default();
        engine.set_advice(false);
        lastwar::event_ricochet::laboratory::synthetic(10, &mut engine);
        let mut board = engine.last.clone().unwrap();
        let mut pose = |id, ammo| {
            board.ammo = Some(ammo);
            engine
                .update_with_other(
                    board.clone(),
                    None,
                    runtime::Stamp {
                        id,
                        us: id * 16667,
                        revision: 5,
                    },
                )
                .unwrap()
        };
        pose(12, 3);
        let trace = pose(13, 2);
        let opts = Options {
            walls: true,
            targets: true,
            shots: true,
            hide_when_firing: true,
            ..Default::default()
        };
        let (hidden, alt) = compose(
            Default::default(),
            (640, 1080),
            &engine,
            Traces {
                source: Some(&trace),
                projected: Some(&trace),
            },
            opts,
            0,
            true,
        );
        assert!(alt.is_none());
        let has = |color| {
            hidden
                .marks
                .iter()
                .any(|mark| matches!(mark,Mark::Line(_,_,ink,_) if *ink==color))
        };
        assert!(!has(PATH));
        assert!(has(0xff96dc) && has(0xd695ff) && has(LINE));
        let manual = preview(
            Default::default(),
            hidden.dimensions,
            &engine,
            Some(&trace),
            Options {
                hide_when_firing: false,
                lines: false,
                ..opts
            },
            0,
            true,
        );
        assert_eq!(manual.marks, hidden.marks);
    }

    #[test]
    fn anchor_reaches_client_edge_beyond_first_wall() {
        use lastwar::targeting::{Candidate, Window};
        let mut engine = Engine::default();
        lastwar::event_ricochet::laboratory::synthetic(60, &mut engine);
        let board = engine.last.as_mut().unwrap();
        board.transform = Transform {
            left: 50.,
            floor: 900.,
            pitch: 20.,
        };
        let origin = V(10., 30.);
        let dir = V(1., 0.);
        engine.window = Some(Window {
            a: V(9., 33.),
            b: V(11., 33.),
            ray: Ray {
                origin,
                direction: dir,
            },
            start: 0,
            stop: 1,
            ready: false,
            route: Candidate {
                dir,
                span: 1.,
                target: 0,
                faces: vec![],
                normals: vec![],
            },
        });
        let p = preview(
            RgbaImage::default(),
            (700, 1000),
            &engine,
            None,
            Options {
                targets: false,
                ..Default::default()
            },
            0,
            true,
        );
        assert!(p.marks.iter().any(|m| matches!(m, Mark::Line(_, V(x,y),..)
            if (*x-700.).abs()<0.01 && (*y-660.).abs()<0.01)));
    }
    #[test]
    fn overlay_and_raster_can_be_requested_independently() {
        let mut engine = Engine::default();
        let lab = lastwar::event_ricochet::laboratory::synthetic(120, &mut engine);
        let dimensions = (700, 1120);
        let walls = Options {
            walls: true,
            lines: false,
            advice: false,
            targets: false,
            ..Options::default()
        };
        let overlay = preview(
            RgbaImage::default(),
            dimensions,
            &engine,
            Some(&lab.trace),
            walls,
            0,
            true,
        );
        assert!(overlay.pic.is_empty());
        assert_eq!(overlay.marks.len(), lab.scene.edges.len());
        let inactive = preview(
            RgbaImage::default(),
            dimensions,
            &engine,
            Some(&lab.trace),
            Options {
                walls: false,
                ..walls
            },
            0,
            true,
        );
        assert!(inactive.marks.is_empty());
        let raster = preview(
            RgbaImage::new(700, 1120),
            dimensions,
            &engine,
            Some(&lab.trace),
            walls,
            0,
            false,
        );
        assert!(raster.marks.is_empty());
        assert!(raster.pic.pixels().any(|p| p.0[3] > 0));
    }
}
