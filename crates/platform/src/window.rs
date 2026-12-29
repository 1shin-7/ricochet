//! Shared desktop capture contracts. Each frame carries the geometry observed
//! at capture time, so a presenter can compare it with the current window.
use image::RgbaImage;
use runtime::Stamp;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

pub const MAX_AGE: Duration = Duration::from_millis(130);

/// Per-user location supplied to the desktop runtime at launch.
pub fn app_data_dir(name: &str) -> Option<std::path::PathBuf> {
    #[cfg(windows)]
    let base = std::env::var_os("LOCALAPPDATA").map(std::path::PathBuf::from);
    #[cfg(target_os = "macos")]
    let base = std::env::var_os("HOME")
        .map(|dir| std::path::PathBuf::from(dir).join("Library/Application Support"));
    base.map(|dir| dir.join(name))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mark {
    Line(geometry::V, geometry::V, u32, f32),
    Dot(geometry::V, f32, u32),
}

/// The identifier is opaque to clients and only meaningful within its backend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub id: u64,
    pub title: String,
    pub pid: u32,
    pub width: u32,
    pub height: u32,
    pub minimized: bool,
}

/// Physical client pixels in desktop coordinates. The scale is 96 at 1×.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placement {
    pub left: i32,
    pub top: i32,
    pub width: u32,
    pub height: u32,
    pub dpi: u32,
}

/// Physical origin and stable name of the display containing a window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Monitor {
    pub name: String,
    pub left: i32,
    pub top: i32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReadbackStats {
    /// Time between composition and the frame callback, if calibrated.
    pub arrival_us: u64,
    /// Time between the frame callback and successful GPU mapping.
    pub queued_us: u64,
    /// Time spent copying the mapped rows into the CPU allocation.
    pub copy_us: u64,
    /// Cumulative discarded frame count at the readback stage for this session.
    pub skipped: u64,
    /// Newer GPU copies still outstanding when this frame was delivered.
    pub pending: u64,
}

/// Borrow pixels for recognition. Transfer their allocation only if a preview
/// needs to outlive the frame. Otherwise the producer may recycle it on drop.
pub trait CapturedFrame {
    fn stamp(&self) -> Stamp;
    fn captured(&self) -> Instant;
    fn readback(&self) -> Option<ReadbackStats> {
        None
    }
    fn placement(&self) -> Placement;
    fn pic(&self) -> &RgbaImage;
    fn take_pixels(&mut self) -> RgbaImage;
}

/// A source belongs to one session. Reading after a pause resumes acquisition.
pub trait FrameSource {
    /// A supporting source wakes the session when a frame or termination is
    /// available. The callback must only signal work and return promptly.
    fn set_waker(&mut self, _waker: Arc<dyn Fn() + Send + Sync>) -> bool {
        false
    }
    fn latest(&self) -> Option<Box<dyn CapturedFrame>>;
    fn pause(&self);
    fn closed(&self) -> bool;
    fn failure(&self) -> Option<String> {
        None
    }
}

pub trait WindowBackend: Send + Sync + 'static {
    /// Process metadata only, suitable for polling before any capture.
    fn processes(&self) -> Result<Vec<u32>, String>;
    /// Enumerate windows for the exact process snapshot of an explicit request.
    fn scan(&self, pids: &[u32]) -> Result<Vec<Target>, String>;
    fn open_target(&self, target: &Target) -> Result<Box<dyn FrameSource>, String>;
    /// Query just this attached target. An error means its marks must be hidden.
    fn placement(&self, id: u64) -> Result<Placement, &'static str>;
    /// Resolve the display when the physical placement changes.
    fn monitor(&self, _id: u64) -> Option<Monitor> {
        None
    }
}
