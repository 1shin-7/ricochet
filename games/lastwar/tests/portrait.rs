//! Opt-in raw video check: feed actual compressed frames through detection.
//! No images, windows or capture resources are created by the test.
use lastwar::session::Engine;
use runtime::{Format, Frame, Session, Stamp};
use std::{
    collections::BTreeSet,
    io::Read,
    process::{Command, Stdio},
};

#[derive(Default, Debug)]
struct Observations {
    frames: u64,
    boards: u64,
    rays: u64,
    platforms: u64,
    other: u64,
    enemies: u64,
    shots: u64,
    fired: u64,
    period: u64,
    anchor: u64,
    plans: BTreeSet<u64>,
    touches: u64,
    ready: u64,
    models: usize,
}

fn observe(
    file: &std::path::Path,
    segments: std::ops::Range<usize>,
    fps: u64,
    format: Format,
) -> Observations {
    let mut engine = Engine::default();
    engine.positions = true;
    engine.set_policy(lastwar::targeting::Policy {
        limit: 5,
        ..Default::default()
    });
    let (w, h) = (706, 1537);
    let (step, pixels) = match format {
        Format::Rgb => (3, "rgb24"),
        Format::Rgba => (4, "rgba"),
        _ => unreachable!(),
    };
    let mut data = vec![0; w * h * step];
    let mut stats = Observations::default();
    let mut last_path = None;
    for index in segments {
        let mut archive = Command::new("tar")
            .arg("-xOf")
            .arg(file)
            .arg(format!("video/{index:04}.mp4"))
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut reader = Command::new("ffmpeg")
            .args([
                "-v",
                "fatal",
                "-read_ahead_limit",
                "-1",
                "-i",
                "cache:pipe:0",
                "-vf",
                &format!("fps={fps},scale=706:1537"),
                "-f",
                "rawvideo",
                "-pix_fmt",
                pixels,
                "pipe:1",
            ])
            .stdin(archive.stdout.take().unwrap())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        while reader
            .stdout
            .as_mut()
            .unwrap()
            .read_exact(&mut data)
            .is_ok()
        {
            let frame = Frame::new(&data, w, h, w * step, step, format).unwrap();

            let stamp = Stamp {
                id: stats.frames + 1,
                us: stats.frames * 1_000_000 / fps,
                revision: 1,
            };
            let path = engine.process(frame, stamp, frame.rect());
            stats.frames += 1;
            let Some(b) = engine.last.as_ref() else {
                continue;
            };
            stats.boards += 1;
            stats.rays += u64::from(path.is_some());
            stats.platforms += u64::from(b.body.is_some());
            stats.other += u64::from(engine.other().is_some());
            stats.enemies += u64::from(!b.targets.is_empty());
            stats.period += u64::from(b.body.is_some_and(|p| p.low.is_finite()));
            stats.touches += u64::from(engine.touch_point().is_some());
            if let Some(id) = engine.plan_id() {
                stats.plans.insert(id);
                stats.anchor += 1;
            }
            stats.fired += u64::from(engine.fired_this_frame());
            let frozen = engine.shot_snapshot().filter(|s| s.stamp == stamp);
            stats.shots += u64::from(frozen.is_some());
            if let Some(shot) = frozen {
                assert_eq!(Some(shot.source), last_path);
                assert!(stamp.us - shot.source.us <= 100_000);
            } else if engine.fired_this_frame() {
                let age = last_path.map(|previous: Stamp| stamp.us - previous.us);
                eprintln!(
                    "{file:?} segment={index} frame={} no snapshot, last measured path age (us)={age:?}",
                    stamp.id
                );
            }
            if path.is_some() {
                last_path = Some(stamp);
            }
            if let Some(window) = engine.window.as_ref().filter(|w| w.ready) {
                assert!(window.ready_for(path.as_ref()));
                assert_eq!(path.unwrap().target, Some(window.route.target));
                stats.ready += 1;
            }
        }
        assert!(reader.wait().unwrap().success());
        assert!(archive.wait().unwrap().success());
        stats.models = engine.models;
    }
    println!("{file:?} {pixels} @ {fps}Hz {stats:?}");
    stats
}

#[test]
#[ignore = "requires a local X-board recording and ffmpeg"]
fn portrait_x_board_keeps_motion_and_detects_shots() {
    let file = std::env::var_os("RICOCHET_X_DUMP")
        .expect("set RICOCHET_X_DUMP to Ricochet-1798500684255.zip");
    let fps = std::env::var("RICOCHET_SAMPLE_HZ").map_or(20, |v| v.parse().unwrap());
    assert!(fps > 0, "RICOCHET_SAMPLE_HZ must be positive");
    // ffmpeg rounds a few palette boundary colours differently in RGBA.
    for format in [Format::Rgb, Format::Rgba] {
        let s = observe(file.as_ref(), 0..4, fps, format);
        assert_eq!(s.models, 1);
        assert!(s.rays >= 9 * fps && s.platforms >= 10 * fps && s.enemies >= 9 * fps);
        assert!(s.period * 2 >= 9 * fps && s.anchor >= 3 * fps);
        assert_eq!(s.shots, 2);
        assert_eq!(s.fired, 2);
        assert_eq!(s.plans.len(), 2);
    }
}

#[test]
#[ignore = "requires three long recordings, tar and ffmpeg"]
fn portrait_archive_regression() {
    let root = std::path::PathBuf::from(
        std::env::var_os("RICOCHET_DUMPS")
            .expect("set RICOCHET_DUMPS to the directory containing the archives"),
    );
    for (id, count, fired, minimum) in [
        (1798102756076u64, 6, 9, 9),
        (1798213912466, 13, 20, 19),
        (1798466005955, 25, 61, 61),
    ] {
        let file = root.join(format!("Ricochet-{id}.zip"));
        let s = observe(&file, 0..count, 20, Format::Rgb);
        assert!(s.rays * 2 > s.boards && s.enemies * 2 > s.boards);
        assert!(s.models as u64 * 25 < s.boards);
        assert!(s.anchor * 6 > s.frames && s.period * 6 > s.frames);
        assert_eq!(s.fired, fired);
        assert!((minimum..=fired).contains(&s.shots));
        if id == 1798213912466 {
            // At 20 Hz the last ray before frame 601 can already be 150 ms
            // old. Replay the same prefix at high cadence without widening
            // the 100 ms freshness limit or carrying evidence across seeks.
            let prefix = observe(&file, 0..3, 90, Format::Rgb);
            assert!(prefix.fired > 0);
            assert_eq!(prefix.shots, prefix.fired);
        }
    }
}
