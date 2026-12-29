//! Offline checks used by the release builds.
mod boundaries;
mod samples;
use std::{env, error::Error, path::Path};

fn main() -> Result<(), Box<dyn Error>> {
    env::set_current_dir(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap(),
    )?;
    match env::args().nth(1).as_deref() {
        Some("check") => {
            boundaries::check()?;
            samples::verify(false)?;
        }
        Some("external") => samples::verify(true)?,
        _ => return Err("expected check or external".into()),
    }
    Ok(())
}
