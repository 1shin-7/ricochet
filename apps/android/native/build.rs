use std::{env, path::PathBuf};
fn main() {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("android")
        && env::var_os("CARGO_FEATURE_JVM_TEST").is_none()
    {
        return;
    }
    let mut build = cc::Build::new();
    if env::var("CARGO_CFG_TARGET_OS").unwrap() != "android" {
        let root = PathBuf::from(env::var_os("JAVA_HOME").expect("JAVA_HOME")).join("include");
        let os = match env::consts::OS {
            "windows" => "win32",
            "macos" => "darwin",
            s => s,
        };
        build.include(root.join(os)).include(root);
    }
    println!("cargo:rerun-if-env-changed=JAVA_HOME");
    println!("cargo:rerun-if-changed=src/buffer.c");
    build.file("src/buffer.c").compile("direct_buffer");
}
