use std::{collections::BTreeSet, env, error::Error, process::Command};

const WIN: &str = "x86_64-pc-windows-msvc";
const MAC: &str = "aarch64-apple-darwin";
const ANDROID: &str = "aarch64-linux-android";

fn inspect(
    package: &str,
    target: &str,
    required: &[&str],
    forbidden: &[&str],
) -> Result<(), Box<dyn Error>> {
    let output = Command::new(env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
        .args([
            "tree",
            "--locked",
            "--offline",
            "--prefix",
            "none",
            "--edges",
            "normal,build",
            "--target",
            target,
            "-p",
            package,
        ])
        .output()?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).to_string().into());
    }
    let tree = String::from_utf8(output.stdout)?;
    let names: BTreeSet<_> = tree
        .lines()
        .filter_map(|s| s.split_whitespace().next())
        .collect();
    for name in required {
        if !names.contains(name) {
            return Err(format!("{package} {target} missing {name}").into());
        }
    }
    for name in forbidden.iter().chain(["test-data", "xtask"].iter()) {
        if names.contains(name) {
            return Err(format!("{package} {target} depends on {name}").into());
        }
    }
    println!("{package} {target} verified {} dependencies", names.len());
    Ok(())
}

pub fn check() -> Result<(), Box<dyn Error>> {
    for os in [WIN, MAC] {
        inspect(
            "ricochet_jni",
            os,
            &[],
            &[
                "lastwar",
                "ricochet-platform",
                "vision",
                "runtime",
                "nsh-core",
            ],
        )?;
    }
    inspect(
        "ricochet",
        WIN,
        &[
            "ricochet-platform",
            "windows-capture",
            "nsh-platform-windows",
        ],
        &["ricochet_jni", "nsh-platform-macos", "nsh-platform-apple"],
    )?;
    inspect(
        "ricochet",
        MAC,
        &["ricochet-platform", "nsh-platform-macos"],
        &["windows-capture", "nsh-platform-windows", "ricochet_jni"],
    )?;
    inspect(
        "ricochet_jni",
        ANDROID,
        &["lastwar", "ricochet-platform"],
        &[
            "nsh-core",
            "offline-media",
            "windows-capture",
            "nsh-platform-apple",
            "image",
        ],
    )?;
    for os in [WIN, MAC, ANDROID] {
        inspect(
            "sdk",
            os,
            &["runtime", "vision"],
            &[
                "lastwar",
                "ricochet-platform",
                "offline-media",
                "nsh-core",
                "ricochet_jni",
            ],
        )?;
        inspect(
            "ricochet-platform",
            os,
            &[],
            &["lastwar", "nsh-core", "ricochet_jni", "offline-media"],
        )?;
        inspect(
            "lastwar",
            os,
            &["sdk"],
            &[
                "ricochet-platform",
                "offline-media",
                "ricochet_jni",
                "nsh-core",
            ],
        )?;
    }
    Ok(())
}
