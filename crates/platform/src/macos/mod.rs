//! macOS process discovery and single-window frame acquisition.
#[cfg(any(target_os = "macos", test))]
mod frames;
#[cfg(target_os = "macos")]
mod native;

#[cfg(target_os = "macos")]
pub use native::MacOs;
