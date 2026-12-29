#![cfg_attr(windows, windows_subsystem = "windows")]
#[cfg(target_os = "macos")]
use nsh_platform_macos as platform;
#[cfg(windows)]
use nsh_platform_windows as platform;
#[cfg(any(windows, target_os = "macos"))]
use ricochet_platform::NativeWindowBackend as Host;

#[cfg(windows)]
const TARGET_LABEL: &str = lastwar::automation::EXECUTABLE;
#[cfg(target_os = "macos")]
const TARGET_LABEL: &str = "Last War";

#[cfg(windows)]
fn host() -> Host {
    Host::for_executable(lastwar::automation::EXECUTABLE)
}

#[cfg(target_os = "macos")]
fn host() -> Host {
    match std::env::var("RICOCHET_MACOS_TARGET") {
        Ok(name) if !name.trim().is_empty() => Host::for_exact_name_or_bundle(name.trim()),
        _ => Host::for_bundle(lastwar::automation::MACOS_BUNDLE_ID),
    }
}

#[cfg(any(windows, target_os = "macos"))]
mod ui;

#[cfg(any(windows, target_os = "macos"))]
fn main() -> std::process::ExitCode {
    ui::launch()
}

#[cfg(not(any(windows, target_os = "macos")))]
fn main() -> std::process::ExitCode {
    std::process::ExitCode::FAILURE
}
