use super::*;

#[test]
fn angle_adjustment_covers_every_quadrant_and_drops_old_contact() {
    let mut trial = Trial::new(8).unwrap();
    let mut engine = Engine::default();
    for (degrees, direction) in [
        (0., V(1., 0.)),
        (90., V(0., 1.)),
        (180., V(-1., 0.)),
        (270., V(0., -1.)),
        (-45., V(1., -1.).unit()),
        (720., V(1., 0.)),
    ] {
        trial.aim_at(V(10., 4.));
        trial.set_degrees(degrees);
        trial.advance(55_000);
        let first = trial.observe_in(&mut engine, TRANSFORM).trace.points;
        assert!((first[1] - first[0]).unit().dot(direction) > 0.999_999);
    }
}

#[test]
fn cross_adoption_reaches_ready_from_fixed_touch() {
    let mut trial = Trial::new(8).unwrap();
    let mut engine = Engine::default();
    engine.positions = true;
    engine.policy.limit = 5;
    engine.set_advice(true);
    trial.observe_in(&mut engine, TRANSFORM);
    let plan = engine
        .window
        .clone()
        .expect("cross course has a reachable position");
    assert!(trial.adopt(&engine));
    let contact = trial.contact().unwrap();
    assert!((contact - plan.ray.origin).cross(plan.ray.direction).abs() < 1e-8);
    let mut opportunity = None;
    for _ in 0..=216 {
        trial.advance(16_667);
        let s = trial.observe_in(&mut engine, TRANSFORM);
        let w = engine.window.as_ref().unwrap();
        assert!((w.ray.origin - plan.ray.origin).len() < 1e-8);
        assert_eq!(trial.contact(), Some(contact));
        if w.ready {
            assert_eq!(s.trace.target, Some(plan.route.target), "at {}", trial.us);
            opportunity = Some(trial.us);
        }
    }
    trial.seek(opportunity.unwrap());
    assert!(trial.release(engine.policy.limit));
    assert_eq!(trial.shot().unwrap().victim, Some(plan.route.target));
}

#[test]
fn courses_have_distinct_terrain_and_moving_observations() {
    let mut engine = Engine::default();
    let mut terrain = std::collections::HashSet::new();
    for (i, &(key, _)) in COURSES.iter().enumerate() {
        let mut trial = Trial::new(i).unwrap();
        assert!(
            terrain.insert(trial.cells().to_vec()),
            "duplicate terrain at course {i}"
        );
        let first = trial.observe(&mut engine);
        assert!(first.trace.points.len() > 1);
        assert_eq!(first.trace.points[0], trial.origin());
        trial.advance(1_200_000);
        let after = trial.observe(&mut engine);
        assert!(Arc::ptr_eq(&first.scene, &after.scene));
        if matches!(key, "shuttle" | "duo" | "wall" | "diamonds" | "cross") {
            let before = first.player.or(first.other).unwrap();
            let now = after.player.or(after.other).unwrap();
            assert!((before.center - now.center).len() > 1.);
            trial.seek(trial.period_us());
            let end = trial.player().or(trial.other()).unwrap();
            assert!((before.center - end.center).len() < 1e-8);
        }
    }
}

#[test]
fn cross_has_twenty_six_edges_and_hold_tracks_the_same_screen_point() {
    let mut trial = Trial::new(8).unwrap();
    let contact = logical(V(616.2, 781.7));
    trial.aim_at(contact);
    let a = trial.ray();
    let s = trial.observe(&mut Engine::default());
    assert_eq!(s.scene.edges.len(), 26);
    assert_eq!(
        s.scene
            .edges
            .iter()
            .filter(|e| e.d.0.abs() > 0.1 && e.d.1.abs() > 0.1)
            .count(),
        10
    );
    trial.advance(350_000);
    let b = trial.ray();
    assert!(a.direction.dot(b.direction) < 0.995);
    assert!((contact - b.origin).cross(b.direction).abs() < 1e-8);
    let branch = trial.player().unwrap();
    trial.advance(1_800_000);
    assert!(trial.player().unwrap().velocity.dot(branch.velocity) < 0.);
}

#[test]
fn a_moving_target_turns_and_a_shot_can_branch_after_rewind() {
    let mut trial = Trial::new(5).unwrap();
    let a = trial.targets()[0];
    trial.advance(1_500_000);
    let b = trial.targets()[0];
    assert_ne!(b.center, a.center);
    assert_eq!(b.velocity.dot(a.velocity), 0.);
    assert_eq!(b.velocity, trial.other().unwrap().velocity);
    assert!(trial.release(5));
    let end = trial.shot().unwrap().end();
    trial.advance(5000);
    assert!(trial.projectile().is_some());
    assert!(!trial.release(5));
    trial.seek(end);
    assert!(trial.projectile().is_none());
    trial.seek(1_000_000);
    assert!(trial.shot().is_none());
    trial.set_degrees(90.);
    assert!(trial.release(0));
    assert_eq!(trial.shots.len(), 1);
    assert!(trial.shot().unwrap().path[1].1.1 > trial.origin().1);
}

#[test]
fn target_is_removed_only_at_first_actual_impact() {
    let mut trial = Trial::new(8).unwrap();
    trial.seek(100_000);
    let mut engine = Engine::default();
    let s = trial.observe(&mut engine);
    let choice = s
        .advice
        .or_else(|| {
            super::super::targeting::candidates(
                &Field::new(&s.scene, s.player, s.other, &s.targets, logical_speed()),
                s.ray.origin,
                6,
            )
            .first()
            .map(|c| Ray {
                origin: s.ray.origin,
                direction: c.dir,
            })
        })
        .unwrap();
    trial.aim_at(choice.origin + choice.direction * 20.);
    assert!(trial.release(6));
    let shot = trial.shot().unwrap();
    let id = shot.victim.expect("hit");
    let end = shot.end();
    trial.seek(end - 1);
    assert!(trial.alive(id));
    trial.advance(1);
    assert!(!trial.alive(id));
    assert_eq!(trial.targets().len(), 1);
    let origin = trial.origin();
    trial.advance(2 * trial.period_us() + 100_000);
    assert!((trial.origin() - origin).len() > 0.15);
    assert_eq!(trial.targets().len(), 1);
    let last = trial.us;
    assert!(last > trial.period_us() * 2);
    trial.seek(end - 1);
    assert!(trial.alive(id));
    trial.seek(last);
    assert_eq!(trial.us, last);
    assert!(!trial.alive(id));
}
