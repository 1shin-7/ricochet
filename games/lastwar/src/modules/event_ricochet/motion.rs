//! Board-space motion evidence. Only measured centres enter the tracking history.
use geometry::{Body, Ray, V};
use std::collections::VecDeque;

#[derive(Default)]
pub struct Tracker {
    last: Option<(V, u64)>,
    slope: Option<(V, u64)>,
    extreme: Option<(f64, u64)>,
    heading: f64,
    velocity: V,
    turns: VecDeque<(f64, u64)>,
    period: Option<(f64, f64, f64)>,
}

impl Tracker {
    /// One crossing between the first two turns is enough to bound a single
    /// display frame. Keep it separate from the measured, confirmed period.
    pub(super) fn display_body(&self, mut b: Body) -> Body {
        if !b.low.is_finite() && self.turns.len() == 2 {
            let a = self.turns[0].0;
            let c = self.turns[1].0;
            if (a - c).abs() > b.size.0 {
                b.low = a.min(c).min(b.center.0);
                b.high = a.max(c).max(b.center.0);
            }
        }
        b
    }

    pub fn update(&mut self, b: &mut Body, now: u64) {
        let c = b.center;
        let Some((last, when)) = self.last else {
            self.last = Some((c, now));
            self.slope = self.last;
            self.extreme = Some((c.0, now));
            return;
        };
        if now <= when || now - when > 250_000 || (last - c).len() > 5. {
            *self = Self::default();
            self.update(b, now);
            return;
        }
        self.last = Some((c, now));
        let (origin, at) = self.slope.unwrap_or((last, when));
        let delta = c - origin;
        let (edge, time) = self.extreme.unwrap_or((last.0, when));
        // Instantaneous velocity can change sign several frames before the
        // excursion has cleared the image noise threshold at high sample rates.
        let turn = (c.0 - edge) * self.heading < -0.18;
        if turn {
            self.heading = -self.heading;
            self.turns.push_back((edge, time));
            if self.turns.len() > 3 {
                self.turns.pop_front();
            }
            if self.turns.len() == 3 {
                let (x1, t1) = self.turns[0];
                let (xm, tm) = self.turns[1];
                let (x2, t2) = self.turns[2];
                let seconds = (t2 - t1) as f64 / 1e6;
                if (x1 - x2).abs() < 0.65
                    && (0.5..=20.).contains(&seconds)
                    && (xm - x2).abs() > b.size.0
                    && ((tm - t1) as f64 / (t2 - t1) as f64 - 0.5).abs() < 0.1
                {
                    let side = (x1 + x2) * 0.5;
                    self.period =
                        Some((side.min(xm), side.max(xm), 2. * (xm - side).abs() / seconds));
                }
            }
            self.velocity = V((c.0 - edge) * 1e6 / (now - time).max(1) as f64, 0.);
            self.extreme = Some((c.0, now));
            self.slope = self.last;
        } else if delta.len() > 0.11 || now - at >= 90_000 {
            let measured = delta * (1e6 / (now - at) as f64);
            let filter = |dv: f64, old: f64| {
                if old.abs() < 0.1 || dv * old < 0. || dv == 0. {
                    dv
                } else {
                    old * 0.6 + dv * 0.4
                }
            };
            self.velocity = V(
                filter(measured.0, self.velocity.0),
                filter(measured.1, self.velocity.1),
            );
            self.slope = self.last;
        }
        if self.heading == 0. && self.velocity.0.abs() > 0.2 {
            self.heading = self.velocity.0.signum();
        }
        if (c.0 - edge) * self.heading > 0. {
            self.extreme = Some((c.0, now));
        }
        if delta.1.abs() < 0.10 {
            self.velocity.1 = 0.;
        }
        if delta.1.abs() > 0.35 {
            self.turns.clear();
            self.period = None;
        }
        b.velocity = self.velocity;
        if let Some((lo, hi, speed)) = self.period {
            b.low = lo;
            b.high = hi;
            if self.velocity.0.abs() > 0.1 {
                let local = self.velocity.0.abs().clamp(speed * 0.6, speed * 1.45);
                b.velocity.0 = self.velocity.0.signum() * (0.8 * local + 0.2 * speed);
            }
        }
    }
}

/// Project a moving observation only over the small, measured capture-to-paint delay.
pub(super) fn advance(mut player: Body, dt: f64) -> Option<Body> {
    let v = player.velocity;
    if !(0.05..=36.).contains(&v.len()) || !dt.is_finite() {
        return None;
    }
    let mut c = player.center + v * dt;
    if player.low.is_finite() && player.high.is_finite() {
        let edge = if v.0 > 0. { player.high } else { player.low };
        if (c.0 - edge) * v.0 > 0. {
            c.0 = 2. * edge - c.0;
            player.velocity.0 = -v.0;
        }
    } else {
        // Before observing both turns, avoid projecting outwards beyond
        // the last half-tile of clearance. Never move a measurement inwards.
        let margin = player.size.0 * 0.5 + 0.6;
        c.0 = c.0.clamp(
            margin.min(player.center.0),
            (20. - margin).max(player.center.0),
        );
    }
    player.center = c;
    Some(player)
}

/// Normal-equation solution for a stationary touch point in front of several
/// measured rays. Nearly parallel lines and an actively dragged finger are ambiguous.
#[derive(Default)]
pub(super) struct TouchFit {
    samples: VecDeque<(u64, Ray)>,
    pub point: Option<V>,
}
impl TouchFit {
    pub fn observe(&mut self, us: u64, ray: Ray) {
        self.point = None;
        if self.samples.back().is_some_and(|(t, r)| {
            *t >= us || us - t > 100_000 || r.direction.dot(ray.direction) < 0.97
        }) {
            self.samples.clear()
        }
        while self.samples.front().is_some_and(|(t, _)| us - t > 300_000)
            || self.samples.len() >= 18
        {
            self.samples.pop_front();
        }
        self.samples.push_back((us, ray));
        if self.samples.len() < 4 {
            return;
        }
        let (mut xx, mut xy, mut yy, mut u, mut v) = (0., 0., 0., 0., 0.);
        for (_, r) in &self.samples {
            let n = V(r.direction.1, -r.direction.0);
            let c = n.dot(r.origin);
            xx += n.0 * n.0;
            xy += n.0 * n.1;
            yy += n.1 * n.1;
            u += n.0 * c;
            v += n.1 * c;
        }
        let det = xx * yy - xy * xy;
        if det < (self.samples.len() as f64 * 0.006).powi(2) {
            return;
        }
        let point = V((u * yy - v * xy) / det, (v * xx - u * xy) / det);
        if self.samples.iter().all(|(_, r)| {
            let d = point - r.origin;
            (0.9..90.).contains(&d.dot(r.direction)) && d.cross(r.direction).abs() < 0.06
        }) {
            self.point = Some(point)
        }
    }
}

pub(super) fn projected(ray: Ray, pivot: V, delta: V, touch: Option<V>) -> Ray {
    let next = pivot + delta;
    let direction = touch.map_or(ray.direction, |p| (p - next).unit());
    let muzzle = (ray.origin - pivot).dot(ray.direction);
    Ray {
        origin: next + direction * muzzle,
        direction,
    }
}

#[test]
fn slow_per_frame_motion_preserves_reversals_at_high_frame_rates() {
    for fps in [60, 90, 120] {
        let mut tracker = Tracker::default();
        let mut p = Body {
            center: V::default(),
            size: V(4., 1.),
            velocity: V::default(),
            low: f64::NAN,
            high: f64::NAN,
        };
        for frame in 0..fps * 9 {
            let x = 16. - (frame as f64 / fps as f64 % 4. - 2.).abs() * 6.;
            p.center = V(x, 34.);
            tracker.update(&mut p, frame * 1_000_000 / fps);
        }
        assert!(
            (p.low - 4.).abs() < 0.1 && (p.high - 16.).abs() < 0.1,
            "{fps} Hz: {p:?}"
        );
    }
}
