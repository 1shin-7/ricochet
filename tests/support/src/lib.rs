//! Shared local test inputs. This crate is never a client dependency.
use std::path::{Path, PathBuf};

pub fn data() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../data"))
}

pub fn game() -> PathBuf {
    data().join("lastwar")
}
pub fn level(name: &str) -> PathBuf {
    data().join("levels").join(name)
}
pub const ANNOTATIONS: &str = include_str!("../../data/lastwar/annotations.csv");
