pub use super::motion::Tracker;
use super::motion::{TouchFit, advance, projected};
use super::{
    background::{Query, Search},
    targeting::*,
    *,
};
use crate::layers::Layers;
use runtime::{Session, Stamp};

// A brief gap in the dashed guide can hide the muzzle while the board,
// platform and target remain measurable. Only the spatial anchor can coast.
const ANCHOR_GRACE_US: u64 = 150_000;

/// The most recent measured trajectory at the ammo transition. Geometry and
/// identity are retained even after a hit changes the next observation.
#[derive(Clone, Debug)]
pub struct ShotSnapshot {
    pub stamp: Stamp,
    pub source: Stamp,
    pub trace: Trace,
    pub ray: Ray,
    pub body: Option<Body>,
    pub targets: Vec<Target>,
    pub plan: Option<Window>,
    pub until_us: u64,
}

#[derive(Default)]
struct Shots {
    fired: bool,
    ammo: Option<u8>,
    last: Option<ShotSnapshot>,
    flight: Option<ShotSnapshot>,
}
impl Shots {
    fn observe(&mut self, stamp: Stamp, ammo: Option<u8>) -> bool {
        self.fired = false;
        let Some(ammo) = ammo.filter(|&count| count <= 6) else {
            return false;
        };
        let previous = self.ammo.replace(ammo);
        if previous != ammo.checked_add(1) {
            return false;
        }
        self.fired = true;
        self.flight = self.last.take().filter(|s| {
            s.source.revision == stamp.revision && stamp.us.saturating_sub(s.source.us) <= 100_000
        });
        if let Some(shot) = &mut self.flight {
            shot.stamp = stamp;
            let distance: f64 = shot
                .trace
                .points
                .windows(2)
                .map(|p| (p[1] - p[0]).len())
                .sum();
            shot.until_us = stamp
                .us
                .saturating_add((distance * 1e6 / logical_speed()).round() as u64);
        }
        true
    }
    fn remember(
        &mut self,
        stamp: Stamp,
        board: &Board,
        ray: Ray,
        path: &Trace,
        window: &Option<Window>,
    ) {
        let shot = self.last.get_or_insert_with(|| ShotSnapshot {
            stamp,
            source: stamp,
            trace: Trace::default(),
            ray,
            body: None,
            targets: Vec::new(),
            plan: None,
            until_us: 0,
        });
        shot.source = stamp;
        shot.ray = ray;
        shot.body = board.body;
        shot.trace.clone_from(path);
        shot.targets.clone_from(&board.targets);
        shot.plan.clone_from(window);
    }
}

// Stationary levels have no carrier pose. Project the coat onto the first
// guide, then refine once where two sufficiently distinct guide lines meet.
// The dash nearest the pistol may be hidden and is not a stable reference.
struct StationaryPivot {
    center: V,
    first: Option<Ray>,
}

impl StationaryPivot {
    fn new(ray: Ray, actor: Option<V>) -> Self {
        let reach = actor
            .map(|p| (ray.origin - p).dot(ray.direction))
            .filter(|d| (-0.5..=7.5).contains(d))
            .unwrap_or(2.4);
        Self {
            center: ray.origin - ray.direction * reach,
            first: Some(ray),
        }
    }

    fn observe(&mut self, ray: Ray, actor: Option<V>) {
        if actor.is_some_and(|p| (p - self.center).len() > 2.0) {
            *self = Self::new(ray, actor);
            return;
        }
        let Some(first) = self.first else { return };
        let det = first.direction.cross(ray.direction);
        if det.abs() < 0.5 {
            return;
        }
        let t = (ray.origin - first.origin).cross(ray.direction) / det;
        let point = first.origin + first.direction * t;
        if (point - self.center).len() <= 1.2 && (point - ray.origin).dot(ray.direction) <= 0.5 {
            self.center = point;
            self.first = None;
        }
    }
}

#[derive(Default)]
pub struct Engine {
    pub policy: Policy,
    pub positions: bool,
    pub last: Option<Board>,
    pub models: usize,
    pub kind: Kind,
    pub pivot: Option<V>,
    stationary: Option<StationaryPivot>,
    pub advice: Option<Candidate>,
    pub window: Option<Window>,
    pub layers: Layers,
    work: recognition::Scratch,
    motion: Tracker,
    keeper: Keeper,
    sweeps: SweepCache,
    background: Option<Search>,
    stamp: Option<Stamp>,
    measured_aim_us: Option<u64>,
    next_probe: u64,
    precise: bool,
    other: Option<Body>,
    fit: TouchFit,
    shots: Shots,
    hidden: Option<Window>,
    locked_targets: Vec<V>,
    lock_id: u64,
    uncertain_since: Option<u64>,
    disabled: bool,
    first_frame_after_cut: bool,
    other_motion: Tracker,
}
impl Engine {
    /// Use a bounded worker for per-instance live advice. Offline replay stays synchronous.
    pub fn enable_background(&mut self, instance: runtime::host::InstanceId) {
        self.background = Some(Search::new(instance));
        self.clear_paths()
    }
    pub(crate) fn stop_background(&mut self) {
        self.background = None;
    }
    fn clear_paths(&mut self) {
        if let Some(bg) = &mut self.background {
            bg.invalidate()
        }
        self.pivot = None;
        self.keeper = Keeper::default();
        self.sweeps = SweepCache::default();
        self.advice = None;
        self.window = None;
        self.next_probe = 0;
        self.hidden = None;
        self.locked_targets.clear();
        self.uncertain_since = None;
    }
    pub fn set_policy(&mut self, mut policy: Policy) {
        policy.limit = policy.limit.min(MAX_REFLECTIONS);
        if self.policy != policy {
            self.policy = policy;
            self.clear_paths()
        }
    }
    pub fn stamp(&self) -> Option<Stamp> {
        self.stamp
    }
    pub fn refresh(&mut self) -> Option<Trace> {
        let time = self.stamp?;
        let board = self.last.take()?;
        self.solve_board(board, time)
    }
    pub fn shot_snapshot(&self) -> Option<&ShotSnapshot> {
        self.shots
            .flight
            .as_ref()
            .filter(|s| self.stamp.is_some_and(|t| t.us < s.until_us))
    }
    pub fn shot(&self) -> Option<&Trace> {
        self.shot_snapshot().map(|s| &s.trace)
    }
    pub fn fired_this_frame(&self) -> bool {
        self.shots.fired
    }
    pub fn sampled_tiles(&self) -> usize {
        self.work.event.grid.samples
    }
    pub fn guide_samples(&self) -> usize {
        self.work.event.guide_samples
    }
    pub fn other(&self) -> Option<Body> {
        self.other
    }
    pub fn touch_point(&self) -> Option<V> {
        self.fit.point
    }
    pub fn plan_id(&self) -> Option<u64> {
        (self.window.is_some() || self.hidden.is_some()).then_some(self.lock_id)
    }
    pub fn set_advice(&mut self, enabled: bool) {
        if self.disabled == enabled {
            self.disabled = !enabled;
            self.clear_paths()
        }
    }
    pub fn projected_trace(&self, age_us: u64) -> Option<Trace> {
        if age_us == 0 || age_us > 80_000 || self.first_frame_after_cut {
            return None;
        }
        let board = self.last.as_ref()?;
        let aim = board.aim.filter(|_| board.ammo != Some(0))?;
        let dt = age_us as f64 * 1e-6;
        let advance_body = |body: Option<Body>| {
            let Some(p) = body else {
                return Some((None, V::default()));
            };
            if p.velocity.len() < 0.05 {
                return Some((body, V::default()));
            }
            let next = advance(p, dt)?;
            let delta = next.center - p.center;
            (delta.len() <= 1.2).then_some((Some(next), delta))
        };
        let (next, delta) = advance_body(board.body.map(|p| self.motion.display_body(p)))?;
        let (other, gate_delta) =
            advance_body(self.other.map(|p| self.other_motion.display_body(p)))?;
        let mut targets = std::borrow::Cow::Borrowed(board.targets.as_slice());
        if targets.iter().any(|t| t.velocity.len() > 0.05) {
            for target in targets.to_mut() {
                if let (Some(gate), Some(future)) = (self.other, other)
                    && (target.center - (gate.center - V(0., 2.6))).len() < 1.
                    && (target.velocity - gate.velocity).len() < 0.05
                {
                    target.center = target.center + gate_delta;
                    target.velocity = future.velocity;
                } else {
                    let offset = target.velocity * dt;
                    if offset.len() > 1.2 {
                        return None;
                    }
                    target.center = target.center + offset;
                }
            }
        } else if delta.len() + gate_delta.len() < 1e-6 {
            return None;
        }
        let ray = if delta.len() > 1e-6 {
            let pivot = self.pivot_for(board, aim);
            let on_guide =
                aim.origin + aim.direction * (pivot.origin - aim.origin).dot(aim.direction);
            projected(aim, on_guide, delta, self.fit.point)
        } else {
            aim
        };
        Some(scene_field(&board.scene, next, other, &targets).solve(ray, self.policy.limit))
    }
    fn pivot_for(&self, board: &Board, aim: Ray) -> Ray {
        let origin = if self.precise {
            aim.origin
        } else if let Some(body) = board.body {
            body.center - V(0., 2.65)
        } else {
            self.stationary.as_ref().map_or(aim.origin, |p| p.center)
        };
        Ray { origin, ..aim }
    }
    fn clear_motion(&mut self) {
        self.stationary = None;
        self.measured_aim_us = None;
        self.motion = Tracker::default();
        self.other_motion = Tracker::default();
        self.other = None;
        self.fit = TouchFit::default();
        self.shots = Shots::default();
    }
    pub fn update(&mut self, board: Board, time: Stamp) -> Option<Trace> {
        self.accept(board, None, time, false)
    }
    /// Exact laboratory poses do not need the image based velocity estimator.
    pub fn update_with_other(
        &mut self,
        board: Board,
        other: Option<Body>,
        time: Stamp,
    ) -> Option<Trace> {
        self.accept(board, other, time, true)
    }
    fn accept(
        &mut self,
        mut board: Board,
        other: Option<Body>,
        time: Stamp,
        precise: bool,
    ) -> Option<Trace> {
        let now = time.us;
        let changed = self.last.as_ref().is_none_or(|b| b.cells != board.cells);
        let cut = self
            .stamp
            .is_some_and(|s| now < s.us || now - s.us > 350_000 || s.revision != time.revision);
        self.first_frame_after_cut = changed || cut;
        if changed || cut {
            self.clear_motion();
            if changed || !precise || self.plan_id().is_none() {
                self.clear_paths();
            }
            if changed {
                self.models += 1;
            }
        }
        self.precise = precise;
        self.stamp = Some(time);
        self.other = other;
        if !precise {
            if let Some(p) = board.body.as_mut()
                && !(p.low.is_finite() && p.high.is_finite())
            {
                self.motion.update(p, now);
            }
            if let Some(q) = self.other.as_mut() {
                self.other_motion.update(q, now);
                for target in &mut board.targets {
                    if (target.center - (q.center - V(0., 2.6))).len() < 1.0 {
                        target.velocity = q.velocity;
                    }
                }
            }
        }
        if self.shots.observe(time, board.ammo) {
            self.measured_aim_us = None;
            self.fit = TouchFit::default();
            if !self.precise {
                board.aim = None;
            }
        }
        if let Some(ray) = board.aim {
            if !precise && board.body.is_none() {
                let actor = self.work.event.shooter.take();
                let p = self
                    .stationary
                    .get_or_insert_with(|| StationaryPivot::new(ray, actor));
                p.observe(ray, actor);
            } else {
                self.stationary = None;
            }
            self.measured_aim_us = Some(now);
            self.fit.observe(now, ray);
        }
        self.solve_board(board, time)
    }
    fn suspend(&mut self) {
        if let Some(mut w) = self.window.take() {
            w.ready = false;
            self.hidden = Some(w);
        }
        self.advice = None;
        self.pivot = None;
    }
    // The detector returns targets in scan order. Restore their stable order
    // before path solving so animated heads cannot swap two enemy identities.
    fn reconcile(&mut self, b: &mut Board, now: u64) -> bool {
        let count = self.locked_targets.len();
        if count == 0 {
            return true;
        }
        let mut same = count == b.targets.len();
        if same {
            for (slot, &center) in self.locked_targets.iter().enumerate() {
                let Some((k, _)) = b.targets[slot..]
                    .iter()
                    .enumerate()
                    .filter_map(|(k, t)| {
                        let d = (center - t.center).len();
                        (d < t.radius.max(0.65)).then_some((k, d))
                    })
                    .min_by(|a, b| a.1.total_cmp(&b.1))
                else {
                    same = false;
                    break;
                };
                b.targets.swap(slot, slot + k);
            }
        }
        if same {
            self.uncertain_since = None;
            return true;
        }
        // The death animation can briefly show the hat and coat again after
        // impact. Require a longer observation before adding an enemy back.
        let confirmation_us = if b.targets.len() > count {
            400_000
        } else {
            160_000
        };
        if self.precise
            || now.saturating_sub(*self.uncertain_since.get_or_insert(now)) >= confirmation_us
        {
            self.clear_paths();
            true
        } else {
            self.suspend();
            false
        }
    }
    fn solve_board(&mut self, mut board: Board, time: Stamp) -> Option<Trace> {
        let now = time.us;
        if !self.positions && self.plan_id().is_some() {
            self.clear_paths();
        }
        let confirmed = self.reconcile(&mut board, now);
        if self.plan_id().is_none()
            && self.last.as_ref().is_some_and(|b| {
                b.targets.len() != board.targets.len()
                    || b.targets
                        .iter()
                        .zip(&board.targets)
                        .any(|(p, q)| (p.center - q.center).len() > 0.5)
            })
        {
            self.clear_paths();
        }
        let aim = board.aim.filter(|_| board.ammo != Some(0));
        let path =
            aim.map(|r| moving_field(&board, board.body, self.other).solve(r, self.policy.limit));
        // Do not restore a suspended plan or start a new search without
        // a measured ray. Neither refresh nor a missing frame extends the grace.
        let hold_anchor = !self.precise
            && self.window.is_some()
            && board.ammo != Some(0)
            && !self.shots.fired
            && self
                .measured_aim_us
                .is_some_and(|at| now.saturating_sub(at) <= ANCHOR_GRACE_US);
        if confirmed
            && !self.disabled
            && !board.targets.is_empty()
            && (aim.is_some() || hold_anchor)
        {
            let pivot = aim.map(|ray| self.pivot_for(&board, ray));
            self.pivot = pivot.map(|r| r.origin);
            if self.window.is_none() {
                self.window = self.hidden.take();
            }
            if self.window.is_some() && (board.body.is_none() || self.other.is_some()) {
                self.suspend();
            } else if let Some(w) = &mut self.window {
                self.advice = None;
                if !w.assess(&board, path.as_ref(), now, self.policy.limit) {
                    self.clear_paths();
                }
            } else if let Some(pivot) = pivot {
                self.search(&board, pivot, time);
                if let Some(w) = &mut self.window {
                    let _ = w.assess(&board, path.as_ref(), now, self.policy.limit);
                    self.lock_id = self.lock_id.wrapping_add(1);
                    self.locked_targets = board.targets.iter().map(|t| t.center).collect();
                    self.advice = None;
                    if let Some(bg) = &mut self.background {
                        bg.invalidate();
                    }
                }
            }
        } else {
            self.suspend();
        }
        if let (Some(ray), Some(trace)) = (aim, &path) {
            self.shots.remember(time, &board, ray, trace, &self.window)
        }
        self.last = Some(board);
        path
    }
    fn search(&mut self, board: &Board, pivot: Ray, time: Stamp) {
        let now = time.us;
        let probe = (self.positions
            && self.other.is_none()
            && now >= self.next_probe
            && planner::eligible_carrier(board).is_some())
        .then(|| {
            self.next_probe = now.saturating_add(250_000);
            0
        });
        let ready;
        let routes = if let Some(bg) = &mut self.background {
            let q = Query {
                board,
                other: self.other,
                pivot,
                source: time,
                model: self.models,
                policy: self.policy,
                positions: self.positions,
            };
            if self.advice.as_ref().is_some_and(|r| !bg.keep(q, r)) {
                self.advice = None;
            }
            if let Some(r) = bg.poll(q, probe) {
                self.window = r.window;
                ready = r.routes;
                &ready[..]
            } else {
                return;
            }
        } else {
            if let Some(slot) = probe {
                self.window = release(board, pivot, self.policy, now, slot);
                if self.window.is_some() {
                    return;
                }
            }
            self.sweeps
                .routes(board, self.other, pivot.origin, self.policy.limit)
        };
        let best = prefer(routes, &board.targets, pivot, self.policy);
        self.advice = self.keeper.select(routes, best, now);
    }
}
impl Session for Engine {
    type Output = Trace;
    fn reset(&mut self) {
        self.clear_paths();
        self.stamp = None;
        self.last = None;
        self.clear_motion();
        self.kind = Kind::Unknown;
        self.layers.reset();
        self.work.event.reset();
        self.work.reset_panels();
    }
    fn process(&mut self, frame: Frame, time: Stamp, client: Rect) -> Option<Trace> {
        if self.stamp.is_some_and(|s| {
            s.revision > time.revision
                || (s.revision == time.revision && (s.id >= time.id || s.us > time.us))
        }) {
            return None;
        }
        if self.stamp.is_some_and(|s| s.us > time.us) {
            self.reset();
        }
        self.work.event.now_us = time.us;
        let recent = self
            .stamp
            .filter(|s| s.revision == time.revision && time.us.saturating_sub(s.us) <= 75_000);
        self.work.event.recent = recent.is_some();
        self.work.event.guide_samples = 0;
        self.work.event.expected = recent.and_then(|s| {
            let p = self.last.as_ref()?.body?;
            Some(advance(p, (time.us - s.us) as f64 * 1e-6).unwrap_or(p))
        });
        let observation =
            recognition::observe_cached(frame, client, self.last.as_ref(), &mut self.work);
        self.layers.update(time.us, observation.layers);
        self.kind = self.layers.confirmed(observation.kind);
        if self.kind != Kind::Ricochet {
            self.clear_paths();
            self.work.event.clear_board();
            self.last = None;
            self.clear_motion();
            self.stamp = Some(time);
            return None;
        }
        self.accept(observation.board?, self.work.event.secondary, time, false)
    }
}
#[test]
fn rotating_muzzle_preserves_advice_but_moves_measured_trace() {
    let mut engine = Engine::default();
    let center = V(8., 21.);
    let mut board = Board {
        transform: Transform {
            left: 0.,
            floor: 42.,
            pitch: 1.,
        },
        cells: vec![0; 840],
        scene: std::sync::Arc::new(Scene {
            size: V(20., 42.),
            edges: vec![],
        }),
        targets: vec![Target {
            center: V(15., 15.),
            radius: 1.,
            velocity: V::default(),
        }],
        body: None,
        ammo: Some(6),
        aim: None,
    };
    let mut initial = None;
    for (id, angle) in [0., 0.9, 2.2, 4.5, 5.9].into_iter().enumerate() {
        let direction = V(1., 0.).rotated(angle);
        let origin = center + direction * (2.4 + id as f64 * 0.15);
        board.aim = Some(Ray { origin, direction });
        let trace = engine
            .update(
                board.clone(),
                Stamp {
                    id: id as u64,
                    us: id as u64 * 33_333,
                    revision: 1,
                },
            )
            .unwrap();
        assert!((trace.points[0] - origin).len() < 1e-6);
        let pivot = engine.pivot.unwrap();
        let route = engine.advice.as_ref().unwrap();
        assert!((pivot - center).len() < 1e-6);
        assert!(route.dir.dot(*initial.get_or_insert(route.dir)) > 0.999999);
    }
}

#[test]
fn stationary_aim_reuses_the_sweep_until_a_collision_input_changes() {
    use std::sync::Arc;
    let mut engine = Engine::default();
    let mut board = Board {
        transform: Transform {
            left: 0.,
            floor: 42.,
            pitch: 1.,
        },
        cells: vec![],
        scene: Arc::new(Scene {
            size: V(20., 42.),
            edges: vec![],
        }),
        targets: vec![Target {
            center: V(15., 20.),
            radius: 1.,
            velocity: V::default(),
        }],
        body: None,
        ammo: Some(6),
        aim: None,
    };
    let mut ray = Ray {
        origin: V(10., 20.),
        direction: V(1., 0.),
    };
    let search = |engine: &mut Engine, board: &Board, ray, id, expected_sweeps| {
        engine.search(
            board,
            ray,
            Stamp {
                id,
                us: id * 11_000,
                revision: 1,
            },
        );
        assert_eq!(engine.sweeps.searches, expected_sweeps, "frame {id}");
    };
    search(&mut engine, &board, ray, 1, 1);
    ray.direction = V(0., -1.);
    search(&mut engine, &board, ray, 2, 1);
    assert!(engine.advice.as_ref().is_some_and(|a| a.dir.0 > 0.99));
    board.targets[0].center = V(4., 20.);
    search(&mut engine, &board, ray, 3, 2);
    assert!(engine.advice.is_none());
    search(&mut engine, &board, ray, 9, 2);
    assert!(engine.advice.as_ref().is_some_and(|a| a.dir.0 < -0.99));
    ray.origin.1 += 0.01;
    search(&mut engine, &board, ray, 10, 3);
    engine.other = Some(Body {
        center: V(6., 20.),
        size: V(1., 3.),
        velocity: V::default(),
        low: f64::NAN,
        high: f64::NAN,
    });
    search(&mut engine, &board, ray, 11, 4);
    search(&mut engine, &board, ray, 12, 4);
    engine.other.as_mut().unwrap().velocity = V(4., 0.);
    search(&mut engine, &board, ray, 13, 5);
    engine.policy.limit += 1;
    search(&mut engine, &board, ray, 14, 6);
    board.scene = Arc::new((*board.scene).clone());
    search(&mut engine, &board, ray, 15, 7);
}
#[test]
fn motion_in_board_units() {
    let mut tracker = Tracker::default();
    let mut p = Body {
        center: V(3., 20.),
        size: V(4., 1.),
        velocity: V::default(),
        low: f64::NAN,
        high: f64::NAN,
    };
    for i in 0..100 {
        let t = Transform {
            left: 20. + i as f64,
            floor: 900.,
            pitch: 17. + i as f64 * 0.02,
        };
        let pos = V(3. + ((i % 40) as f64 - 20.).abs() / 2., 20.);
        p.center = t.logical(t.screen(pos));
        tracker.update(&mut p, i * 50000);
    }
    assert!((p.velocity.0.abs() - 10.).abs() < 0.01);
    assert!((p.low - 3.).abs() < 0.01 && (p.high - 13.).abs() < 0.01);
}
