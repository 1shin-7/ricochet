//! Game composition and layout recognition.
use layout::Rect;
use vision::Frame;
pub mod automation;
#[path = "modules/event_ricochet/mod.rs"]
pub mod event_ricochet;
pub mod instance;
pub mod layers;
mod modules;
pub mod offline;
mod resources;
pub use resources::Resources;
mod recognition;
pub use event_ricochet::{Board, Transform, build_scene, export, journal, session, targeting};
pub use recognition::{client_area, detect, observe};
mod asset {
    include!(concat!(env!("OUT_DIR"), "/calibration.rs"));
}

#[derive(Debug, PartialEq, Eq, Clone, Copy, Default)]
pub enum Kind {
    #[default]
    Unknown,
    Ricochet,
    Search,
    Formation,
    Overlay,
}

#[derive(Clone, Debug)]
pub struct Observation {
    pub kind: Kind,
    pub panel: Rect,
    pub board: Option<Board>,
    pub layers: layers::LayerObservation,
}
