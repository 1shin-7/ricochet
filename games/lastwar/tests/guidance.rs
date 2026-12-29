use geometry::{Body, Ray, Scene, Target, V};
use lastwar::{
    Board, Transform,
    session::Engine,
    targeting::{Candidate, Window},
};
use runtime::Stamp;

fn stamp(n: u64) -> Stamp {
    Stamp {
        id: n + 1,
        us: n * 25_000,
        revision: 1,
    }
}
fn pos(x: f64) -> Board {
    let p = V(x, 34.);
    Board {
        transform: Transform {
            left: 0.,
            floor: 42.,
            pitch: 1.,
        },
        cells: vec![0; 840],
        scene: Scene {
            size: V(20., 42.),
            edges: vec![],
        }
        .into(),
        body: Some(Body {
            center: p,
            size: V(4., 1.),
            velocity: V(8., 0.),
            low: 2.,
            high: 18.,
        }),
        targets: vec![Target {
            center: V(10., 6.),
            radius: 0.9,
            velocity: V::default(),
        }],
        ammo: Some(6),
        aim: Some(Ray {
            origin: p - V(0., 2.65),
            direction: V(1., 0.),
        }),
    }
}
#[test]
fn wrong_heading_never_prompts_release() {
    let b = pos(10.);
    let r = b.aim.unwrap();
    let dir = V(0., -1.);
    let mut w = Window {
        a: V(9.6, 34.),
        b: V(10.4, 34.),
        ray: Ray {
            direction: dir,
            ..r
        },
        start: 0,
        stop: 100_000,
        ready: false,
        route: Candidate {
            dir,
            span: 3.,
            target: 0,
            faces: vec![],
            normals: vec![],
        },
    };
    assert!(w.validate(&b, r, 50_000, 3));
    assert!(
        !w.ready,
        "the current ray goes right, the suggested ray goes up"
    );
    assert!(w.validate(
        &b,
        Ray {
            direction: dir,
            ..r
        },
        50_000,
        3
    ));
    assert!(w.ready);
    let mut shown = lastwar::targeting::board_field(&b, b.body).solve(w.ray, 3);
    assert!(w.ready_for(Some(&shown)));
    shown.faces.push(2);
    assert!(!w.ready_for(Some(&shown)));
    assert!(!w.ready_for(None));
    // Once this pass is missed, the next opportunity is on the way back.
    assert!(w.validate(&pos(11.4), r, 2_000_000, 3));
    assert!(!w.ready);
    assert!(w.a.0 > w.b.0);
    assert_eq!(w.start, 3_775_000);
}
#[test]
fn anchor_survives_ten_round_trips_and_a_missed_shot() {
    let mut e = Engine::default();
    e.positions = true;
    let mut expected = None;
    let mut passages = 0;
    let mut inside = false;
    for i in 0..=1600 {
        let x = 18. - ((i % 160) as f64 - 80.).abs() * 0.2;
        let mut b = pos(x);
        b.body.as_mut().unwrap().velocity.0 = if i % 160 < 80 { 8. } else { -8. };
        if i >= 121 {
            b.ammo = Some(5)
        }
        if let Some((_, ray)) = expected {
            let r: Ray = ray;
            b.aim.as_mut().unwrap().direction =
                (r.origin + r.direction * 15. - b.aim.unwrap().origin).unit();
        }
        if i == 121 {
            b.aim = None
        }
        let trace = e.update(b, stamp(i));
        if i == 121 {
            continue;
        }
        let w = e
            .window
            .as_ref()
            .expect("lock should survive missed passages");
        let c = (w.a + w.b) * 0.5;
        let (center, ray) = *expected.get_or_insert((c, w.ray));
        assert!(
            (center - c).len() < 1e-8
                && (ray.origin - w.ray.origin).len() < 1e-8
                && (ray.direction - w.ray.direction).len() < 1e-8,
            "anchor moved on frame {i}"
        );
        if w.ready {
            assert_eq!(trace.unwrap().target, Some(0));
            if !inside {
                passages += 1
            }
        }
        inside = w.ready;
    }
    assert!(passages >= 10, "only {passages} usable windows");
}

#[test]
fn moving_touch_projection_retraces_the_full_path_without_changing_source() {
    let mut e = Engine::default();
    e.set_advice(false);
    let finger = V(18., 13.);
    let cells = vec![0; 840];
    let scene = std::sync::Arc::new(lastwar::build_scene(&cells));
    let sample = |x| {
        let mut b = pos(x);
        b.scene = scene.clone();
        b.targets.clear();
        let a = b.aim.as_mut().unwrap();
        a.direction = (finger - a.origin).unit();
        b
    };
    for i in 0..12 {
        e.update(sample(4. + i as f64 * 0.2), stamp(i));
    }
    assert!((e.touch_point().unwrap() - finger).len() < 1e-6);
    let raw = e.last.as_ref().unwrap().aim.unwrap();
    let predicted = e.projected_trace(25_000).unwrap();
    let measured = e.update(sample(6.4), stamp(12)).unwrap();
    assert!(predicted.points.len() > 4);
    assert_eq!(measured.faces, predicted.faces);
    assert_eq!(predicted.points.len(), measured.points.len());
    for (a, b) in predicted.points.iter().zip(&measured.points) {
        assert!((*a - *b).len() < 1e-6)
    }
    assert!((raw.origin - predicted.points[0]).len() > 0.19);
    assert!(e.projected_trace(180_000).is_none());
}

#[test]
fn ammo_drop_without_guide_is_still_a_fire_event() {
    let mut engine = Engine::default();
    let mut board = pos(8.);
    board.aim = None;
    for (i, (ammo, expected)) in [
        (Some(6), false),
        (None, false),
        (Some(5), true),
        (None, false),
        (Some(5), false),
        (Some(3), false),
        (Some(2), true),
    ]
    .into_iter()
    .enumerate()
    {
        board.ammo = ammo;
        engine.update(board.clone(), stamp(i as u64));
        assert_eq!(engine.fired_this_frame(), expected, "ammo sample {i}");
        assert!(engine.shot().is_none());
    }
}

#[test]
fn ammo_consumption_latches_preceding_path_even_when_obstructions_move() {
    let mut e = Engine::default();
    e.set_advice(false);
    let mut b = pos(10.);
    b.aim.as_mut().unwrap().direction = V(0., -1.);
    let wall = Body {
        center: V(10., 22.),
        size: V(8., 1.),
        velocity: V(1., 0.),
        low: 3.,
        high: 16.,
    };
    let first = e
        .update_with_other(b.clone(), Some(wall), stamp(0))
        .unwrap();
    assert_eq!(first.normals[0], V(0., 1.));
    b.ammo = Some(5);
    let now = e.update_with_other(b.clone(), None, stamp(1)).unwrap();
    assert_eq!(now.target, Some(0));
    for i in 2..9 {
        e.update_with_other(b.clone(), None, stamp(i));
        let shot = e.shot_snapshot().unwrap();
        assert_eq!(shot.source.id, 1);
        assert_eq!(shot.trace.points, first.points);
    }
    for i in 9..70 {
        e.update_with_other(b.clone(), None, stamp(i));
    }
    assert!(e.shot().is_none());
}

#[test]
fn lock_survives_lab_rewind_and_resets_on_confirmed_enemy_change() {
    let mut e = Engine::default();
    e.positions = true;
    let mut b = pos(10.);
    b.targets.push(Target {
        center: V(18., 14.),
        radius: 0.9,
        velocity: V::default(),
    });
    e.update_with_other(b.clone(), None, stamp(42));
    let first = e.plan_id().unwrap();
    let index = e.window.as_ref().unwrap().route.target;
    b.targets.reverse();
    e.update_with_other(b.clone(), None, stamp(1));
    assert_eq!(e.plan_id(), Some(first));
    assert_eq!(e.window.as_ref().unwrap().route.target, index);
    b.targets.remove(1 - index);
    e.update_with_other(b, None, stamp(2));
    assert_ne!(e.plan_id(), Some(first));
    assert_eq!(e.window.as_ref().unwrap().route.target, 0);
}

#[test]
fn first_motion_period_preempts_an_ordinary_sweep() {
    use std::time::{Duration, Instant};
    let mut engine = Engine::default();
    engine.positions = true;
    engine.enable_background(runtime::host::InstanceId {
        slot: 1,
        generation: 1,
    });
    let mut early = pos(5.);
    early.body.as_mut().unwrap().high = f64::NAN;
    engine.update(early, stamp(0));
    engine.update(pos(5.2), stamp(1));
    let until = Instant::now() + Duration::from_secs(2);
    while engine.window.is_none() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(2));
        engine.refresh();
    }
    assert!(engine.window.unwrap().ray.direction.1 < -0.8);
}

#[test]
fn projected_gate_can_block_a_stationary_muzzle() {
    let mut b = pos(10.);
    b.body = None;
    b.aim.as_mut().unwrap().direction = V(0., -1.);
    let wall = Body {
        center: V(6.05, 22.),
        size: V(4., 1.),
        velocity: V(8., 0.),
        low: 2.,
        high: 18.,
    };
    let mut e = Engine::default();
    e.set_advice(false);
    e.update_with_other(b.clone(), Some(wall), stamp(0));
    let current = e
        .update_with_other(b.clone(), Some(wall), stamp(1))
        .unwrap();
    assert_eq!(current.target, Some(0));
    let preview = e.projected_trace(50_000).unwrap();
    let next = e
        .update_with_other(
            b,
            Some(Body {
                center: V(6.45, 22.),
                ..wall
            }),
            stamp(3),
        )
        .unwrap();
    assert_eq!(preview.points, next.points);
    assert_eq!(preview.normals[0], V(0., 1.));
}

#[test]
fn display_turn_can_use_two_extrema_without_enabling_position_advice() {
    let mut engine = Engine::default();
    engine.set_advice(false);
    for n in 0..=150 {
        let x = 13. - ((n % 100) as f64 - 50.).abs() * 0.2;
        let mut b = pos(x);
        let q = b.body.as_mut().unwrap();
        q.low = f64::NAN;
        q.high = f64::NAN;
        q.velocity = V::default();
        engine.update(b, stamp(n));
    }
    let current = engine.last.as_ref().unwrap().body.unwrap();
    assert!(current.low.is_nan() && current.high.is_nan());
    let next = engine.projected_trace(25_000).unwrap();
    assert!(
        (next.points[0].0 - 12.8).abs() < 0.05,
        "predicted {:?}",
        next.points[0]
    );
}

fn aimed_lock() -> (Engine, Board, geometry::Trace) {
    let mut e = Engine::default();
    e.positions = true;
    e.update(pos(10.), stamp(0));
    let w = e.window.as_ref().unwrap();
    let mut b = pos(w.center().0);
    b.aim = Some(w.ray);
    let path = e.update(b.clone(), stamp(1)).unwrap();
    assert!(e.window.as_ref().unwrap().ready_for(Some(&path)));
    (e, b, path)
}

#[test]
fn missing_dashes_keep_the_anchor_but_never_a_line_or_green_light() {
    let (mut e, b, source) = aimed_lock();
    let id = e.plan_id();
    let first = e.window.as_ref().unwrap().clone();
    let mut missing = b.clone();
    missing.aim = None;
    for n in 2..=7 {
        let p = missing.body.as_mut().unwrap();
        p.center.0 += 0.2;
        assert!(e.update(missing.clone(), stamp(n)).is_none());
        assert!(e.refresh().is_none());
        assert!(e.projected_trace(15_000).is_none());
        assert!(e.last.as_ref().unwrap().aim.is_none() && e.advice.is_none() && e.pivot.is_none());
        let w = e
            .window
            .as_ref()
            .expect("a brief gap must keep the spatial guidance visible");
        assert_eq!(e.plan_id(), id);
        assert_eq!(w.center(), first.center());
        assert_eq!(w.ray.origin, first.ray.origin);
        assert_eq!(w.ray.direction, first.ray.direction);
        assert!(!w.ready && !w.ready_for(Some(&source)));
    }
    assert!(e.update(missing, stamp(8)).is_none());
    assert!(e.window.is_none());
    let trace = e.update(b, stamp(9));
    assert_eq!(e.plan_id(), id);
    assert!(e.window.as_ref().unwrap().ready_for(trace.as_ref()));
}

#[test]
fn missing_dashes_never_resurrect_a_shot_or_refresh_its_measurement() {
    for firing_frame in [4, 7] {
        let (mut e, mut b, source) = aimed_lock();
        b.aim = None;
        for n in 2..firing_frame {
            assert!(e.update(b.clone(), stamp(n)).is_none());
            assert!(e.window.is_some());
        }
        b.ammo = Some(5);
        assert!(e.update(b.clone(), stamp(firing_frame)).is_none());
        assert!(e.fired_this_frame() && e.window.is_none());
        if firing_frame == 4 {
            let shot = e.shot_snapshot().unwrap();
            assert_eq!(shot.source, stamp(1));
            assert_eq!(shot.trace.points, source.points);
        } else {
            assert!(e.shot_snapshot().is_none());
        }
        e.update(b, stamp(firing_frame + 1));
        assert!(e.window.is_none());
    }
}

#[test]
fn missing_dashes_do_not_bypass_scene_platform_and_enemy_checks() {
    use runtime::Session;
    let (mut e, mut b, _) = aimed_lock();
    let id = e.plan_id().unwrap();
    let ray = b.aim.take();
    e.update(b.clone(), stamp(2));
    assert!(e.window.is_some());
    let target = b.targets.pop().unwrap();
    e.update(b.clone(), stamp(3));
    assert!(e.window.is_none());
    assert_eq!(e.plan_id(), Some(id));
    b.targets.push(target);
    b.aim = ray;
    e.update(b.clone(), stamp(4));
    assert_eq!(e.plan_id(), Some(id));
    let mut lost = b.clone();
    lost.aim = None;
    lost.body = None;
    e.update(lost, stamp(5));
    assert!(e.window.is_none());
    e.update(b.clone(), stamp(6));
    let mut empty = b.clone();
    empty.aim = None;
    empty.ammo = Some(0);
    e.update(empty, stamp(7));
    assert!(e.window.is_none());
    e.update(b.clone(), stamp(8));
    b.targets.clear();
    b.aim = None;
    for i in 9..=16 {
        e.update(b.clone(), stamp(i));
        assert!(e.window.is_none());
    }
    assert!(e.plan_id().is_none());
    e.update(pos(10.), stamp(17));
    assert_ne!(e.plan_id().unwrap(), id);
    e.reset();
    assert!(e.window.is_none() && e.plan_id().is_none() && e.shot().is_none());
}

#[test]
fn stalled_turn_does_not_delay_a_newly_available_anchor() {
    let mut e = Engine::default();
    e.positions = true;
    let mut stalled = pos(3.);
    stalled.body.as_mut().unwrap().velocity = V::default();
    e.update(stalled, stamp(0));
    assert!(e.window.is_none());
    e.update(pos(3.2), stamp(1));
    assert!(e.window.is_some());
}

#[test]
fn bounce_preference_changes_the_route_to_first_contact() {
    use geometry::Edge;
    use lastwar::{
        event_ricochet::physics::Field,
        targeting::{Policy, Priority, candidates, logical_speed, prefer},
    };
    let scene = Scene {
        size: V(706., 1537.),
        edges: vec![
            Edge::new(V(100., 0.), V(100., 1500.)),
            Edge::new(V(600., 1500.), V(600., 0.)),
        ],
    };
    let targets = [Target {
        center: V(560., 830.),
        radius: 24.,
        velocity: V::default(),
    }];
    let field = Field::new(&scene, None, None, &targets, logical_speed());
    let origin = V(140., 450.);
    let routes = candidates(&field, origin, 4);
    for (priority, bounces) in [
        (Priority::Fewer, 0),
        (Priority::More, 1),
        (Priority::Full, 4),
    ] {
        let ray = Ray {
            origin,
            direction: V(1., 0.),
        };
        let chosen = prefer(
            &routes,
            &targets,
            ray,
            Policy {
                priority,
                limit: 4,
                nearest: false,
            },
        )
        .unwrap();
        let path = field.solve(
            Ray {
                origin,
                direction: chosen.dir,
            },
            4,
        );
        assert_eq!(path.target, Some(0));
        assert_eq!(path.normals.len(), bounces, "{priority:?}");
        assert!(((*path.points.last().unwrap() - targets[0].center).len() - 24.).abs() < 0.01);
    }
}
