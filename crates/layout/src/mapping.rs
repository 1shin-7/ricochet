//! Pixel centers, logical coordinates and input coordinates are not interchangeable.
use super::Rect;
use std::marker::PhantomData;
macro_rules! spaces{($($t:ident),*)=>{$(#[derive(Clone,Copy,Debug,PartialEq)] pub enum $t{})*}}
spaces!(
    CaptureSpace,
    ClientSpace,
    LayoutSpace,
    BoardSpace,
    SurfaceSpace,
    InputSpace
);
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(bound = "")]
pub struct Point<S> {
    pub x: f64,
    pub y: f64,
    space: PhantomData<S>,
}
impl<S> Point<S> {
    pub fn new(x: f64, y: f64) -> Self {
        Self {
            x,
            y,
            space: PhantomData,
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Rotation {
    None,
    Clockwise,
    Half,
    CounterClockwise,
}
#[derive(Clone, Copy, Debug)]
pub struct Transform<A, B> {
    coeff: [f64; 6],
    space: PhantomData<(A, B)>,
}
impl<A, B> Transform<A, B> {
    pub fn between(source: Rect, target: Rect, rotation: Rotation) -> Option<Self> {
        for r in [source, target] {
            if !(r.w > 0.
                && r.h > 0.
                && r.x.is_finite()
                && r.y.is_finite()
                && r.w.is_finite()
                && r.h.is_finite())
            {
                return None;
            }
        }
        let project = |x, y| {
            let (u, v) = source.local(x, y);
            let (u, v) = match rotation {
                Rotation::None => (u, v),
                Rotation::Clockwise => (1. - v, u),
                Rotation::Half => (1. - u, 1. - v),
                Rotation::CounterClockwise => (v, 1. - u),
            };
            target.uv(u, v)
        };
        let (x, y) = project(0., 0.);
        let (a, c) = project(1., 0.);
        let (b, d) = project(0., 1.);
        let transform = Self {
            coeff: [a - x, b - x, c - y, d - y, x, y],
            space: PhantomData,
        };
        transform.inverse()?;
        Some(transform)
    }
    pub fn map(&self, p: Point<A>) -> Point<B> {
        let [a, b, c, d, x, y] = self.coeff;
        Point::new(a * p.x + b * p.y + x, c * p.x + d * p.y + y)
    }
    pub fn then<C>(&self, next: Transform<B, C>) -> Transform<A, C> {
        let [a, b, c, d, x, y] = self.coeff;
        let [e, f, g, h, u, v] = next.coeff;
        Transform {
            coeff: [
                e * a + f * c,
                e * b + f * d,
                g * a + h * c,
                g * b + h * d,
                e * x + f * y + u,
                g * x + h * y + v,
            ],
            space: PhantomData,
        }
    }
    pub fn inverse(&self) -> Option<Transform<B, A>> {
        let [a, b, c, d, x, y] = self.coeff;
        let det = a * d - b * c;
        if det == 0. || !det.is_finite() {
            return None;
        }
        Some(Transform {
            coeff: [
                d / det,
                -b / det,
                -c / det,
                a / det,
                (b * y - d * x) / det,
                (c * x - a * y) / det,
            ],
            space: PhantomData,
        })
    }
}
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Viewport {
    pub capture: Rect,
    pub client: Rect,
    pub surface: Rect,
    pub input: Rect,
    pub rotation: Rotation,
    pub dpi: u32,
}
#[derive(Default)]
pub struct Mapping {
    viewport: Option<Viewport>,
    revision: u64,
}
impl Mapping {
    pub fn client(&self, revision: u64, p: Point<CaptureSpace>) -> Option<Point<ClientSpace>> {
        let v = self.viewport?;
        if revision != self.revision || !v.capture.contains(p.x, p.y) {
            return None;
        }
        let point = Transform::between(v.capture, v.client, v.rotation)?.map(p);
        v.client.contains(point.x, point.y).then_some(point)
    }
    pub fn bind(&mut self, v: Viewport) -> Option<u64> {
        if self.viewport == Some(v) {
            return Some(self.revision);
        }
        self.viewport = None;
        if v.dpi == 0 {
            return None;
        }
        Transform::<CaptureSpace, ClientSpace>::between(v.capture, v.client, v.rotation)?;
        Transform::<ClientSpace, SurfaceSpace>::between(v.client, v.surface, Rotation::None)?;
        Transform::<ClientSpace, InputSpace>::between(v.client, v.input, Rotation::None)?;
        self.revision = self.revision.checked_add(1)?;
        self.viewport = Some(v);
        Some(self.revision)
    }
    pub fn input(&self, revision: u64, p: Point<ClientSpace>) -> Option<Point<InputSpace>> {
        let v = self.viewport?;
        if revision != self.revision || !v.client.contains(p.x, p.y) {
            return None;
        }
        let point = Transform::between(v.client, v.input, Rotation::None)?.map(p);
        v.input.contains(point.x, point.y).then_some(point)
    }
}
