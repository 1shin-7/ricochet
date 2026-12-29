//! Offline synthetic geometry exercises the same queue used by camera sessions.
use geometry::{Ray, Scene, Target, V};
use lastwar::{Board, Transform, session::Engine, targeting::Policy};
use runtime::{Session, Stamp, host::InstanceId};
use std::time::{Duration, Instant};

fn board(side: f64) -> Board {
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
        aim: Some(Ray {
            origin: V(10., 20.),
            direction: V(1., 0.),
        }),
        ammo: Some(6),
        body: None,
        targets: vec![Target {
            center: V(10. + side * 6., 20.),
            velocity: V::default(),
            radius: 0.75,
        }],
    }
}
fn wait_advice(e: &mut Engine, side: f64) {
    let deadline = Instant::now() + Duration::from_secs(4);
    while e.advice.is_none() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(1));
        e.refresh().unwrap();
    }
    let solution = e.advice.as_ref().expect("no sweep result");
    assert!(solution.dir.0 * side > 0.99);
    assert_eq!(solution.target, 0);
}
fn live(slot: u64) -> Engine {
    let mut engine = Engine::default();
    engine.enable_background(InstanceId {
        slot,
        generation: 1,
    });
    engine
}
#[test]
fn async_search_keeps_immediate_ray_and_isolates_instances() {
    let mut right = live(1);
    let mut left = live(2);
    let stamp = Stamp {
        id: 1,
        us: 50_000,
        revision: 1,
    };
    let tr = right.update(board(1.), stamp).unwrap();
    assert_eq!(tr.target, Some(0));
    assert!(right.advice.is_none());
    assert!(left.update(board(-1.), stamp).unwrap().target.is_none());
    wait_advice(&mut right, 1.);
    wait_advice(&mut left, -1.);
    right.reset();
    assert!(right.advice.is_none());
    assert!(left.advice.as_ref().unwrap().dir.0 < 0.);
}
#[test]
fn late_search_does_not_restore_expired_or_displaced_advice() {
    let mut e = live(1);
    let stamp = Stamp {
        id: 1,
        us: 50_000,
        revision: 1,
    };
    e.update(board(1.), stamp);
    wait_advice(&mut e, 1.);
    let expired = Stamp {
        id: 2,
        us: 180_000,
        ..stamp
    };
    e.update(board(1.), expired);
    assert!(e.advice.is_none());
    e.update(
        board(-1.),
        Stamp {
            id: 3,
            us: 190_000,
            ..stamp
        },
    );
    assert!(e.advice.is_none());
    wait_advice(&mut e, -1.);
    e.set_policy(Policy {
        limit: 1,
        ..Policy::default()
    });
    assert!(e.advice.is_none());
    wait_advice(&mut e, -1.);
    e.reset();
    e.update(board(1.), stamp);
    assert!(e.advice.is_none());
    wait_advice(&mut e, 1.);
}

#[test]
fn small_target_motion_rechecks_contact_inside_one_model() {
    let mut e = live(1);
    let stamp = Stamp {
        id: 1,
        us: 50_000,
        revision: 1,
    };
    let mut b = board(1.);
    b.targets[0].radius = 0.15;
    e.update(b.clone(), stamp);
    wait_advice(&mut e, 1.);
    b.targets[0].center.1 += 0.42;
    e.update(
        b,
        Stamp {
            id: 2,
            us: 55_000,
            ..stamp
        },
    );
    assert_eq!(e.models, 1);
    assert!(e.advice.is_none());
    wait_advice(&mut e, 1.);
    assert!(e.advice.unwrap().dir.1 > 0.05);
}
