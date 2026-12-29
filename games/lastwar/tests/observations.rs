//! Independent screen coordinates from stills and a 30 Hz recording.
use geometry::{Ray, V};
use lastwar::{Board, event_ricochet::physics::Field, session::Engine, targeting};
use runtime::{Format, Frame, Session, Stamp};

fn picture<T>(path: &str, inspect: impl FnOnce(Frame<'_>) -> T) -> T {
    let pixels = image::open(test_data::data().join(path))
        .unwrap()
        .into_rgb8();
    let (w, h) = (pixels.width() as usize, pixels.height() as usize);
    inspect(Frame::new(&pixels, w, h, w * 3, 3, Format::Rgb).unwrap())
}

fn board(path: &str) -> Board {
    picture(path, |frame| {
        lastwar::detect(frame)
            .board
            .unwrap_or_else(|| panic!("no board in {path}"))
    })
}

// Isolate wall geometry from moving bodies and target selection.
fn walls(b: &Board, ray: Ray) -> Vec<V> {
    Field::new(&b.scene, None, None, &[], targeting::logical_speed())
        .solve(ray, 5)
        .points
        .into_iter()
        .map(|p| b.transform.screen(p))
        .collect()
}

fn residual(path: &[V], segment: usize, tip: V) -> f64 {
    let a = path[segment];
    let d = path[segment + 1] - a;
    let offset = (tip - a).dot(d.unit());
    (tip - (a + d.unit() * offset.clamp(0., d.len()))).len()
}

#[test]
fn measured_aim_and_projectile_trails() {
    for (name, angle, trail) in [
        ("82676", 20.72, None),
        ("82677", 36.08, Some((5, V(325., 691.), V(180., 799.)))),
        ("82678", -57.54, Some((2, V(180., 598.), V(84., 747.)))),
    ] {
        let b = board(&format!("grid/{name}.png"));
        let ray = b.aim.unwrap();
        let deg = ray.direction.1.atan2(ray.direction.0).to_degrees();
        let path = walls(&b, ray);
        assert!((deg - angle).abs() < 1., "{name}: {deg}");
        assert!((165.0..=205.0).contains(&path[0].0), "{name}: {path:?}");
        let error = if name == "82677" {
            path[1].1 - 1242.
        } else {
            path[1].0 - 240.
        };
        assert!(error.abs() < 5., "{name}: {path:?}");
        if let Some((i, tip, tail)) = trail {
            let dir = (path[i + 1] - path[i]).unit();
            let offset = (tip - path[i]).dot(dir);
            assert!((0.0..=(path[i + 1] - path[i]).len()).contains(&offset));
            assert!(residual(&path, i, tip) < 12., "{name}: {path:?}");
            assert!(dir.dot((tip - tail).unit()) > 1.5_f64.to_radians().cos());
        }
    }
}

#[test]
fn measured_first_contact_and_square_steps_beside_bevels() {
    for level in 1..=3 {
        let b = board(&format!("levels/level{level}.jpg"));
        let ray = b
            .aim
            .unwrap_or_else(|| panic!("missing aim on level {level}, transform {:?}", b.transform));
        let hit = walls(&b, ray)[1];
        match level {
            1 => assert!(
                ray.direction.0 > 0.95 && (610.0..=640.0).contains(&hit.0),
                "{hit:?}"
            ),
            2 => assert!(
                ray.direction.1 > 0.99 && (535.0..=555.0).contains(&hit.1),
                "{hit:?}"
            ),
            _ => assert!(
                ray.direction.1 < -0.9 && (170.0..=190.0).contains(&hit.1),
                "{hit:?}"
            ),
        }
        if level == 3 {
            continue;
        }
        let down = |x, y| {
            walls(
                &b,
                Ray {
                    origin: b.transform.logical(V(x, y)),
                    direction: V(0., 1.),
                },
            )
        };
        for i in 0..3 {
            let step = f64::from(i) * 27.9;
            let path = down(199.5 + step, 1000.);
            let out = (path[2] - path[1]).unit();
            assert!(
                (path[1].1 - 1018.8 - step).abs() < 0.01 && out.1 < -0.999,
                "step {path:?}"
            );
            let inset = step + 13.95;
            for (x, heading) in [(101.9 + inset, 1.), (604.1 - inset, -1.)] {
                let path = down(x, 1155.);
                let out = (path[2] - path[1]).unit();
                assert!(
                    (path[1].1 - 1158.3 - inset).abs() < 0.01 && out.0 * heading > 0.999,
                    "bevel {path:?}"
                );
            }
        }
    }
}

#[test]
#[ignore = "decodes the recorded JPEG sequence"]
fn released_shot_follows_observed_projectile_before_and_after_bounce() {
    let mut engine = Engine::default();
    engine.set_advice(false);
    let mut launches = Vec::new();
    let observations = [
        (24, V(224., 682.)),
        (27, V(307., 593.)),
        (30, V(385., 489.)),
        (34, V(458., 399.)),
        (38, V(557., 281.)),
        (47, V(332., 456.)),
        (51, V(228., 544.)),
        (55, V(123., 630.)),
    ];
    for id in 1..=60 {
        let stamp = Stamp {
            id,
            us: (id - 1) * 1_000_000 / 30,
            revision: 1,
        };
        picture(&format!("video/reg{id:03}.jpg"), |frame| {
            engine.process(frame, stamp, frame.rect())
        });
        if let Some(shot) = engine.shot_snapshot().filter(|s| s.stamp == stamp) {
            let transform = engine.last.as_ref().unwrap().transform;
            let path = shot
                .trace
                .points
                .iter()
                .map(|&p| transform.screen(p))
                .collect::<Vec<_>>();
            launches.push((id, path));
        }
    }
    let [(release, points)] = launches.as_slice() else {
        panic!("expected one release, got {}", launches.len())
    };
    assert!(*release <= observations[0].0);
    for (id, p) in observations {
        let error = residual(points, if id <= 38 { 2 } else { 3 }, p);
        assert!(error < 25., "frame {id}: {error} px {points:?}");
    }
}
