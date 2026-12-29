//! First contact, platform clearance and movement rules for the seasonal board.
use geometry::*;

/// Free-space contours include both the outer boundary and interior islands.
fn free(scene: &Scene, p: V) -> bool {
    let mut inside = false;
    for e in &scene.edges {
        let a = e.a;
        if (a.1 > p.1) != ((a.1 + e.d.1) > p.1) && p.0 < a.0 + (p.1 - a.1) * e.d.0 / e.d.1 {
            inside = !inside;
        }
    }
    inside
}

/// A first visible dash can be in or beyond a wall. Preserve its measured
/// line, moving the origin backwards only across an actual entering face.
pub(super) fn visible_launch(scene: &Scene, guide: Ray, anchor: Option<V>) -> Option<Ray> {
    if let Some(actor) = anchor {
        let delta = guide.origin - actor;
        let distance = delta.dot(guide.direction);
        // Three obscured dashes can hide the segment from muzzle to wall.
        if (0.0..=7.5).contains(&distance) && delta.cross(guide.direction).abs() < 3.4 {
            let origin = guide.origin - guide.direction * distance;
            let ray = Ray { origin, ..guide };
            if free(scene, origin)
                && scene.edges.iter().any(|e| {
                    guide.direction.dot(e.n) < -1e-10
                        && e.intersection(ray)
                            .is_some_and(|t| t > EPS && t <= distance + EPS)
                })
            {
                return Some(ray);
            }
        }
    }
    free(scene, guide.origin).then_some(guide)
}

pub fn launch(body: Body, r: Ray, unit: f64) -> Ray {
    let y = r.origin.1 - body.center.1 + body.size.1 / 2.;
    if r.direction.1 <= 0.05 || y < 0. || y > body.size.1 * 1.4 {
        return r;
    }
    let dist = (y + unit) / r.direction.1;
    let p = r.origin - r.direction * dist;
    if dist < body.size.0 * 0.75 && (p.0 - body.center.0).abs() < body.size.0 * 0.5 {
        Ray { origin: p, ..r }
    } else {
        r
    }
}

pub(super) fn termination(trace: &Trace) -> String {
    trace
        .target
        .map_or_else(|| trace.end.to_owned(), |i| format!("target {i}"))
}

const EPS: f64 = 1e-5;
struct Surface {
    edges: [Edge; 4],
    velocity: V,
    turn: f64,
}
pub struct Field<'a> {
    scene: &'a Scene,
    speed: f64,
    pixel: f64,
    range: f64,
    targets: &'a [Target],
    surfaces: [Option<Surface>; 2],
    player: Option<Body>,
}
impl<'a> Field<'a> {
    pub fn new(
        scene: &'a Scene,
        player: Option<Body>,
        other: Option<Body>,
        targets: &'a [Target],
        speed: f64,
    ) -> Self {
        let surfaces = [player, other].map(|body| {
            body.map(|b| {
                let dx = b.velocity.0;
                let turn = if dx.abs() > 1. && b.low.is_finite() && b.high.is_finite() {
                    (((if dx > 0. { b.high } else { b.low }) - b.center.0) / dx).max(0.)
                } else {
                    f64::INFINITY
                };
                Surface {
                    edges: b.edges(),
                    velocity: b.velocity,
                    turn,
                }
            })
        });
        Self {
            scene,
            player,
            surfaces,
            targets,
            speed,
            pixel: 1.,
            range: scene.size.len() * 20.,
        }
    }
    pub fn pixel_size(mut self, unit: f64) -> Self {
        self.pixel = unit;
        self
    }
    fn nearest(&self, o: V, d: V, travel: f64, mut best: f64) -> Option<(f64, Option<V>, usize)> {
        let t = travel / self.speed;
        let mut found = None;
        for (j, s) in self.surfaces.iter().flatten().enumerate() {
            for back in [false, true] {
                if (back && t + best / self.speed <= s.turn) || (!back && t >= s.turn) {
                    continue;
                }
                let v = if back {
                    V(-s.velocity.0, s.velocity.1)
                } else {
                    s.velocity
                };
                let disp = if back {
                    s.velocity * s.turn + v * (t - s.turn)
                } else {
                    v * t
                };
                let rel = d - v * (1. / self.speed);
                for (i, e) in s.edges.iter().enumerate() {
                    let det = rel.cross(e.d);
                    if det >= -1e-10 {
                        continue;
                    }
                    let q = e.a + disp - o;
                    let dist = q.cross(e.d) / det;
                    if dist <= EPS || dist >= best || (t + dist / self.speed > s.turn) != back {
                        continue;
                    }
                    if !(-1e-7..=1.0000001).contains(&(q.cross(rel) / det)) {
                        continue;
                    }
                    best = dist;
                    found = Some((best, Some(e.n), self.scene.edges.len() + 4 * j + i));
                }
            }
        }
        for (i, target) in self.targets.iter().enumerate() {
            let Some(dist) = target.intercept(
                Ray {
                    origin: o,
                    direction: d,
                },
                t,
                self.speed,
            ) else {
                continue;
            };
            if dist <= EPS || dist >= best {
                continue;
            }
            if target.velocity != V::default() && target.velocity.len() > 1. {
                let arrival = t + dist / self.speed;
                let p = target.center + target.velocity * arrival;
                let V(w, h) = self.scene.size;
                if arrival > 0.65
                    || !(w * 0.12..=w * 0.88).contains(&p.0)
                    || !(h * 0.12..=h * 0.81).contains(&p.1)
                {
                    continue;
                }
            }
            best = dist;
            found = Some((best, None, i))
        }
        found
    }
    pub fn solve(&self, ray: Ray, limit: usize) -> Trace {
        let mut out = Trace::default();
        self.trace(ray, limit, &mut out);
        out
    }
    pub fn trace(&self, r: Ray, limit: usize, out: &mut Trace) {
        let ray = self.player.map_or(r, |p| launch(p, r, self.pixel));
        let mut o = ray.origin;
        let mut d = ray.direction.unit();
        out.points.clear();
        out.faces.clear();
        out.normals.clear();
        out.target = None;
        out.points.push(o);
        if d.len() < 0.5 {
            out.end = "invalid direction";
            return;
        }
        let range = self.range;
        let mut left = range;
        let limit = limit.min(64);
        for i in 0..=limit {
            let mut best = f64::INFINITY;
            let mut ns = [V(0., 0.); 8];
            let mut count = 0;
            let mut face = 0;
            for (index, e) in self.scene.edges.iter().enumerate() {
                if d.dot(e.n) >= -1e-9 {
                    continue;
                }
                let Some(t) = e.intersection(Ray {
                    origin: o,
                    direction: d,
                }) else {
                    continue;
                };
                if t <= EPS {
                    continue;
                }
                if t < best - 1e-4 {
                    count = 0;
                    best = t;
                    face = index
                }
                if (t - best).abs() <= 1e-4
                    && count < 8
                    && !ns[..count].iter().any(|n| {
                        (n.0 * 1000.).round() == (e.n.0 * 1000.).round()
                            && (n.1 * 1000.).round() == (e.n.1 * 1000.).round()
                    })
                {
                    ns[count] = e.n;
                    count += 1
                }
            }
            if let Some((distance, normal, index)) =
                self.nearest(o, d, range - left, best.min(left))
                && distance < best - EPS
                && distance <= left
            {
                if let Some(n) = normal {
                    ns[0] = n;
                    count = 1;
                    best = distance;
                    face = index
                } else {
                    out.points.push(o + d * distance);
                    out.target = Some(index);
                    out.end = "target";
                    return;
                }
            }
            if !best.is_finite() || best > left {
                let exit = |p: f64, v: f64, m: f64| {
                    if v > 0. {
                        (m - p) / v
                    } else if v < 0. {
                        -p / v
                    } else {
                        f64::INFINITY
                    }
                };
                let dist = [
                    exit(o.0, d.0, self.scene.size.0),
                    exit(o.1, d.1, self.scene.size.1),
                ]
                .into_iter()
                .filter(|t| *t >= 0.)
                .reduce(f64::min)
                .unwrap_or(left);
                out.points.push(o + d * left.min(dist));
                out.end = if left <= dist { "range" } else { "escaped" };
                return;
            }
            o = o + d * best;
            out.points.push(o);
            left -= best;
            if i == limit {
                out.end = "reflection limit";
                return;
            }
            let n = ns[..count]
                .iter()
                .copied()
                .fold(V::default(), |a, b| a + b)
                .unit();
            if n.len() < 0.5 {
                out.end = "ambiguous corner";
                return;
            }
            out.normals.push(n);
            out.faces.push(face);
            d = if count == 2 && ns[0].dot(ns[1]).abs() < 1e-6 {
                d * (-1.)
            } else {
                d.reflect(n)
            };
            if left <= 0. {
                out.end = "range";
                return;
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn first_hit_and_corner() {
        let sc = Scene {
            size: V(100., 100.),
            edges: vec![
                Edge::new(V(90., 90.), V(90., 0.)),
                Edge::new(V(0., 90.), V(90., 90.)),
            ],
        };
        let r = Ray {
            origin: V(10., 10.),
            direction: V(1., 1.),
        };
        let tr = Field::new(&sc, None, None, &[], 100.).solve(r, 5);
        assert_eq!(tr.normals.len(), 1);
        assert!(tr.points[2].len() < 1e-7);
        let t = |v| Target {
            center: V(v, v),
            radius: 3.,
            velocity: V::default(),
        };
        let hit = Field::new(&sc, None, None, &[t(80.), t(40.)], 100.).solve(r, 5);
        assert_eq!(hit.target, Some(1));
        assert_eq!(hit.points.len(), 2);
    }
}
