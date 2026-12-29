//! Geometry in caller-supplied units. No knowledge of screen, launch, or game rules.
use std::ops::{Add, Mul, Sub};
#[derive(Default, Clone, Copy, Debug, PartialEq)]
pub struct V(pub f64, pub f64);
impl Add for V {
    type Output = Self;
    #[inline]
    fn add(self, b: Self) -> Self {
        V(self.0 + b.0, self.1 + b.1)
    }
}
impl Sub for V {
    type Output = Self;
    #[inline]
    fn sub(self, b: Self) -> Self {
        V(self.0 - b.0, self.1 - b.1)
    }
}
impl Mul<f64> for V {
    type Output = Self;
    #[inline]
    fn mul(self, b: f64) -> Self {
        V(self.0 * b, self.1 * b)
    }
}
impl V {
    #[inline]
    pub fn dot(self, b: Self) -> f64 {
        self.0 * b.0 + self.1 * b.1
    }
    #[inline]
    pub fn cross(self, b: Self) -> f64 {
        self.0 * b.1 - self.1 * b.0
    }
    #[inline]
    pub fn len(self) -> f64 {
        self.0.hypot(self.1)
    }
    #[inline]
    pub fn unit(self) -> Self {
        let l = self.len();
        if l > 1e-10 {
            self * (1. / l)
        } else {
            V::default()
        }
    }
    #[inline]
    pub fn rotated(self, r: f64) -> Self {
        let (s, c) = r.sin_cos();
        V(self.0 * c - self.1 * s, self.0 * s + self.1 * c)
    }
    #[inline]
    pub fn reflect(self, n: V) -> Self {
        if n.0.abs() < 1e-12 {
            V(self.0, -self.1)
        } else if n.1.abs() < 1e-12 {
            V(-self.0, self.1)
        } else if (n.0.abs() - n.1.abs()).abs() < 1e-12 {
            V(self.1, self.0) * if n.0 * n.1 > 0. { -1. } else { 1. }
        } else {
            (self - n * (2. * self.dot(n))).unit()
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Edge {
    pub a: V,
    pub d: V,
    pub n: V,
}
impl Edge {
    pub fn new(a: V, b: V) -> Self {
        let d = b - a;
        Self {
            a,
            d,
            n: V(d.1, -d.0).unit(),
        }
    }
}
#[derive(Clone, Debug, Default)]
pub struct Scene {
    pub size: V,
    pub edges: Vec<Edge>,
}
#[derive(Clone, Copy, Debug)]
pub struct Ray {
    pub origin: V,
    pub direction: V,
}
#[derive(Clone, Copy, Debug)]
pub struct Body {
    pub center: V,
    pub size: V,
    pub velocity: V,
    pub low: f64,
    pub high: f64,
}
impl Body {
    pub fn edges(&self) -> [Edge; 4] {
        let a = self.center - self.size * 0.5;
        let b = self.center + self.size * 0.5;
        let p = [a, V(b.0, a.1), b, V(a.0, b.1)];
        std::array::from_fn(|i| Edge::new(p[i], p[(i + 1) % 4]))
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Target {
    pub center: V,
    pub radius: f64,
    pub velocity: V,
}
#[derive(Clone, Debug, Default)]
pub struct Trace {
    pub points: Vec<V>,
    pub normals: Vec<V>,
    pub faces: Vec<usize>,
    pub target: Option<usize>,
    pub end: &'static str,
}

impl Edge {
    /// Parameter at the ray/segment intersection, before face, direction and origin filtering.
    #[inline]
    pub fn intersection(self, r: Ray) -> Option<f64> {
        let det = r.direction.cross(self.d);
        if det.abs() < 1e-10 {
            return None;
        }
        let q = self.a - r.origin;
        let along = q.cross(r.direction) / det;
        if !(-1e-7..=1.0000001).contains(&along) {
            return None;
        }
        Some(q.cross(self.d) / det)
    }
}

impl Target {
    /// Signed distance to first contact with a translating circle, for a unit ray.
    #[inline]
    pub fn intercept(self, r: Ray, time: f64, speed: f64) -> Option<f64> {
        if speed <= 0. || !speed.is_finite() {
            return None;
        }
        let off = r.origin - self.center - self.velocity * time;
        let rel = r.direction - self.velocity * (1. / speed);
        let a = rel.dot(rel);
        let b = off.dot(rel);
        let c = off.dot(off) - self.radius * self.radius;
        let disc = b * b - a * c;
        if disc < 0. || a < 1e-9 {
            return None;
        }
        Some((-b - disc.sqrt()) / a)
    }
}

#[test]
fn intersection_and_motion_have_no_viewport_cutoff() {
    let r = Ray {
        origin: V(0., 8.),
        direction: V(1., 0.),
    };
    let e = Edge::new(V(10., 0.), V(10., 10.));
    assert_eq!(e.intersection(r), Some(10.));
    assert!(
        e.intersection(Ray {
            origin: V(0., 13.),
            ..r
        })
        .is_none()
    );
    assert_eq!(r.direction.reflect(e.n), V(-1., 0.));
    let target = Target {
        center: V(100., 8.),
        radius: 1.,
        velocity: V(-2., 0.),
    };
    assert!((target.intercept(r, 0., 10.).unwrap() - 99. / 1.2).abs() < 1e-8);
}
