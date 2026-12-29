use lastwar::{
    automation::{self, Facts, LastWar, SearchScene},
    layers::{LayerId, Layers, SearchTab},
    offline::{Config, Outcome, Simulation, replay},
};
use sdk::{
    action::Primitive,
    diagnostics::{decode_events, encode_events},
    prelude::*,
    runtime::intent::Transition,
    vision::Format,
};

const EVENT: &str = "events/wide.png";
const NARROW: &str = "events/narrow.png";
const HUNT: &str = "world/search-wide.png";
const FORMATION: &str = "formation/battle.png";
fn stamp(id: u64) -> Stamp {
    Stamp {
        id,
        us: id * 40_000,
        revision: 1,
    }
}
fn fixture(name: &str) -> image::RgbImage {
    let root = test_data::game();
    image::open(root.join(name)).unwrap().into_rgb8()
}
fn frame(image: &image::RgbImage) -> Frame<'_> {
    let w = image.width() as usize;
    Frame::new(image, w, image.height() as usize, w * 3, 3, Format::Rgb).unwrap()
}
fn run(config: Config) -> Simulation {
    Simulation::new(
        InstanceId {
            slot: 7,
            generation: 3,
        },
        config,
    )
}
fn feed(sim: &mut Simulation, start: u64, file: &str) {
    let image = fixture(file);
    for i in start..start + 2 {
        sim.sample(stamp(i), frame(&image)).unwrap();
    }
}
fn verified(s: Simulation, config: Config) -> Outcome {
    let log = s.finish().unwrap();
    let replayed = replay(&log.bytes, config).unwrap();
    assert_eq!(log.outcome, replayed);
    replayed
}

#[test]
fn simultaneous_instances_choose_independent_inputs_and_ignore_late_feedback() {
    let mut host = Host::default();
    let pc = host
        .attach(21, "lastwar", |id| Simulation::new(id, Config::default()))
        .unwrap();
    let mobile = Config {
        capabilities: Capabilities {
            touch: true,
            ..Default::default()
        },
        ..Default::default()
    };
    let phone = host
        .attach(23, "lastwar", |id| Simulation::new(id, mobile))
        .unwrap();
    let requests = host.select([pc, phone], |s| s.request(800_000).unwrap());
    for r in requests {
        let s = host.get_mut(r.id).unwrap();
        assert_eq!(s.request(900_000).unwrap(), r.result.unwrap());
        feed(s, 1, EVENT);
        assert_eq!(s.actions().len(), 1);
        s.sample(stamp(1), frame(&fixture(HUNT))).unwrap();
        assert_ne!(
            s.layers().get(LayerId::Search).interaction,
            sdk::runtime::scene::Interaction::Available
        );
    }
    let pc_session = host.get_mut(pc).unwrap();
    feed(pc_session, 3, HUNT);
    let a = verified(host.detach(pc).unwrap(), Config::default());
    assert_eq!(a.reports.len(), 1);
    assert_eq!(a.reports[0].result, Ok(()));
    assert_eq!(a.feedback.len(), 2);
    assert!(
        a.feedback
            .iter()
            .all(|(_, v)| matches!(v,Ok(c) if c.tab==Some(SearchTab::Hunt)))
    );
    assert_eq!(a.discarded, [1]);
    let Primitive::Click(click) = a.actions[0].primitive else {
        panic!()
    };
    assert!((click.x - 566.).abs() < 12. && (click.y - 1170.).abs() < 12.);
    host.get_mut(phone).unwrap().expire(810_000);
    let b = verified(host.detach(phone).unwrap(), mobile);
    assert_eq!(b.actions[0].primitive, Primitive::Tap(click));
    assert_eq!(b.reports[0].result, Err(Failure::Uncertain));
    assert_eq!(b.cancelled.len(), 1);
}

#[test]
fn recorded_observations_reproduce_decisions_and_accepted_actions() {
    let cfg = Config::default();
    let mut s = run(cfg);
    s.request(500_000).unwrap();
    feed(&mut s, 1, EVENT);
    feed(&mut s, 3, HUNT);
    let log = s.finish().unwrap();
    let actual = replay(&log.bytes, cfg).unwrap();
    assert_eq!(actual, log.outcome);
    assert_eq!(actual.actions.len(), 1);
    assert!(matches!(
        actual.transitions.last(),
        Some(Transition::Confirmed(1))
    ));
    assert_eq!(actual.feedback[0].1.unwrap().selected_card, Some(0));
    assert!(replay(&log.bytes, Config { budget: 1, ..cfg }).is_err());

    let events = decode_events(&log.bytes[..]).unwrap();
    for kind in ["setup", "action", "handler", "terminal", "feedback"] {
        let mut tampered = events.clone();
        let item = tampered.iter_mut().find(|e| e.kind == kind).unwrap();
        if kind == "setup" {
            let mut payload: serde_json::Value = serde_json::from_slice(&item.payload).unwrap();
            payload[2][0] = serde_json::json!(256);
            item.payload = serde_json::to_vec(&payload).unwrap();
        } else {
            item.payload.clear();
        }
        assert!(replay(&encode_events(&tampered).unwrap(), cfg).is_err());
    }
    let without_end = encode_events(&events[..events.len() - 1]).unwrap();
    assert!(replay(&without_end, cfg).is_err());
}

#[test]
fn no_command_is_sent_on_a_budget_miss_and_the_next_frame_can_recover() {
    let cfg = Config {
        budget: 0,
        ..Config::default()
    };
    let mut s = run(cfg);
    s.request(700_000).unwrap();
    feed(&mut s, 1, EVENT);
    assert!(s.actions().is_empty());
    s.set_budget(24);
    s.sample(stamp(3), frame(&fixture(EVENT))).unwrap();
    assert_eq!(s.actions().len(), 1);
    feed(&mut s, 4, HUNT);
    let outcome = verified(s, cfg);
    assert_eq!(outcome.feedback[0].1.unwrap().selected_card, Some(0));
}

#[test]
fn old_capture_cannot_rebind_the_layout_of_an_inflight_observation() {
    let cfg = Config::default();
    let mut s = run(cfg);
    let current = s.submit(stamp(4), frame(&fixture(EVENT)));
    let old = s.submit(stamp(1), frame(&fixture(NARROW)));
    s.complete(old.analyze(), 160_000).unwrap();
    s.complete(current.analyze(), 170_000).unwrap();
    let outcome = verified(s, cfg);
    assert_eq!(outcome.accepted, [4]);
    assert_eq!(outcome.discarded, [1]);
}

#[test]
fn stale_jobs_never_replace_a_newer_layout_or_decision() {
    let cfg = Config::default();
    let mut s = run(cfg);
    let wide = fixture(EVENT);
    let narrow = fixture(NARROW);
    let first = s.submit(stamp(1), frame(&wide));
    let delayed = std::thread::spawn(move || first.analyze());
    let newer = s.submit(stamp(2), frame(&narrow)).analyze();
    s.complete(newer, 81_000).unwrap();
    s.complete(delayed.join().unwrap(), 90_000).unwrap();
    let obsolete = s.submit(stamp(3), frame(&wide)).analyze();
    s.set_budget(12);
    s.complete(obsolete, 130_000).unwrap();
    let out = verified(s, cfg);
    assert_eq!(out.accepted, [2]);
    assert_eq!(out.discarded, [1, 3]);
    assert!(out.actions.is_empty());
}

#[test]
fn active_modal_target_is_relocated_and_a_missing_target_cannot_submit() {
    let cfg = Config::default();
    let mut s = run(cfg);
    feed(&mut s, 1, EVENT);
    let old = Facts::from_layers(s.layers()).back.unwrap();
    s.request(600_000).unwrap();
    feed(&mut s, 3, NARROW);
    let new = Facts::from_layers(s.layers()).back.unwrap();
    assert_ne!(new.layout, old.layout);
    assert_ne!(new.scene, old.scene);
    let Primitive::Click(click) = s.actions()[0].primitive else {
        panic!()
    };
    assert!((click.x - 49.).abs() < 10. && (click.y - 1176.).abs() < 10.);
    feed(&mut s, 5, HUNT);
    assert!(verified(s, cfg).feedback[0].1.is_ok());
    let mut s = run(cfg);
    s.request(150_000).unwrap();
    feed(&mut s, 1, FORMATION);
    assert!(Facts::from_layers(s.layers()).battle.is_some());
    s.expire(160_000);
    let out = verified(s, cfg);
    assert_eq!(out.reports[0].result, Err(Failure::Expired));
    assert!(out.actions.is_empty());
}

#[test]
fn cancellation_rejection_and_missing_capabilities_replay_their_own_causes() {
    for cause in [Failure::Cancelled, Failure::Rejected, Failure::Unsupported] {
        let cfg = Config {
            reject_next: (cause == Failure::Rejected).then_some(cause),
            capabilities: Capabilities {
                pointer: cause != Failure::Unsupported,
                ..Default::default()
            },
            ..Config::default()
        };
        let mut s = run(cfg);
        let request = s.request(800_000).unwrap();
        feed(&mut s, 1, EVENT);
        if cause == Failure::Cancelled {
            s.cancel(request);
        }
        let out = verified(s, cfg);
        assert_eq!(out.feedback, [(request, Err(cause))]);
        assert_eq!(out.reports[0].result, Err(cause));
        assert_eq!(
            out.cancelled.len(),
            usize::from(cause == Failure::Cancelled)
        );
    }
}

#[test]
fn provider_reuses_button_measurement_and_layout_expires_on_resize() {
    let mut s = run(Config::default());
    feed(&mut s, 1, HUNT);
    let a = &s.layers().observation;
    assert!(a.stats.reused > 0 && a.stats.computed > 0);
    let first_frame = a.stats.frame;
    let epoch = a.stats.layout;
    let point = a.controls.search.unwrap();
    assert!((point.x - 1022.).abs() < 10.);
    feed(&mut s, 3, HUNT);
    let b = &s.layers().observation;
    assert_eq!(epoch, b.stats.layout);
    assert!(b.stats.frame > first_frame && b.stats.computed > 0);
    feed(&mut s, 5, "world/search-narrow.png");
    let c = &s.layers().observation;
    assert!(c.stats.layout > epoch);
    assert!((c.controls.search.unwrap().x - 312.).abs() < 10.);
    assert!(c.controls.open_search.is_none());
}

#[test]
fn detected_panel_drives_enter_once_and_observes_content_on_each_frame() {
    let image = image::open(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/data/lastwar/world/search-wide.png"
    ))
    .unwrap()
    .into_rgb8();
    let w = image.width() as usize;
    let f = Frame::new(&image, w, image.height() as usize, w * 3, 3, Format::Rgb).unwrap();
    let mut layers = Layers::default();
    let mut modules = LastWar::default().assemble().unwrap();
    assert_eq!(modules.scene::<SearchScene>(), Some(LayerId::Search));
    let mut visits = 0;
    let mut contents = 0;
    for i in 1..=4 {
        layers.update(stamp(i).us, lastwar::detect(f).layers);
        automation::publish(&mut modules, &layers, stamp(i), |selection| {
            assert!(matches!(selection.effect, Effect::None));
            match selection.handler {
                "entered" => visits += 1,
                "read_panel" => contents += 1,
                _ => panic!(),
            }
        });
    }
    assert_eq!((visits, contents), (1, 3));
    assert!(layers.observation.search.is_some());
}
