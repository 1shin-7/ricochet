use std::{env, path::PathBuf, process::Command};

fn main() {
    if env::var_os("CARGO_FEATURE_WINDOW").is_none()
        || env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos")
    {
        return;
    }
    println!("cargo:rerun-if-changed=src/macos/capture.m");
    if !cfg!(target_os = "macos") {
        println!(
            "cargo:warning=Rust metadata check only. The macOS capture bridge requires Xcode on macOS. Linking is unavailable."
        );
        // Keep the native dependency mandatory for linking. Only check builds
        // can proceed when the host has no Apple SDK.
        println!("cargo:rustc-link-lib=static:-bundle=ricochet_capture");
        return;
    }
    let arch = match env::var("CARGO_CFG_TARGET_ARCH").unwrap().as_str() {
        "aarch64" => "arm64",
        "x86_64" => "x86_64",
        other => panic!("Unsupported Mac architecture {other}"),
    };
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let object = out.join("capture.o");
    let library = out.join("libricochet_capture.a");
    let status = Command::new("xcrun")
        .args([
            "--sdk",
            "macosx",
            "clang",
            "-arch",
            arch,
            "-mmacosx-version-min=14.0",
            "-fobjc-arc",
            "-fblocks",
            "-O2",
            "-Wall",
            "-Werror=implicit-function-declaration",
            "-Werror=objc-method-access",
            "-c",
            "src/macos/capture.m",
            "-o",
        ])
        .arg(&object)
        .status()
        .expect("macOS capture requires the Xcode command line tools");
    assert!(status.success(), "macOS capture compilation failed");
    let status = Command::new("xcrun")
        .args(["--sdk", "macosx", "libtool", "-static", "-o"])
        .arg(library)
        .arg(object)
        .status()
        .expect("xcrun libtool");
    assert!(status.success(), "macOS capture archive failed");
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static=ricochet_capture");
    println!("cargo:rustc-link-lib=objc");
    for name in [
        "Foundation",
        "AppKit",
        "CoreGraphics",
        "CoreFoundation",
        "CoreMedia",
        "CoreVideo",
        "ScreenCaptureKit",
    ] {
        println!("cargo:rustc-link-lib=framework={name}");
    }
}
