//! Reproducible courses on a logical 20 by 42 board. Observation, release,
//! playback and native hosts all use the same microsecond clock.
mod courses;
mod projectile;
#[cfg(test)]
mod tests;
use super::{
    Board, Transform, journal::Snapshot, physics::Field, session::Engine, targeting::logical_speed,
};
pub use courses::COURSES;
use geometry::*;
pub use projectile::Shot;
use runtime::Stamp;
use std::sync::Arc;

pub const PITCH: f64 = 27.9;
pub const SIZE: (u32, u32) = (606, 1108);
pub const TRANSFORM: Transform = Transform {
    left: 24.,
    floor: 1084.,
    pitch: PITCH,
};
const RADIUS: f64 = 0.88;
fn logical(point: V) -> V {
    (point - V(74., 70.2)) * (1. / PITCH)
}

struct Circuit {
    points: Vec<V>,
    length: f64,
    period_us: u64,
    offset: f64,
}
impl Circuit {
    fn new(points: &[V], period_us: u64, offset: f64) -> Self {
        let points: Vec<_> = points.iter().copied().map(logical).collect();
        let length = points
            .iter()
            .zip(points.iter().cycle().skip(1))
            .map(|(&a, &b)| (b - a).len())
            .sum();
        Self {
            points,
            length,
            period_us,
            offset: offset / PITCH,
        }
    }
    fn at(&self, seconds: f64) -> (Body, f64) {
        let speed = self.length * 1e6 / self.period_us as f64;
        let mut distance = (seconds * speed + self.offset).rem_euclid(self.length);
        let (low, high) = if self.points.len() == 2 {
            (self.points[0].0, self.points[1].0)
        } else {
            (f64::NAN, f64::NAN)
        };
        for (&a, &b) in self
            .points
            .iter()
            .zip(self.points.iter().cycle().skip(1))
            .cycle()
        {
            let leg = b - a;
            let size = leg.len();
            if distance < size - 1e-9 {
                return (
                    Body {
                        center: a + leg.unit() * distance,
                        size: V(4., 1.),
                        velocity: leg.unit() * speed,
                        low,
                        high,
                    },
                    (size - distance) / speed,
                );
            }
            distance = (distance - size).max(0.);
        }
        unreachable!()
    }
}

enum Actor {
    Fixed(V),
    Rider(V),
}
impl Actor {
    fn at(&self, carrier: Option<Body>) -> (V, V) {
        match self {
            Self::Fixed(p) => (*p, V::default()),
            Self::Rider(offset) => {
                let b = carrier.expect("rider requires a platform");
                (b.center + *offset, b.velocity)
            }
        }
    }
}
struct Course {
    cells: Vec<u8>,
    scene: Arc<Scene>,
    shooter: Actor,
    enemies: Vec<Actor>,
    initial: f64,
    player: Option<Circuit>,
    other: Option<Circuit>,
}

pub struct Trial {
    pub us: u64,
    index: usize,
    course: &'static Course,
    direction: V,
    touch: Option<V>,
    shots: Vec<Shot>,
    recorded_until: u64,
}
impl Trial {
    pub fn new(index: usize) -> Option<Self> {
        let course = courses::get(index)?;
        Some(Self {
            us: 0,
            index,
            course,
            direction: V(1., 0.).rotated(course.initial.to_radians()),
            touch: None,
            shots: vec![],
            recorded_until: 0,
        })
    }
    pub fn index(&self) -> usize {
        self.index
    }
    pub fn reset(&mut self) {
        *self = Self::new(self.index).unwrap()
    }
    pub fn cells(&self) -> &[u8] {
        &self.course.cells
    }
    pub fn scene(&self) -> &Scene {
        &self.course.scene
    }
    pub fn period_us(&self) -> u64 {
        [&self.course.player, &self.course.other]
            .into_iter()
            .flatten()
            .map(|c| c.period_us)
            .max()
            .unwrap_or(0)
    }
    pub fn duration_us(&self) -> u64 {
        let period = self.period_us();
        let end = if period > 0 { period } else { 5_000_000 };
        self.shots.last().map_or(end, |s| {
            end.max(s.end() + 1_000_000).max(self.recorded_until)
        })
    }
    pub fn seek(&mut self, us: u64) {
        self.us = us.min(self.duration_us())
    }
    pub fn advance(&mut self, delta_us: u64) {
        if self.complete() {
            return;
        }
        let next = self.us.saturating_add(delta_us);
        let period = self.period_us();
        if period != 0 && self.shots.is_empty() {
            self.us = next % period;
            return;
        }
        // Once a shot is recorded, wrapping the clock would revive its target.
        // Extend playback by whole cycles and retain the range through seeks.
        if let Some(last) = self.shots.last()
            && self.shots.iter().filter(|s| s.victim.is_some()).count() == self.course.enemies.len()
        {
            self.us = next.min(last.end());
        } else {
            if period != 0 && next >= self.duration_us() {
                self.recorded_until = next.saturating_add(period - next % period);
            }
            self.seek(next);
        }
    }
    fn carrier(&self, c: &Option<Circuit>) -> Option<Body> {
        c.as_ref().map(|c| c.at(self.us as f64 / 1e6).0)
    }
    pub fn other(&self) -> Option<Body> {
        self.carrier(&self.course.other)
    }
    pub fn player(&self) -> Option<Body> {
        self.carrier(&self.course.player)
    }
    pub fn origin(&self) -> V {
        self.course.shooter.at(self.player()).0
    }
    pub fn set_degrees(&mut self, degrees: f64) {
        if degrees.is_finite() {
            self.direction = V(1., 0.).rotated(degrees.rem_euclid(360.).to_radians());
            self.touch = None
        }
    }
    pub fn aim_at(&mut self, point: V) {
        let delta = point - self.origin();
        if delta.len() > 0.04 && delta.len().is_finite() {
            self.touch = Some(point);
            self.direction = delta.unit();
        }
    }
    pub fn contact(&self) -> Option<V> {
        self.touch
    }
    /// A fixed contact stays put while the shooter moves, so that the
    /// selected direction is reached at the planned pose.
    pub fn adopt(&mut self, engine: &Engine) -> bool {
        if self.complete() || self.flying() {
            return false;
        }
        if let Some(w) = &engine.window {
            let ray = w.ray;
            let V(x, y) = TRANSFORM.screen(ray.origin);
            let V(dx, dy) = ray.direction;
            let edge = |p: f64, v: f64, limit: f64| {
                if v.abs() < 1e-9 {
                    f64::INFINITY
                } else if v < 0. {
                    -p / v
                } else {
                    (limit - p) / v
                }
            };
            let len = edge(x, dx, SIZE.0 as f64).min(edge(y, dy, SIZE.1 as f64));
            self.aim_at(ray.origin + ray.direction * (len * 0.91 / PITCH));
            true
        } else if let Some(a) = &engine.advice {
            self.set_degrees(a.dir.1.atan2(a.dir.0).to_degrees());
            true
        } else {
            false
        }
    }
    pub fn ray(&self) -> Ray {
        let origin = self.origin();
        let direction = self
            .touch
            .map(|p| p - origin)
            .filter(|d| d.len() > 1e-9)
            .map_or(self.direction, V::unit);
        Ray { origin, direction }
    }
    fn alive(&self, i: usize) -> bool {
        !self
            .shots
            .iter()
            .any(|s| s.victim == Some(i) && s.end() <= self.us)
    }
    pub fn living(&self) -> impl Iterator<Item = usize> + '_ {
        (0..self.course.enemies.len()).filter(|&i| self.alive(i))
    }
    pub fn targets(&self) -> Vec<Target> {
        let other = self.other();
        self.living()
            .map(|i| {
                let (center, velocity) = self.course.enemies[i].at(other);
                Target {
                    center,
                    velocity,
                    radius: RADIUS,
                }
            })
            .collect()
    }
    pub fn complete(&self) -> bool {
        self.living().next().is_none()
    }
    pub fn shot(&self) -> Option<&Shot> {
        self.shots.iter().rev().find(|s| s.start() <= self.us)
    }
    pub fn flying(&self) -> bool {
        self.shot().is_some_and(|s| self.us < s.end())
    }
    pub fn projectile(&self) -> Option<V> {
        self.shot()?.position(self.us)
    }
    pub fn error(&self) -> Option<f64> {
        let s = self.shot()?;
        if self.us < s.end() {
            return None;
        }
        Some((s.path.last()?.1 - *s.prediction.points.last()?).len())
    }
    pub fn release(&mut self, limit: usize) -> bool {
        if self.flying() || self.complete() || limit > 24 {
            return false;
        }
        self.shots.retain(|s| s.end() <= self.us);
        self.recorded_until = self.us;
        let ray = self.ray();
        self.touch = None;
        self.direction = ray.direction;
        let prediction = Field::new(
            &self.course.scene,
            self.player(),
            self.other(),
            &self.targets(),
            logical_speed(),
        )
        .pixel_size(1. / PITCH)
        .solve(ray, limit);
        let (path, victim) = projectile::fire(self, ray, limit);
        self.shots.push(Shot {
            path,
            victim,
            prediction,
        });
        true
    }
    pub fn observe(&self, engine: &mut Engine) -> Snapshot {
        self.observe_in(
            engine,
            Transform {
                left: 0.,
                floor: 42.,
                pitch: 1.,
            },
        )
    }
    pub fn observe_in(&self, engine: &mut Engine, transform: Transform) -> Snapshot {
        let ray = self.ray();
        let stamp = Stamp {
            id: (self.us * 60 + 500_000) / 1_000_000 + 1,
            us: self.us,
            revision: self.index as u64 + 1,
        };
        let board = Board {
            transform,
            cells: self.course.cells.clone(),
            scene: self.course.scene.clone(),
            body: self.player(),
            targets: self.targets(),
            ammo: None,
            aim: Some(ray),
        };
        let trace = engine
            .update_with_other(board, self.other(), stamp)
            .expect("course has a valid aiming ray");
        let b = engine.last.as_ref().unwrap();
        let advice = engine
            .advice
            .as_ref()
            .zip(engine.pivot)
            .map(|(a, origin)| Ray {
                origin,
                direction: a.dir,
            });
        let release = engine.window.as_ref().map(|w| (w.a, w.b, w.ray, w.ready));
        Snapshot {
            layers: Default::default(),
            id: stamp.id as i64,
            us: self.us as i64,
            scene: b.scene.clone(),
            player: b.body,
            other: self.other(),
            targets: b.targets.clone(),
            ray,
            trace,
            limit: engine.policy.limit,
            advice,
            release,
        }
    }
}

/// A single sampled shuttle pose for snapshot tools.
pub fn synthetic(i: usize, engine: &mut Engine) -> Snapshot {
    let mut trial = Trial::new(4).unwrap();
    trial.seek((i as u64).saturating_mul(1_000_000) / 60 % trial.period_us());
    trial.observe(engine)
}
