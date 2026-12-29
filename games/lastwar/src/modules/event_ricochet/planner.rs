//! A spatial anchor outlives any one pass of the carrier through its release zone.
use super::{Board, targeting::*};
use geometry::{Body, Ray, Trace, V};

fn reliable(p: Body) -> bool {
    (p.high - p.low) > p.size.0
        && p.high.is_finite()
        && p.low.is_finite()
        && (0.2..36.).contains(&p.velocity.0.abs())
        && p.velocity.1.abs() < 0.05
}

/// Apply the same admission rule before reserving a search slot and
/// before solving. A stationary turn must not consume the next attempt.
pub(super) fn eligible_carrier(board: &Board) -> Option<Body> {
    let player = board.body.filter(|b| reliable(*b))?;
    if board.targets.is_empty() || board.targets.iter().any(|t| t.velocity.len() > 0.05) {
        return None;
    }
    Some(player)
}

impl Window {
    /// Both the source observation and the displayed trajectory must hit
    /// the locked target through the same sequence of surfaces.
    pub fn ready_for(&self, trace: Option<&Trace>) -> bool {
        self.ready && trace.is_some_and(|shown| self.route.matches(shown))
    }

    pub fn center(&self) -> V {
        (self.a + self.b) * 0.5
    }

    pub fn validate(&mut self, board: &Board, ray: Ray, now: u64, limit: usize) -> bool {
        let actual = board_field(board, board.body).solve(ray, limit);
        self.assess(board, Some(&actual), now, limit)
    }

    /// Keep the same coordinates when a pass expires. The live trace, never the
    /// nominal advice alone, is the authority on whether release is safe.
    pub(super) fn assess(
        &mut self,
        board: &Board,
        actual: Option<&Trace>,
        now: u64,
        limit: usize,
    ) -> bool {
        self.ready = false;
        if self.route.target >= board.targets.len() {
            return false;
        }
        let Some(p) = board.body.filter(|b| reliable(*b)) else {
            return true;
        };
        let c = self.center();
        if (c.1 - p.center.1).abs() > 0.35 || c.0 < p.low - 0.25 || c.0 > p.high + 0.25 {
            return false;
        }
        let sign = p.velocity.0.signum();
        let width = (self.b.0 - self.a.0).abs();
        let passed = (p.center.0 - c.0) * sign > width * 0.5;
        let next = if passed { -sign } else { sign };
        if (self.b.0 - self.a.0) * next < 0. {
            // Reuse this same anchor on the return leg only if it works at
            // that velocity. A route reflecting off the carrier can be one-way.
            let future = Body {
                center: c,
                velocity: V(next * p.velocity.0.abs(), p.velocity.1),
                ..p
            };
            let path = board_field(board, Some(future)).solve(self.ray, limit);
            if self.route.matches(&path) {
                std::mem::swap(&mut self.a, &mut self.b);
            }
        }
        let side = (self.b.0 - self.a.0).signum();
        let towards = sign == side;
        let edge = if sign > 0. { p.high } else { p.low };
        let distance = if !towards {
            (edge - p.center.0).abs() + (edge - self.a.0).abs()
        } else {
            let delta = (self.a.0 - p.center.0) * side;
            if delta < -width {
                2. * (p.high - p.low) + delta
            } else {
                delta
            }
        };
        let micros = 1e6 / p.velocity.0.abs();
        self.start = now.saturating_add_signed((distance * micros).round() as i64);
        self.stop = self.start.saturating_add((width * micros).round() as u64);
        self.ready = towards
            && (-width..=0.).contains(&distance)
            && actual.is_some_and(|t| self.route.matches(t));
        true
    }
}

struct Trial<'a> {
    board: &'a Board,
    player: Body,
    ray: Ray,
    choice: Candidate,
    limit: usize,
}

impl Trial<'_> {
    fn half_span(&self) -> f64 {
        let v = self.player.velocity.0.abs();
        let step = (v * 0.010).clamp(0.025, 0.10);
        let mut trace = Trace::default();
        let cursor = self.ray.origin + self.ray.direction * 24.;
        let mut extent = 0.;
        for i in 1..=18 {
            let distance = (i as f64) * step;
            for dx in [-distance, distance] {
                let c = self.player.center + V(dx, 0.);
                if c.0 < self.player.low + 0.02 || c.0 > self.player.high - 0.02 {
                    return extent;
                }
                let field = board_field(
                    self.board,
                    Some(Body {
                        center: c,
                        ..self.player
                    }),
                );
                let origin = self.ray.origin + V(dx, 0.);
                let dir = self.ray.direction;
                let fixed = (cursor - origin).unit();
                for direction in [dir, dir.rotated(0.00175), dir.rotated(-0.00175), fixed] {
                    field.trace(Ray { origin, direction }, self.limit, &mut trace);
                    if !self.choice.matches(&trace) {
                        return extent;
                    }
                }
            }
            extent = distance;
        }
        extent
    }
    fn score(&self, width: f64, policy: Policy) -> f64 {
        let distance = (self.board.targets[self.choice.target].center - self.ray.origin).len();
        let angles = self.choice.span.min(6.);
        let contacts = self.choice.faces.len() as f64;
        let quality = width * angles.sqrt() / if policy.nearest { distance.max(1.) } else { 1. };
        match policy.priority {
            Priority::Fewer => quality / (1. + 0.14 * contacts),
            Priority::More => quality * (1. + 0.14 * contacts),
            Priority::Full => contacts * 10. + quality,
        }
    }
}

/// Sample both directions of a complete cycle in board coordinates. The sweep
/// is independent of frame cadence and of where in the cycle recognition started.
pub fn release(board: &Board, ray: Ray, policy: Policy, now: u64, _probe: u64) -> Option<Window> {
    let player = eligible_carrier(board)?;
    let mut winner = None;
    let mut score = 0.;
    let steps = (((player.high - player.low) * 1.5).ceil() as usize).clamp(12, 30);
    for i in 1..steps {
        let center = V(
            player.low + (player.high - player.low) * i as f64 / steps as f64,
            player.center.1,
        );
        let origin = ray.origin + (center - player.center);
        for sign in [1., -1.] {
            let p = Body {
                center,
                velocity: V(sign * player.velocity.0.abs(), 0.),
                ..player
            };
            let field = board_field(board, Some(p));
            let options = candidates(&field, origin, policy.limit);
            let Some(choice) = prefer(&options, &board.targets, Ray { origin, ..ray }, policy)
            else {
                continue;
            };
            let future = Ray {
                origin,
                direction: choice.dir,
            };
            let trial = Trial {
                board,
                player: p,
                ray: future,
                choice,
                limit: policy.limit,
            };
            let half = trial.half_span();
            if 2. * half < p.velocity.0.abs() * 0.040 {
                continue;
            }
            let quality = trial.score(half * 2., policy);
            if quality <= score {
                continue;
            }
            score = quality;
            winner = Some(Window {
                a: center - V(half * sign, 0.),
                b: center + V(half * sign, 0.),
                ray: future,
                route: trial.choice,
                start: now,
                stop: now,
                ready: false,
            });
        }
    }
    let mut w = winner?;
    w.assess(board, None, now, policy.limit);
    Some(w)
}
