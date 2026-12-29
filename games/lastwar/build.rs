use sha2::{Digest, Sha256};
use std::{env, fs, path::PathBuf};
fn main() {
    let mut code = String::new();
    let mut fingerprint = Sha256::new();
    let mut read = |path: &str| {
        println!("cargo:rerun-if-changed={path}");
        let bytes = fs::read(path).unwrap();
        fingerprint.update(path.as_bytes());
        fingerprint.update((bytes.len() as u64).to_le_bytes());
        fingerprint.update(&bytes);
        bytes
    };
    read("resources/ui/windows.json");
    for (file, fields) in [
        (
            "resources/event_ricochet/calibration",
            vec![
                "width",
                "height",
                "bottom",
                "boardWidth",
                "left",
                "ammoX",
                "ammoY",
                "ammoStep",
                "speed",
                "ratioMin",
                "ratioMax",
            ],
        ),
        (
            "resources/event_ricochet/windows",
            vec!["aspect", "floor", "header", "ammo"],
        ),
    ] {
        let path = format!("{file}.json");
        let values: serde_json::Value = serde_json::from_slice(&read(&path)).unwrap();
        for key in fields {
            let v = values[key].as_f64().unwrap();
            code.push_str(&format!("pub const {}:f64={v:?};\n", key.to_uppercase()));
        }
    }
    // Compile linear RGB ranges to inlined predicates. Each key is a difference
    // of weighted channels, e.g. 2*r-3*b. Values are inclusive bounds.
    for palette in [
        "resources/event_ricochet/palette.json",
        "resources/event_ricochet/windows_palette.json",
        "resources/ui/windows_palette.json",
    ] {
        let rules: std::collections::BTreeMap<
            String,
            std::collections::BTreeMap<String, [i32; 2]>,
        > = serde_json::from_slice(&read(palette)).unwrap();
        for (name, ranges) in rules {
            assert!(name.chars().all(|c| c.is_ascii_lowercase() || c == '_') && !ranges.is_empty());
            let terms = ranges
                .into_iter()
                .map(|(expr, [lo, hi])| {
                    for part in expr.split('-') {
                        let (factor, channel) = part.split_once('*').unwrap_or(("1", part));
                        assert!(factor.parse::<u8>().is_ok() && matches!(channel, "r" | "g" | "b"));
                    }
                    assert!(lo <= hi && expr.matches('-').count() <= 1);
                    format!("({lo}..={hi}).contains(&({expr}))")
                })
                .collect::<Vec<_>>()
                .join(" && ");
            code.push_str(&format!("#[inline] pub fn {name}(pixel:[u8;3])->bool{{let [r,g,b]=pixel.map(i32::from);{terms}}}\n"));
        }
    }
    let digest: [u8; 32] = fingerprint.finalize().into();
    code.push_str(&format!("pub const RESOURCE_DIGEST:[u8;32]={digest:?};\n"));
    fs::write(
        PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("calibration.rs"),
        code,
    )
    .unwrap();
}
