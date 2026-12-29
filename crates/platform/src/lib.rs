//! OS implementations are selected for the compilation target. Offline JVM
//! checks can exercise the Android pixel contract on a development machine.
#[cfg(all(feature = "window", any(windows, target_os = "macos")))]
mod window;
#[cfg(all(feature = "window", any(windows, target_os = "macos")))]
pub use window::*;

macro_rules! backend {
    ($os:meta, $module:ident, $implementation:ident) => {
        #[cfg(all(feature = "window", $os))]
        mod $module;
        #[cfg(all(feature = "window", $os))]
        pub use $module::$implementation as NativeWindowBackend;
    };
}
backend!(windows, windows, Windows);
backend!(target_os = "macos", macos, MacOs);

// Check the pure pixel and timestamp conversions without linking the Apple SDK.
#[cfg(all(test, windows, feature = "window"))]
#[path = "macos/frames.rs"]
mod apple_frame_contracts;

#[cfg(any(target_os = "android", feature = "jvm-test"))]
pub mod android;
