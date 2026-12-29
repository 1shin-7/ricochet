use lastwar::session::Engine;
use ricochet::Source;
mod support;
use support::TempDump;
#[test]
fn lab_rewind_and_layers() {
    let mut e = Engine::default();
    let mut s = Source::Lab(lastwar::event_ricochet::laboratory::Trial::new(4).unwrap());
    let mut frame = |delta, lines| {
        s.frame(&mut e, delta, Default::default(), lines)
            .unwrap()
            .unwrap()
            .lab
            .unwrap()
    };
    let first = frame(0, true);
    assert_ne!(first, frame(45, true));
    assert_eq!(first, frame(-45, true));
    assert_ne!(first, frame(0, false));
}
#[test]
fn lab_respects_policy_and_releases() {
    let mut s = Source::Lab(lastwar::event_ricochet::laboratory::Trial::new(4).unwrap());
    let mut e = Engine::default();
    e.positions = true;
    let policy = lastwar::targeting::Policy {
        limit: 0,
        ..Default::default()
    };
    let preview = s.frame(&mut e, 0, policy, true).unwrap().unwrap();
    assert_eq!(preview.bounces, 0);
    let mut checked = false;
    for _ in 0..48 {
        s.frame(&mut e, 10, Default::default(), true).unwrap();
        if let Some(w) = &e.window {
            let board = e.last.as_ref().unwrap();
            let player = board.body.unwrap();
            for dt in [w.start, (w.start + w.stop) / 2, w.stop] {
                let t = (dt - w.start) as f64 / (w.stop - w.start) as f64;
                let center = w.a + (w.b - w.a) * t;
                let f = lastwar::targeting::board_field(
                    board,
                    Some(geometry::Body { center, ..player }),
                );
                let r = geometry::Ray {
                    origin: e.pivot.unwrap() + center - player.center,
                    direction: w.ray.direction,
                };
                assert_eq!(f.solve(r, 6).target, Some(w.route.target));
            }
            let path = TempDump::new();
            std::fs::write(&path.0, lastwar::export::snapshot(&e).unwrap()).unwrap();
            let r = lastwar::journal::replay(&path.0, true).unwrap();
            assert_eq!(r.paths, 1);
            assert_eq!(r.mismatches, 0);
            let (a, b, aim, ready) = r.snapshots[0].release.unwrap();
            assert!(
                (b - a).len() > 1.
                    && aim.direction.dot(w.ray.direction) > 0.9999
                    && ready == w.ready
            );
            checked = true;
            break;
        }
    }
    assert!(checked);
    s.frame(&mut e, -480, Default::default(), true).unwrap();
    assert_eq!(e.stamp().unwrap().us, 0);
}
