//! Deterministic screenshot replay with no platform input or background capture.
use lastwar::offline::{Config, Simulation, replay};
use sdk::{prelude::*, vision::Format};
use std::path::Path;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/data/lastwar");
    let settings = Config::default();
    let mut simulation = Simulation::new(
        InstanceId {
            slot: 1,
            generation: 1,
        },
        settings,
    );
    simulation.request(600_000).expect("empty input queue");
    for (index, file) in [
        "events/wide.png",
        "events/wide.png",
        "world/search-wide.png",
        "world/search-wide.png",
    ]
    .into_iter()
    .enumerate()
    {
        let image = image::open(root.join(file))?.into_rgb8();
        let w = image.width() as usize;
        let frame = Frame::new(&image, w, image.height() as usize, w * 3, 3, Format::Rgb).unwrap();
        let id = index as u64 + 1;
        simulation.sample(
            Stamp {
                id,
                us: id * 40_000,
                revision: 1,
            },
            frame,
        )?;
    }
    let run = simulation.finish()?;
    let result = replay(&run.bytes, settings)?;
    assert_eq!(run.outcome, result);
    println!(
        "{} simulated actions, feedback {:?}",
        result.actions.len(),
        result.feedback
    );
    Ok(())
}
