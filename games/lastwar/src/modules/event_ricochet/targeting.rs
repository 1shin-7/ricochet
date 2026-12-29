use super::physics::Field;
use super::{Board, asset};
use geometry::*;
use std::sync::Arc;

// Unknown platform endpoints are encoded as NaNs. Their bit patterns are
// stable, unlike floating-point equality. Include every moving face input.
#[derive(PartialEq)]
struct SurfaceKey(V, V, V, u64, u64);
impl From<Body> for SurfaceKey {
    fn from(body: Body) -> Self {
        Self(
            body.center,
            body.size,
            body.velocity,
            body.low.to_bits(),
            body.high.to_bits(),
        )
    }
}

struct Sweep {
    scene: Arc<Scene>,
    bodies: [Option<SurfaceKey>; 2],
    targets: Vec<Target>,
    origin: V,
    limit: usize,
    routes: Vec<Candidate>,
}

/// A single immutable search result per synchronous solver. The measured
/// ray, selection policy and release window are still evaluated every frame.
#[derive(Default)]
pub(super) struct SweepCache {
    last: Option<Sweep>,
    #[cfg(test)]
    pub(super) searches: usize,
}
impl SweepCache {
    pub fn routes(
        &mut self,
        board: &Board,
        other: Option<Body>,
        origin: V,
        limit: usize,
    ) -> &[Candidate] {
        let bodies = [board.body, other].map(|b| b.map(SurfaceKey::from));
        if !self.last.as_ref().is_some_and(|s| {
            s.origin == origin
                && s.limit == limit
                && s.bodies == bodies
                && Arc::ptr_eq(&s.scene, &board.scene)
                && s.targets == board.targets
        }) {
            let field = moving_field(board, board.body, other);
            #[cfg(test)]
            {
                self.searches += 1;
            }
            self.last = Some(Sweep {
                scene: board.scene.clone(),
                bodies,
                targets: board.targets.clone(),
                origin,
                limit,
                routes: candidates(&field, origin, limit),
            });
        }
        &self.last.as_ref().unwrap().routes
    }
}
#[derive(Debug, Clone)]
pub struct Candidate {
    pub dir: V,
    pub span: f64,
    pub target: usize,
    pub faces: Vec<usize>,
    pub normals: Vec<V>,
}
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub enum Priority {
    #[default]
    Fewer,
    More,
    Full,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Policy {
    pub nearest: bool,
    pub priority: Priority,
    pub limit: usize,
}
impl Default for Policy {
    fn default() -> Self {
        Self {
            nearest: false,
            priority: Priority::Fewer,
            limit: 6,
        }
    }
}
pub fn board_field(b: &Board, player: Option<Body>) -> Field<'_> {
    moving_field(b, player, None)
}
pub(super) fn moving_field(b: &Board, player: Option<Body>, other: Option<Body>) -> Field<'_> {
    scene_field(&b.scene, player, other, &b.targets)
}
pub(super) fn scene_field<'a>(
    scene: &'a Scene,
    player: Option<Body>,
    other: Option<Body>,
    targets: &'a [Target],
) -> Field<'a> {
    Field::new(scene, player, other, targets, logical_speed()).pixel_size(20. / asset::BOARDWIDTH)
}
pub fn speed(width: f64) -> f64 {
    width * asset::SPEED / asset::WIDTH
}
pub fn logical_speed() -> f64 {
    asset::SPEED * 20. / asset::BOARDWIDTH
}

impl Candidate {
    pub(super) fn matches(&self, tr: &Trace) -> bool {
        tr.target == Some(self.target) && self.faces == tr.faces && self.normals == tr.normals
    }
}

struct Span {
    first: u16,
    end: u16,
    route: Candidate,
}
/// Sweep on a circle. Store only distinct successful spans, and borrow the
/// reusable trace for edge refinement instead of copying every hit list.
pub fn candidates(field: &Field, origin: V, limit: usize) -> Vec<Candidate> {
    static DIRECTIONS: std::sync::LazyLock<[V; 360]> = std::sync::LazyLock::new(|| {
        std::array::from_fn(|i| V(1., 0.).rotated((i as f64).to_radians()))
    });
    let mut tr = Trace::default();
    let mut spans: Vec<Span> = Vec::new();
    for (i, &direction) in DIRECTIONS.iter().enumerate() {
        let i = i as u16;
        field.trace(Ray { origin, direction }, limit, &mut tr);
        let Some(target) = tr.target else { continue };
        if let Some(prev) = spans.last_mut()
            && prev.end == i
            && prev.route.matches(&tr)
        {
            prev.end += 1;
            continue;
        }
        spans.push(Span {
            first: i,
            end: i + 1,
            route: Candidate {
                dir: direction,
                span: 0.,
                target,
                faces: tr.faces.clone(),
                normals: tr.normals.clone(),
            },
        });
    }
    if let [first, .., last] = spans.as_mut_slice()
        && first.first == 0
        && last.end == 360
        && first.route.target == last.route.target
        && first.route.faces == last.route.faces
        && first.route.normals == last.route.normals
    {
        last.end += first.end;
        spans.remove(0);
    }
    spans
        .into_iter()
        .filter_map(|Span { first, end, route }| {
            let mut check = |a: f64| {
                field.trace(
                    Ray {
                        origin,
                        direction: V(1., 0.).rotated(a.to_radians()),
                    },
                    limit,
                    &mut tr,
                );
                route.matches(&tr)
            };
            let mut refine = |mut a: f64, mut b: f64| {
                for _ in 0..5 {
                    let mid = (a + b) / 2.;
                    if check(mid) { a = mid } else { b = mid }
                }
                a
            };
            let lo = refine(first as f64, first as f64 - 1.);
            let hi = refine(end as f64 - 1., end as f64);
            let mid = (hi + lo) / 2.;
            if hi - lo < 0.35 || ![mid, mid - 0.15, mid + 0.15].into_iter().all(check) {
                return None;
            }
            Some(Candidate {
                dir: V(1., 0.).rotated(mid.to_radians()),
                span: hi - lo,
                ..route
            })
        })
        .collect()
}
pub fn prefer(
    routes: &[Candidate],
    targets: &[Target],
    ray: Ray,
    policy: Policy,
) -> Option<Candidate> {
    let chosen = routes
        .iter()
        .max_by(|a, b| {
            let score = |r: &Candidate| {
                if policy.nearest {
                    -(targets[r.target].center - ray.origin).len()
                } else {
                    r.span
                }
            };
            score(a).total_cmp(&score(b))
        })?
        .target;
    let bound = routes
        .iter()
        .filter(|r| r.target == chosen)
        .map(|r| r.span)
        .fold(0., f64::max)
        * if policy.priority == Priority::Full {
            0.
        } else {
            0.8
        };
    let eligible = || {
        routes
            .iter()
            .filter(|r| r.target == chosen && r.span >= bound)
    };
    let best = eligible().max_by(|a, b| {
        let bounce = a.faces.len().cmp(&b.faces.len());
        (if policy.priority == Priority::Fewer {
            bounce.reverse()
        } else {
            bounce
        })
        .then(a.span.total_cmp(&b.span))
    })?;
    eligible()
        .filter(|r| r.faces.len() == best.faces.len() && r.span >= best.span * 0.9)
        .max_by(|a, b| {
            a.dir
                .dot(ray.direction)
                .total_cmp(&b.dir.dot(ray.direction))
        })
        .cloned()
}
#[derive(Default)]
pub struct Keeper {
    last: Option<Candidate>,
    last_seen: u64,
    pending: Option<(Candidate, u64)>,
}
impl Keeper {
    pub fn select(
        &mut self,
        options: &[Candidate],
        best: Option<Candidate>,
        us: u64,
    ) -> Option<Candidate> {
        let Some(best) = best else {
            self.pending = None;
            return None;
        };
        let same = |a: &Candidate, b: &Candidate| {
            a.target == b.target && a.faces == b.faces && a.dir.dot(b.dir) > 0.85
        };
        let prior = self.last.as_ref().and_then(|p| {
            options
                .iter()
                .filter(|q| same(p, q))
                .max_by(|a, b| a.dir.dot(p.dir).total_cmp(&b.dir.dot(p.dir)))
        });
        // A single missing route is not evidence for the mirrored route.
        // Do not display stale geometry while waiting for a fresh match.
        if prior.is_none() && self.last.is_some() && us.saturating_sub(self.last_seen) < 75_000 {
            self.pending = None;
            return None;
        }
        self.last_seen = us;
        if let Some(prior) = prior
            && !same(prior, &best)
        {
            if best.span <= prior.span * 1.25 {
                self.pending = None;
                self.last = Some(prior.clone());
                return self.last.clone();
            }
            if !self.pending.as_ref().is_some_and(|(p, _)| same(p, &best)) {
                self.pending = Some((best.clone(), us))
            }
            if self
                .pending
                .as_ref()
                .is_some_and(|(_, at)| us.saturating_sub(*at) < 50000)
            {
                self.last = Some(prior.clone());
                return self.last.clone();
            }
        }
        self.pending = None;
        self.last = Some(best.clone());
        Some(best)
    }
}
#[derive(Debug, Clone)]
pub struct Window {
    pub a: V,
    pub b: V,
    pub ray: Ray,
    pub route: Candidate,
    pub start: u64,
    pub stop: u64,
    pub ready: bool,
}
pub use super::planner::release;
#[test]
fn symmetry() {
    let mut keeper = Keeper::default();
    for i in 0..20 {
        let mk = |side| Candidate {
            span: if i % 2 == side { 1.08 } else { 0.9 },
            dir: V(if side == 0 { 1. } else { -1. }, 0.),
            faces: vec![side],
            target: 0,
            normals: vec![],
        };
        let choices = [mk(0), mk(1)];
        let r = keeper
            .select(&choices, Some(mk(i % 2)), i as u64 * 190000)
            .unwrap();
        assert!(r.dir.0 > 0.)
    }
}

#[test]
fn transient_route_loss_does_not_flip_direction() {
    let mut keeper = Keeper::default();
    let left = Candidate {
        target: 0,
        faces: vec![0],
        normals: vec![],
        dir: V(-1., 0.),
        span: 1.,
    };
    let right = Candidate {
        dir: V(1., 0.),
        faces: vec![1],
        ..left.clone()
    };
    let mut select =
        |c: &Candidate, ms| keeper.select(std::slice::from_ref(c), Some(c.clone()), ms * 1000);
    assert!(select(&left, 0u64).unwrap().dir.0 < 0.);
    assert!(select(&right, 20).is_none());
    assert!(select(&left, 40).unwrap().dir.0 < 0.);
    assert!(select(&right, 60).is_none());
    assert!(select(&right, 130).unwrap().dir.0 > 0.);
}
