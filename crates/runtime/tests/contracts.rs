use action::{Capabilities, Failure, Primitive, Simulator, Target, Ticket};
use layout::{CaptureSpace, ClientSpace, Mapping, Point, Rect, Rotation, Transform, Viewport};
use runtime::{
    host::{Host, HostError},
    intent::*,
    scene::*,
};

fn viewport() -> Viewport {
    let r = Rect::new(0., 0., 100., 50.);
    Viewport {
        capture: r,
        client: r,
        surface: r,
        input: Rect::new(-40., 20., 200., 100.),
        rotation: Rotation::None,
        dpi: 96,
    }
}
fn target(layout: u64, x: f64) -> Target {
    Target {
        center: Point::new(x, 5.),
        layout,
        scene: 2,
        valid_until: 500,
        shortcut: None,
    }
}
fn view(mapping: &Mapping, frame: u64) -> Observation<'_> {
    Observation {
        frame,
        now: frame * 10,
        observed_us: frame * 10,
        scene: 2,
        mapping,
        interactive: true,
    }
}
fn lane() -> Lane<u8, Simulator> {
    Lane::new(
        Simulator {
            capabilities: Capabilities {
                pointer: true,
                ..Default::default()
            },
            ..Default::default()
        },
        2,
    )
}
#[test]
fn invalid_viewport_revokes_the_previous_input_mapping() {
    let mut m = Mapping::default();
    let mut v = viewport();
    let rev = m.bind(v).unwrap();
    let p = Point::new(10., 5.);
    assert_eq!(m.input(rev, p), Some(Point::new(-20., 30.)));
    v.dpi = 0;
    assert!(m.bind(v).is_none());
    assert!(m.input(rev, p).is_none());
    v.dpi = 96;
    let rev2 = m.bind(v).unwrap();
    assert_ne!(rev, rev2);
    v.dpi = 144;
    let rev3 = m.bind(v).unwrap();
    assert!(m.input(rev2, p).is_none());
    assert!(m.input(rev3, Point::new(100., 5.)).is_none());
    let t =
        Transform::<CaptureSpace, ClientSpace>::between(v.capture, v.client, Rotation::Clockwise)
            .unwrap();
    let c = Point::new(10., 5.);
    assert!((t.map(c).x - 90.).abs() < 1e-6);
    assert!((t.then(t.inverse().unwrap()).map(c).y - 5.).abs() < 1e-6);
}
#[test]
fn timeout_at_target_deadline_prevents_submission() {
    let mut m = Mapping::default();
    let rev = m.bind(viewport()).unwrap();
    let mut lane = lane();
    lane.request(1, 1000).unwrap();
    let result = lane.observe(view(&m, 50), |_| {
        Decision::Plan(ActionPlan::activate(target(rev, 10.)))
    });
    assert!(lane.executor().submitted.is_empty());
    assert_eq!(result.unwrap().result, Err(Failure::Expired));
}
#[test]
fn safe_retry_rebinds_only_on_fresh_evidence_and_never_resends_by_default() {
    let mut m = Mapping::default();
    let rev = m.bind(viewport()).unwrap();
    let mut l = lane();
    let id = l.request(1, 1000).unwrap();
    assert_eq!(l.request(1, 400), Ok(id));
    let cp = |x| {
        Decision::Plan(ActionPlan {
            feedback_us: 12,
            target: target(rev, x),
            retry: Retry::Safe { max_attempts: 2 },
        })
    };
    assert!(l.observe(view(&m, 1), |_| cp(4.)).is_none());
    assert!(l.observe(view(&m, 1), |_| panic!()).is_none());
    assert!(l.observe(view(&m, 2), |_| cp(5.)).is_none());
    assert_eq!(l.executor().submitted.len(), 1);
    l.observe(view(&m, 3), |_| cp(10.));
    assert_eq!(
        l.executor().submitted[1].primitive,
        Primitive::Click(Point::new(-20., 30.))
    );
    assert_eq!(l.executor().cancelled, [Ticket(1)]);
    assert_eq!(
        l.observe(view(&m, 5), |_| cp(20.)).unwrap().result,
        Err(Failure::Uncertain)
    );
    assert_eq!(l.executor().submitted.len(), 2);
    l.request(2, 1000).unwrap();
    l.observe(view(&m, 6), |_| {
        Decision::Plan(ActionPlan::activate(target(rev, 4.)))
    });
    assert_eq!(l.expire(1000)[0].result, Err(Failure::Uncertain));
    assert_eq!(l.executor().cancelled, [Ticket(1), Ticket(2), Ticket(3)]);
}
#[test]
fn cyclic_dependencies_block_no_other_request() {
    let mut m = Mapping::default();
    let rev = m.bind(viewport()).unwrap();
    let mut l = lane();
    l.request(1, 1000).unwrap();
    l.request(2, 1000).unwrap();
    assert_eq!(l.request(3, 1000), Err(Failure::Busy));
    let result = l.observe(view(&m, 1), |g| {
        Decision::Require(if g == 1 { 3 } else { 1 })
    });
    assert_eq!(result.unwrap().result, Err(Failure::Cycle));
    l.observe(
        Observation {
            interactive: false,
            ..view(&m, 2)
        },
        |_| Decision::Plan(ActionPlan::activate(target(rev, 5.))),
    );
    assert!(l.executor().submitted.is_empty());
    l.observe(view(&m, 3), |_| {
        Decision::Plan(ActionPlan::activate(target(rev, 5.)))
    });
    assert_eq!(l.disconnect()[0].result, Err(Failure::Cancelled));
    assert_eq!(l.executor().cancelled, [Ticket(1)]);
}
#[test]
fn retired_handles_do_not_reach_replacement_sessions() {
    let mut h = Host::default();
    let a = h.attach(4, "one", |_| 0).unwrap();
    let b = h.attach(7, "two", |_| 5).unwrap();
    h.detach(a).unwrap();
    let c = h.attach(4, "one", |_| 3).unwrap();
    let outcomes = h.select([b, a, c], |n| {
        *n += 1;
        *n
    });
    assert_eq!(
        outcomes.into_iter().map(|r| r.result).collect::<Vec<_>>(),
        [Ok(6), Err(HostError::Stale), Ok(4)]
    );
    assert_eq!(h.get_mut(a), Err(HostError::Stale));
    assert_eq!(*h.get(c).unwrap(), 4);
}
#[test]
fn absent_parent_blocks_but_does_not_erase_a_visible_child() {
    let mut r = Resolver::new(vec![
        Rule::new(1).timing(0, 0, 50),
        Rule::new(2).parent(1).timing(0, 0, 50),
    ])
    .unwrap();
    r.update(1, [(2, Evidence::seen(1.)), (1, Evidence::Veto)]);
    assert_eq!(r.get(2).unwrap().presence, Presence::Present);
    assert_eq!(r.get(2).unwrap().interaction, Interaction::Blocked);
    r.update(2, [(2, Evidence::seen(1.)), (1, Evidence::seen(0.9))]);
    assert_eq!(r.get(2).unwrap().interaction, Interaction::Available);
    assert!(r.update(1, [(1, Evidence::Veto)]).is_empty());
    assert_eq!(r.get(2).unwrap().interaction, Interaction::Available);
}
