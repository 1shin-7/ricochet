use lastwar::session::Engine;
use runtime::{Format, Frame, Session, Stamp};

#[test]
fn local_fit_measures_current_pixels_and_recovers_a_turn_in_the_same_frame() {
    let pic = image::open(test_data::game().join("event_ricochet/windows/wide.png"))
        .unwrap()
        .into_rgb8();
    let mut engine = Engine::default();
    engine.set_advice(false);
    let mut feed = |image: &image::RgbImage, id, revision| {
        let (w, h) = (image.width() as usize, image.height() as usize);
        let f = Frame::new(image, w, h, w * 3, 3, Format::Rgb).unwrap();
        let path = engine.process(
            f,
            Stamp {
                id,
                us: id * 33333,
                revision,
            },
            lastwar::client_area(f),
        );
        (engine.last.clone(), engine.guide_samples(), path)
    };
    feed(&pic, 1, 1);
    let (initial, _, _) = feed(&pic, 2, 1);
    let initial = initial.unwrap();
    let first = initial.aim.unwrap();
    let (stable, reads, trace) = feed(&pic, 3, 1);
    assert!(trace.is_some());
    let stable = stable.unwrap().aim.unwrap();
    assert!((stable.origin - first.origin).len() < 0.03);
    assert!((stable.direction - first.direction).len() < 0.001);
    let mut blank = pic.clone();
    for (x, y, p) in blank.enumerate_pixels_mut() {
        if (1124..1347).contains(&x) && (1100..1170).contains(&y) {
            continue;
        }
        if p[0] > 205 && p[1] > 175 && p[2] < 119 {
            *p = image::Rgb([150, 190, 220]);
        }
    }
    let mut vertical = blank.clone();
    let pos = initial.transform.screen(initial.body.unwrap().center);
    let (x, y) = (
        pos.0.round() as u32,
        (pos.1 - initial.transform.pitch * 4.5).round() as u32,
    );
    for i in 0..480 {
        if i % 24 < 14 {
            for j in x - 3..=x + 3 {
                vertical.put_pixel(j, y - i, image::Rgb([255, 228, 30]));
            }
        }
    }
    let (turned, turn_reads, trace) = feed(&vertical, 4, 1);
    let ray = turned.unwrap().aim.unwrap();
    assert!(
        trace.is_some()
            && ray.direction.1 < -0.9999
            && (initial.transform.screen(ray.origin).0 - pos.0).abs() < 1.
    );
    let (absent, _, trace) = feed(&blank, 5, 1);
    assert!(absent.unwrap().aim.is_none() && trace.is_none());
    let (_, full, path) = feed(&pic, 6, 1);
    assert!(path.is_some());
    let (_, revised, _) = feed(&pic, 7, 2);
    assert_eq!(revised, full);
    assert!(
        turn_reads > full,
        "the turn must exercise the local fit before full recovery"
    );
    let (_, late, _) = feed(&pic, 11, 2);
    assert_eq!(late, full);
    let resized = image::open(test_data::game().join("event_ricochet/windows/narrow.png"))
        .unwrap()
        .into_rgb8();
    let (smaller, _, path) = feed(&resized, 12, 3);
    assert!(path.is_some() && smaller.unwrap().transform.pitch < initial.transform.pitch);
    assert!(
        reads * 5 < full,
        "{reads} samples tracking, {full} after loss"
    );
}
