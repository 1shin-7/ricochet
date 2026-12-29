//! Offline client crop. The clip also contains a burned-in overlay which
//! obscures part of the native dashed line outside the marked frames.
use lastwar::session::Engine;
use runtime::{Format, Frame, Session, Stamp};
use std::{
    io::Read,
    process::{Command, Stdio},
    time::Instant,
};

#[test]
#[ignore = "requires ffmpeg and RICOCHET_NARROW_CLIP"]
fn crossing_the_ammo_tray_preserves_the_guide_and_freezes_one_shot() {
    // Zero-based frames with visible native dashes and no overlaid prediction.
    let visible = [
        58, 59, 60, 62, 63, 64, 65, 68, 69, 71, 72, 73, 74, 77, 78, 88, 89, 92, 93, 95, 96, 97, 98,
        99, 101, 102, 105, 106, 107, 108, 165, 166, 167, 168, 169, 170, 172, 173, 177, 178, 179,
        180, 181, 182, 183, 185, 186, 195, 196, 197, 198, 200, 201, 202, 203, 205, 206, 207, 208,
        209, 210, 211, 213, 214, 215, 216,
    ];
    let (w, h) = (622, 1198);
    let mut data = vec![0; w * h * 4];
    let mut reader = Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(std::env::var_os("RICOCHET_NARROW_CLIP").unwrap())
        .args([
            "-vf",
            "crop=622:1198:10:50",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgba",
            "pipe:1",
        ])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut engine = Engine::default();
    engine.set_advice(false);
    let mut guided = Engine::default();
    guided.positions = true;
    let mut crossing = Vec::new();
    let mut timing = Vec::new();
    let mut misses = Vec::new();
    let mut bad_ammo = 0;
    let mut fired = Vec::new();
    let mut frozen = Vec::new();
    let mut measured = 0;
    let mut last = None;
    for i in 0..850u64 {
        reader
            .stdout
            .as_mut()
            .unwrap()
            .read_exact(&mut data)
            .unwrap();
        let frame = Frame::new(&data, w, h, w * 4, 4, Format::Rgba).unwrap();
        let stamp = Stamp {
            id: i + 1,
            us: i * 1_000_000 / 30,
            revision: 1,
        };
        let start = Instant::now();
        let path = engine.process(frame, stamp, frame.rect());
        timing.push(start.elapsed().as_micros());
        // Keep recommendation search independent of the timed detector.
        if i <= 216 {
            let measured_path = guided.process(frame, stamp, frame.rect());
            if i >= 195 {
                let anchor = guided
                    .window
                    .as_ref()
                    .map(|w| (guided.plan_id(), w.center(), w.ray.origin, w.ray.direction));
                if let Some(w) = &guided.window {
                    assert!(!w.ready || measured_path.is_some());
                }
                let carrier = guided
                    .last
                    .as_ref()
                    .and_then(|b| b.body)
                    .map(|b| b.center.0);
                crossing.push((anchor, carrier));
            }
        }
        if i == 0 {
            bad_ammo += usize::from(lastwar::detect(frame).board.unwrap().ammo != Some(5));
            continue;
        }
        let board = engine.last.as_ref().unwrap();
        if board.ammo != Some(if i < 665 { 5 } else { 4 }) {
            bad_ammo += 1;
        }
        if visible.contains(&i) {
            let valid = board.aim.zip(board.body).is_some_and(|(ray, body)| {
                let a = ray.direction;
                let origin = board.transform.screen(ray.origin);
                let x = board.transform.screen(body.center).0;
                (a.1.atan2(a.0).to_degrees() + 115.35).abs() < 1.
                    && (x - origin.0 - 45.).abs() < 12.
                    && (origin.1 - 815.).abs() < 22.
            });
            measured += usize::from(board.aim.is_some());
            if !valid || path.is_none() {
                misses.push(i)
            }
        }
        if engine.fired_this_frame() {
            fired.push(i);
        }
        if let Some(shot) = engine.shot_snapshot() {
            let (source, points) = last.as_ref().unwrap();
            assert_eq!(shot.source, *source);
            assert_eq!(&shot.trace.points, points);
            frozen.push(i);
        } else if let Some(trace) = path {
            last = Some((stamp, trace.points));
        }
    }
    assert!(reader.wait().unwrap().success());
    let fixed = crossing[0].0.expect("lock before the second leftward pass");
    assert!(fixed.0.is_some());
    assert!(crossing.iter().all(|(anchor, _)| *anchor == Some(fixed)));
    assert!(
        crossing.first().unwrap().1.unwrap() > fixed.1.0
            && crossing.last().unwrap().1.unwrap() < fixed.1.0
    );
    timing.sort_unstable();
    eprintln!(
        "engine us p50={} p95={} measured={measured}/{} missed={misses:?} ammo errors={bad_ammo} fired={fired:?} snapshot frames={}",
        timing[425],
        timing[807],
        visible.len(),
        frozen.len()
    );
    assert!(misses.is_empty());
    assert_eq!(bad_ammo, 0);
    assert_eq!(fired, [665]);
    assert_eq!(frozen.first(), Some(&665));
    assert!(frozen.len() > 1 && frozen.last().unwrap() < &849);
    assert!(frozen.windows(2).all(|pair| pair[0] + 1 == pair[1]));
}
