use super::{asset::*, recognition::pct, *};
use layout::{CENTER, Size};
mod guide;

/// The arena scales about the client centre, while the HUD follows its edges.
#[derive(Clone, Copy)]
struct Viewport {
    client: Rect,
    arena: Rect,
    mobile: bool,
    hud: Rect,
    ammo_row: f64,
    tray: Rect,
}
impl Viewport {
    fn new(client: Rect) -> Self {
        let mobile = (RATIOMIN..=RATIOMAX).contains(&(client.h / client.w));
        let arena = if mobile {
            client
        } else {
            client.place(Size::Fit(ASPECT), CENTER)
        };
        let hud = if mobile {
            client
        } else {
            client.place(Size::Fit(ASPECT), layout::BOTTOM)
        };
        let row = if mobile { AMMOY / HEIGHT } else { AMMO };
        let tray = hud.relative(Rect::new(
            AMMOX / WIDTH - 0.043,
            row - 0.032,
            5. * AMMOSTEP / WIDTH + 0.086,
            0.064,
        ));
        Self {
            client,
            arena,
            mobile,
            hud,
            ammo_row: row,
            tray,
        }
    }
}

/// Working storage retains capacity only within one instance. No borrowed frame
/// or platform capture resource survives a detection pass.
#[derive(Default)]
pub(crate) struct Scratch {
    groups: Vec<(V, usize)>,
    pub(super) grid: board::GridEvidence,
    pub(super) guide_samples: usize,
    pub(super) shooter: Option<V>,
    pub(super) recent: bool,
    points: Vec<V>,
    offsets: Vec<f64>,
    pub(super) secondary: Option<Body>,
    pub(super) expected: Option<Body>,
    pub(super) now_us: u64,
    curtain: Curtain,
    companion: Option<(V, V, bool)>,
}
impl Scratch {
    pub(super) fn reset(&mut self) {
        self.curtain = Curtain::default();
        self.clear_board();
    }
    pub(super) fn clear_board(&mut self) {
        self.secondary = None;
        self.expected = None;
        self.companion = None;
        self.grid.samples = 0;
        self.guide_samples = 0;
        self.shooter = None;
        self.recent = false;
    }
}

/// At the end of a transition the side walls can already be visible while
/// the curtain still covers a large part of the map. Wait for clear frames
/// before letting the first grid into the cache.
#[derive(Default)]
struct Curtain {
    since: Option<u64>,
    clear_since: Option<u64>,
    active: bool,
}
impl Curtain {
    fn covered(&mut self, f: Frame, area: Rect, game: bool, now: u64) -> bool {
        if !self.active && game {
            self.since = None;
            return false;
        }
        let (mut count, mut upper, mut lower) = (0, 0, 0);
        for y in 0..10 {
            for x in 0..8 {
                let (u, v) = area.uv((x as f64 + 0.5) / 8., (y as f64 + 0.5) / 10.);
                let color = f.sample(u, v);
                if warm(color) {
                    count += 1;
                    upper += i32::from(y < 3 && muted(color));
                    lower += i32::from(y >= 7 && curtain_red(color));
                }
            }
        }
        if self.active {
            if game && count < 35 {
                if now.saturating_sub(*self.clear_since.get_or_insert(now)) >= 60_000 {
                    *self = Self::default();
                }
            } else {
                self.clear_since = None;
            }
        } else if count >= 59 && upper >= 10 && lower >= 10 {
            self.active = now.saturating_sub(*self.since.get_or_insert(now)) >= 32_000;
        } else {
            self.since = None;
        }
        self.active
    }
}
pub(crate) fn detect_board(
    f: Frame,
    client: Rect,
    cache: Option<&Board>,
    work: &mut Scratch,
) -> Option<(Rect, Board)> {
    let view = Viewport::new(client);
    let area = view.arena;
    let mobile = view.mobile;
    let walls = [0.02, 0.934]
        .into_iter()
        .all(|x| pct(f, area, [x, 0.12, 0.046, 0.61], brick) > 0.62);
    let footer = if mobile { floor_mobile() } else { FLOOR };
    let banner = pct(f, area, [0.22, 0.33, 0.56, 0.06], transition);
    let game =
        walls && banner < 0.50 && pct(f, area, [0.11, 0.12, 0.78, footer - 0.15], sky) > 0.12;
    if work.curtain.covered(f, area, game, work.now_us) {
        return None;
    }
    if game {
        let t = Transform {
            left: area.x + area.w * LEFT / WIDTH,
            floor: area.y + footer * area.h,
            pitch: area.w * BOARDWIDTH / WIDTH / 20.,
        };
        let (targets, body) = actors(f, t, work);
        let ammo = ammo(f, view);
        let cells = work.grid.read(
            f,
            t,
            &targets,
            [body, work.secondary],
            if mobile { 0. } else { area.y + area.h * HEADER },
            cache,
        );
        let scene = cache
            .filter(|c| c.cells == cells)
            .map(|c| c.scene.clone())
            .unwrap_or_else(|| std::sync::Arc::new(build_scene(&cells)));
        let hint = cache
            .filter(|b| {
                work.recent
                    && std::sync::Arc::ptr_eq(&scene, &b.scene)
                    && b.ammo == ammo
                    && b.transform.left == t.left
                    && b.transform.floor == t.floor
                    && b.transform.pitch == t.pitch
            })
            .and_then(|b| guide::hint(b, body));
        let aim = guide::guide(f, view, t, body, &scene, work, hint);
        return Some((
            area,
            Board {
                transform: t,
                cells,
                scene,
                body,
                targets,
                ammo,
                aim,
            },
        ));
    }
    None
}
fn floor_mobile() -> f64 {
    super::asset::BOTTOM / HEIGHT
}
fn ammo(f: Frame, view: Viewport) -> Option<u8> {
    let r = view.hud;
    let y = view.ammo_row;
    let mut count = 0;
    for i in 0..6 {
        let x = (AMMOX + AMMOSTEP * i as f64) / WIDTH;
        let region = [x - 0.018, y - 0.014, 0.036, 0.028];
        if pct(f, r, region, gold) > 0.12 {
            count += 1
        } else if pct(f, r, region, empty_slot) < 0.14 {
            return None;
        }
    }
    Some(count)
}

/// Both scans use a separable grid. Round each sample coordinate once per
/// axis, with the same nearest-pixel convention as sparse Frame::sample.
struct Rows<'a, const N: usize> {
    height: usize,
    columns: vision::Columns<'a, N>,
    transform: Transform,
}
impl<'a, const N: usize> Rows<'a, N> {
    fn new(frame: Frame<'a>, transform: Transform, per_tile: f64) -> Self {
        let columns = frame.columns(|x| transform.screen(V(x as f64 / per_tile, 0.)).0);
        Self {
            height: frame.height,
            columns,
            transform,
        }
    }
    fn at(&self, y: f64) -> impl Fn(usize) -> vision::Pixel + '_ {
        let py = (self.transform.screen(V(0., y)).1.round() as usize).min(self.height - 1);
        self.columns.row(py)
    }
}

fn actors(f: Frame, t: Transform, work: &mut Scratch) -> (Vec<Target>, Option<Body>) {
    let sample = |x: f64, y: f64| {
        let p = t.screen(V(x, y));
        f.sample(p.0, p.1)
    };
    let groups = &mut work.groups;
    groups.clear();
    let heads = Rows::<140>::new(f, t, 7.);
    for y in 0..(42 * 7) {
        let yy = y as f64 / 7.;
        let color = heads.at(yy);
        for x in 0..140 {
            if !crest(color(x)) {
                continue;
            }
            let p = V(x as f64 / 7., yy);
            if let Some((v, n)) = groups
                .iter_mut()
                .find(|(v, _)| (v.0 - p.0).abs() < 1. && (v.1 - p.1).abs() < 1.)
            {
                *n += 1;
                *v = *v + (p - *v) * (1. / *n as f64)
            } else {
                groups.push((p, 1))
            }
        }
    }
    let mut targets: Vec<Target> = vec![];
    for &(p, n) in groups.iter() {
        if n < 9 {
            continue;
        }
        let mut face = 0;
        let mut coat = 0;
        for j in 8..29 {
            for i in -10..10 {
                let pixel = sample(p.0 + i as f64 / 7., p.1 + j as f64 / 7.);
                if j > 16 && coat_color(pixel) {
                    coat += 1
                }
                if j < 20 && face_color(pixel) {
                    face += 1
                }
            }
        }
        let center = p + V(0., 2.5);
        if face >= 10 && coat >= 11 && targets.iter().all(|e| (e.center - center).len() > 2.) {
            targets.push(Target {
                center,
                radius: 0.88,
                velocity: V::default(),
            })
        }
    }
    let player = carriers(&Rows::new(f, t, 10.), &sample, &targets, work).or_else(|| {
        let body = work.expected?;
        let V(x, y) = body.center;
        // The old overlay can cut the strip into fragments. Use the last
        // observation to narrow the search, then measure both visible ends.
        let mut first = None;
        let mut last = 0.;
        let mut visible = 0;
        for i in -54..=54 {
            let xx = x + i as f64 * 0.05;
            if !(0.0..20.).contains(&xx) {
                continue;
            }
            let n = (-2..=2)
                .filter(|&j| strip(sample(xx, y + j as f64 * 0.16)))
                .count();
            if n >= 3 {
                first.get_or_insert(xx);
                last = xx;
                visible += 1;
            }
        }
        let first = first?;
        if visible < 44 || !(3.45..=4.28).contains(&(last - first)) {
            return None;
        }
        let center = V((first + last) * 0.5, y);
        if targets
            .iter()
            .any(|t| (t.center - center + V(0., 2.6)).len() < 1.)
        {
            return None;
        }
        let rider_points = (0..100)
            .filter(|k| {
                rider(sample(
                    center.0 - 1. + (k % 10) as f64 * 0.2,
                    y - 3.5 + (k / 10) as f64 * 0.3,
                ))
            })
            .count();
        if rider_points < 2 {
            return None;
        }
        work.secondary = work.secondary.filter(|s| (s.center - center).len() > 1.);
        Some(Body {
            center,
            size: body.size,
            velocity: V::default(),
            low: f64::NAN,
            high: f64::NAN,
        })
    });
    (targets, player)
}

fn carriers(
    rows: &Rows<'_, 200>,
    sample: &impl Fn(f64, f64) -> vision::Pixel,
    targets: &[Target],
    work: &mut Scratch,
) -> Option<Body> {
    let mut best = 0;
    let mut player = None;
    let mut other = None;
    let mut previous = None;
    // Bridge dark seams between the two platform bricks. Test several rows
    // and independent samples above and below to reject connected terrain.
    for row in (4 * 4..42 * 4).rev() {
        let y = row as f64 / 4.;
        let color = rows.at(y);
        let mut hits = (0..200).filter(|&x| strip(color(x))).peekable();
        while let Some(first) = hits.next() {
            let mut last = first;
            while let Some(x) = hits.next_if(|&x| x <= last + 4) {
                last = x;
            }
            if !(35..=43).contains(&(last - first + 1)) {
                continue;
            }
            let x = (first + last) as f64 / 20.;
            if previous.is_some_and(|c: V| (c.0 - x).abs() < 0.25 && (c.1 - y).abs() < 1.) {
                continue;
            }
            let solid = |yy: f64| {
                (-3..=3)
                    .filter(|i| strip(sample(x + *i as f64 * 0.51, yy)))
                    .count()
                    >= 4
            };
            if !solid(y) {
                continue;
            }
            let mut top = y;
            let mut bottom = y;
            while top > y - 1.3 && solid(top - 0.05) {
                top -= 0.05;
            }
            while bottom < y + 1.3 && solid(bottom + 0.05) {
                bottom += 0.05;
            }
            if !(0.63..1.26).contains(&(bottom - top)) {
                continue;
            }
            let y = (top + bottom) * 0.5;
            let center = V(x, y);
            previous = Some(center);
            let green = (0..100)
                .filter(|k| {
                    rider(sample(
                        x - 1.0 + (k % 10) as f64 * 0.2,
                        top - 3. + (k / 10) as f64 * 0.30,
                    ))
                })
                .count();
            let body = Body {
                center,
                size: V(4., 1.),
                velocity: V::default(),
                low: f64::NAN,
                high: f64::NAN,
            };
            let enemy = targets
                .iter()
                .any(|t| (t.center - (center - V(0., 2.62))).len() < 0.8);
            // A scrolling announcement can put green pixels over a ledge.
            // A carrier must fit the board and its rider, and cannot jump
            // across the board between adjacent observations.
            let fits = (1.95..=18.05).contains(&x) && y >= 5.5;
            let nearby = work
                .expected
                .is_none_or(|p| (p.center - center).len() < 3.5);
            if fits && nearby && green >= 2 && green > best && !enemy {
                best = green;
                player = Some(body);
            }
            if green < 2
                && (enemy
                    || [-1., 1.].into_iter().all(|sign| {
                        let count = (-3..=3)
                            .filter(|&i| strip(sample(x + i as f64 * 0.52, y + sign * 0.76)))
                            .count();
                        count <= 1
                    }))
                && [-2.3, 2.3].into_iter().all(|dx| {
                    let xx = x + dx;
                    !(0.0..20.).contains(&xx)
                        || [-0.25, 0., 0.25]
                            .into_iter()
                            .all(|dy| !strip(sample(xx, y + dy)))
                })
                && (other.is_none() || enemy)
            {
                other = Some(body)
            }
        }
    }
    // A free strip must translate before it can be removed from the grid.
    work.companion = other.map(|b| {
        let c = b.center;
        if let Some((first, last, tracked)) = work.companion
            && (last - c).len() < 2.5
        {
            (first, c, tracked || (first - c).len() > 0.40)
        } else {
            (c, c, false)
        }
    });
    work.secondary = other.filter(|_| work.companion.is_some_and(|v| v.2));
    player
}
