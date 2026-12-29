//! Offline, one-frame-ahead comparison against the game's own aiming marks.
use super::*;
use image::RgbaImage;
use offline_media::Video;
use runtime::{Format, Frame, Rect, Session};
use std::{path::Path, time::Duration};

const Y: f64 = 835.;

// The previous overlay has a darker outline and less green than the
// game's yellow dashes. Fit the native row centers, including gaps at Y.
fn native(pic: &RgbaImage) -> Option<f64> {
    let mut rows = Vec::new();
    for row in 786..862 {
        let mut xs = vec![];
        for x in 80..638 {
            let [r, g, b, _] = pic.get_pixel(x, row).0;
            if r >= 230 && g >= 238 && b < 141 {
                xs.push(x)
            }
        }
        let Some(&x) = xs.get(xs.len() / 2) else {
            continue;
        };
        let y = f64::from(row) - Y;
        let center = f64::from(x + xs[(xs.len() - 1) / 2]) * 0.5;
        rows.push((y, center));
    }
    if rows.len() < 18 {
        return None;
    }
    // A few compressed highlights on old reflected segments can move
    // least squares by many pixels. Use a Theil–Sen slope instead.
    let mut slopes = Vec::new();
    for (i, &(y, x)) in rows.iter().enumerate() {
        for &(y1, x1) in &rows[..i] {
            if y - y1 >= 16. {
                slopes.push((x - x1) / (y - y1));
            }
        }
    }
    if slopes.is_empty() {
        return None;
    }
    let mid = slopes.len() / 2;
    let slope = *slopes.select_nth_unstable_by(mid, f64::total_cmp).1;
    let mut intercepts = rows
        .into_iter()
        .map(|(y, x)| x - y * slope)
        .collect::<Vec<_>>();
    let mid = intercepts.len() / 2;
    (-1.5..-0.4)
        .contains(&slope)
        .then(|| *intercepts.select_nth_unstable_by(mid, f64::total_cmp).1)
}

#[test]
fn native_reference_survives_compressed_highlights_on_crossing_overlay_lines() {
    let mut pic = RgbaImage::new(652, 1260);
    for y in 786..862 {
        if y % 16 < 5 {
            continue;
        }
        let center = 1160 - y;
        for x in center - 2..=center + 2 {
            pic.put_pixel(x, y, image::Rgba([252, 252, 75, 255]));
        }
        if y % 17 == 0 || y % 19 == 0 {
            for x in 489..495 {
                pic.put_pixel(x, y, image::Rgba([233, 239, 121, 255]));
            }
        }
    }
    let x = native(&pic).unwrap();
    assert!((x - 325.).abs() < 1., "intersection {x}");
}

fn crossing(marks: &[Mark]) -> Option<f64> {
    let Mark::Line(a, b, ..) = marks.first()? else {
        return None;
    };
    let t = (Y - a.1) / (b.1 - a.1);
    // Native dashes continue past a wall. Extrapolate the first
    // direction even if the first impact lies below the reference row.
    t.is_finite().then_some(a.0 + (b.0 - a.0) * t)
}

struct Prediction {
    source: u64,
    original: f64,
    projected: f64,
    adjusted: bool,
}

#[test]
#[ignore = "requires RICOCHET_WINDOWS_CLIP and ffmpeg"]
fn next_native_dash_on_recorded_shuttle() {
    let file = std::env::var_os("RICOCHET_WINDOWS_CLIP")
        .expect("set RICOCHET_WINDOWS_CLIP to the 652x1260 X-board recording");
    let verbose = std::env::var_os("RICOCHET_DASH_TRACE").is_some();
    let mut video = Video::open(Path::new(&file)).unwrap();
    video.seek_us(5_500_000).unwrap();
    let mut engine = Engine::default();
    engine.set_advice(false);
    let opts = Options {
        preview: true,
        advice: false,
        shots: false,
        targets: false,
        ..Default::default()
    };
    let mut timing = Timing::default();
    let mut pending: Option<Prediction> = None;
    let mut raw = Vec::new();
    let mut projected = Vec::new();
    let mut wins = 0;
    let mut pairs = 0;
    let mut frames = 0;
    let mut visible = 0;
    let mut compensated = 0;
    let mut occluded = None;
    let start = Instant::now();
    if verbose {
        println!(
            "data,pts_us,native_x,raw_x,projected_x,platform_x,px_per_frame,touch,dir_x,projected"
        );
    }
    let bounds = Placement {
        left: 0,
        top: 0,
        width: 652,
        height: 1260,
        dpi: 96,
    };
    while let Some(p) = video.select(1).unwrap() {
        let stamp = p.stamp;
        if stamp.us > 14_000_000 {
            break;
        }
        assert_eq!(p.pic.dimensions(), (652, 1260));
        // Compare before the engine sees this frame: no future pixels
        // or detection results can influence the previous prediction.
        if stamp.us > 6_000_000 {
            frames += 1;
            if let Some(x) = native(&p.pic) {
                visible += 1;
                if let Some(Prediction {
                    source,
                    original,
                    projected: predicted,
                    adjusted,
                }) = pending.take()
                {
                    assert!((33_300..=33_400).contains(&(stamp.us - source)));
                    let before = (x - original).abs();
                    let after = (x - predicted).abs();
                    if source.abs_diff(10_933_333) <= 100 {
                        occluded = Some(after);
                    }
                    pairs += 1;
                    compensated += usize::from(adjusted);
                    wins += usize::from(after < before);
                    raw.push(before);
                    projected.push(after);
                }
            }
        }
        let pixels = Frame::new(&p.pic, 652, 1260, 652 * 4, 4, Format::Rgba).unwrap();
        let path = engine.process(pixels, stamp, Rect::new(14., 50., 624., 1198.));
        let at = start + Duration::from_micros(stamp.us);
        let frame = timing.render_at(
            LiveFrame {
                captured: at,
                stamp,
                placement: bounds,
                readback: None,
                source: path.as_ref(),
                analysis_us: 0,
            },
            &engine,
            opts,
            at + Duration::from_micros(33_333),
        );
        let layer = frame.layer.unwrap();
        if verbose && let Some(b) = engine.last.as_ref() {
            let xx = native(&p.pic).unwrap_or(-1.);
            let x0 = crossing(&layer.marks).unwrap_or(-1.);
            let x1 = crossing(layer.overlay_marks()).unwrap_or(-1.);
            let bx = b.body.map_or(-1., |p| b.transform.screen(p.center).0);
            let bv = b
                .body
                .map_or(0., |p| p.velocity.0 * b.transform.pitch / 30.);
            let touch = usize::from(engine.touch_point().is_some());
            let vx = b.aim.map_or(0., |a| a.direction.0);
            let c = usize::from(layer.timing.as_ref().is_some_and(|m| m.compensation_us > 0));
            println!(
                "data,{},{xx:.2},{x0:.2},{x1:.2},{bx:.2},{bv:.2},{touch},{vx:.3},{c}",
                stamp.us
            );
        }
        pending = crossing(&layer.marks)
            .zip(crossing(layer.overlay_marks()))
            .map(|(original, projected)| Prediction {
                source: stamp.us,
                original,
                projected,
                adjusted: layer.timing.as_ref().is_some_and(|m| m.compensation_us > 0),
            });
    }
    raw.sort_by(f64::total_cmp);
    projected.sort_by(f64::total_cmp);
    assert_eq!(frames, 240);
    assert!(
        visible >= 220 && pairs * 10 >= visible * 9,
        "{pairs} pairs, {visible} reference dashes"
    );
    let p50 = pairs / 2;
    let p90 = pairs * 9 / 10;
    println!(
        "frames={frames}, native={visible}, pairs={pairs}, compensated={compensated}, wins={wins}, raw p50={:.2} p90={:.2}, projected p50={:.2} p90={:.2}",
        raw[p50], raw[p90], projected[p50], projected[p90]
    );
    println!(
        "P95 {:.2} {:.2} worst {:.2} {:.2} occluded={occluded:?}",
        raw[pairs * 95 / 100],
        projected[pairs * 95 / 100],
        raw[pairs - 1],
        projected[pairs - 1]
    );
    assert!(projected[p50] < raw[p50] * 0.6);
    assert!(projected[p90] < raw[p90]);
    assert!(projected[pairs * 95 / 100] < raw[pairs * 95 / 100]);
    assert!(projected[pairs - 1] < raw[pairs - 1]);
    assert!(wins * 2 > pairs);
    // A recorded reflection covers the launcher platform at 10.933 s.
    // Omitting the frame would hide the largest error on this clip.
    assert!(
        occluded.is_some_and(|dx| dx < 25.),
        "occluded platform {occluded:?}"
    );
}
