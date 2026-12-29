//! Seasonal Ricochet module. Physics, targeting and lab models use board units.
use crate::{Kind, asset, recognition};
use geometry::*;
use layout::Rect;
use vision::Frame;
mod background;
mod board;
pub(crate) mod detection;
pub mod export;
pub mod journal;
pub mod kernel;
pub mod laboratory;
mod motion;
pub mod physics;
mod planner;
pub mod session;
pub mod targeting;
pub use board::geometry as build_scene;

const RECORDING: diagnostics::BlockFormat = diagnostics::BlockFormat {
    magic: *b"RIC",
    versions: 1..=4,
};

#[derive(Clone, Copy, Debug)]
pub struct Transform {
    pub left: f64,
    pub floor: f64,
    pub pitch: f64,
}
impl Transform {
    pub fn screen(self, p: V) -> V {
        V(
            self.left + p.0 * self.pitch,
            self.floor + (p.1 - 42.) * self.pitch,
        )
    }
    pub fn logical(self, p: V) -> V {
        V(
            (p.0 - self.left) / self.pitch,
            42. + (p.1 - self.floor) / self.pitch,
        )
    }
}
#[derive(Clone, Debug)]
pub struct Board {
    pub transform: Transform,
    pub cells: Vec<u8>,
    pub scene: std::sync::Arc<Scene>,
    pub body: Option<Body>,
    pub targets: Vec<Target>,
    pub ammo: Option<u8>,
    pub aim: Option<Ray>,
}
