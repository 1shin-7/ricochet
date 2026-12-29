//! A projectile evolves in world time. Splitting at every carrier turn keeps each
//! relative collision query linear, even on a rectangular circuit.
use super::*;
const EPS: f64 = 1e-8;

pub struct Shot {
    pub path: Vec<(u64, V)>,
    pub victim: Option<usize>,
    pub prediction: Trace,
}

impl Shot {
    pub fn start(&self) -> u64 {
        self.path[0].0
    }
    pub fn end(&self) -> u64 {
        self.path.last().unwrap().0
    }
    pub fn position(&self, us: u64) -> Option<V> {
        if !(self.start()..self.end()).contains(&us) {
            return None;
        }
        let next = self.path.partition_point(|(at, _)| *at <= us);
        let (a, p) = self.path[next - 1];
        let (b, q) = self.path[next];
        Some(p + (q - p) * ((us - a) as f64 / (b - a) as f64))
    }
}

struct Collision {
    seconds: f64,
    victim: Option<usize>,
    normals: Vec<V>,
}
impl Collision {
    fn edge(&mut self, p: V, v: V, e: Edge) {
        let det = v.cross(e.d);
        if det >= -EPS {
            return;
        }
        let d = e.a - p;
        let time = d.cross(e.d) / det;
        let along = d.cross(v) / det;
        if time <= EPS || time > self.seconds + EPS || !(-EPS..=1. + EPS).contains(&along) {
            return;
        }
        if time < self.seconds - EPS {
            self.normals.clear()
        }
        if !self.normals.iter().any(|n| (*n - e.n).len() < EPS) {
            self.normals.push(e.n)
        }
        self.seconds = time;
        self.victim = None;
    }
    fn actor(&mut self, p: V, v: V, (center, velocity): (V, V), index: usize) {
        let rel = p - center;
        let speed = v - velocity;
        let sq = speed.dot(speed);
        if sq < EPS {
            return;
        }
        let closest = -rel.dot(speed) / sq;
        if closest <= 0. {
            return;
        }
        let nearest = rel + speed * closest;
        let height = RADIUS * RADIUS - nearest.dot(nearest);
        if height < 0. {
            return;
        }
        let hit = closest - (height / sq).sqrt();
        if hit <= EPS
            || hit > self.seconds
            || (!self.normals.is_empty() && hit >= self.seconds - EPS)
        {
            return;
        }
        self.seconds = hit;
        self.victim = Some(index);
        self.normals.clear();
    }
}

pub(super) fn fire(trial: &Trial, ray: Ray, limit: usize) -> (Vec<(u64, V)>, Option<usize>) {
    let course = trial.course;
    let mut p = ray.origin;
    let mut path = vec![(trial.us, p)];
    let speed = super::super::targeting::logical_speed();
    let mut v = ray.direction.unit() * speed;
    let duration = (limit + 1) as f64 * course.scene.size.len() / speed;
    let mut elapsed = 0.;
    let mut bounces = 0;
    while elapsed < duration - EPS {
        let time = trial.us as f64 / 1e6 + elapsed;
        let poses = [course.player.as_ref(), course.other.as_ref()].map(|c| c.map(|c| c.at(time)));
        let interval = poses
            .iter()
            .flatten()
            .map(|(_, dt)| *dt)
            .fold(duration - elapsed, f64::min);
        let mut hit = Collision {
            seconds: interval,
            victim: None,
            normals: Vec::new(),
        };
        for &edge in &course.scene.edges {
            hit.edge(p, v, edge)
        }
        for (body, _) in poses.iter().flatten() {
            for edge in body.edges() {
                hit.edge(p, v - body.velocity, edge)
            }
        }
        for (i, actor) in course.enemies.iter().enumerate() {
            if trial.alive(i) {
                hit.actor(p, v, actor.at(poses[1].map(|x| x.0)), i)
            }
        }
        elapsed += hit.seconds;
        p = p + v * hit.seconds;
        if hit.normals.is_empty() && hit.victim.is_none() && elapsed < duration - EPS {
            continue;
        }
        path.push((trial.us + (elapsed * 1e6).round() as u64, p));
        if hit.normals.is_empty() || bounces >= limit {
            return (path, hit.victim);
        }
        bounces += 1;
        let n = hit
            .normals
            .iter()
            .copied()
            .fold(V::default(), |a, b| a + b)
            .unit();
        if n.len() < 0.5 {
            break;
        }
        v = if hit.normals.len() == 2 && hit.normals[0].dot(hit.normals[1]).abs() < EPS {
            v * (-1.)
        } else {
            v - n * (2. * v.dot(n))
        };
    }
    (path, None)
}
