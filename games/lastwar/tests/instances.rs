use lastwar::{
    instance::{Error, GAME_ID, Instance},
    targeting::Policy,
};
use runtime::{Format, Frame, Session, Stamp, host::Host};
use std::sync::{Arc, Mutex};

#[test]
fn two_sources_share_resources_and_isolate_configuration_across_pause_and_replacement() {
    let mut host = Host::default();
    let create = |lease| Some(Arc::new(Mutex::new(Instance::new(lease, true).unwrap())));
    let a = host.mount(Some(42), GAME_ID, create).unwrap();
    let b = host.mount(None, GAME_ID, create).unwrap();
    let left = host.get(a).unwrap().clone();
    let right = host.get(b).unwrap().clone();
    let pic = image::open(test_data::game().join("event_ricochet/windows/wide.png"))
        .unwrap()
        .into_rgba8();
    let (w, h) = (pic.width() as usize, pic.height() as usize);
    let f = Frame::new(&pic, w, h, w * 4, 4, Format::Rgba).unwrap();
    let client = lastwar::client_area(f);
    std::thread::scope(|scope| {
        for (handle, limit) in [(&left, 2), (&right, 7)] {
            scope.spawn(move || {
                let mut instance = handle.lock().unwrap();
                for id in 1..=5 {
                    let path = instance
                        .evaluate(
                            |engine| {
                                if id == 1 {
                                    engine.configure(
                                        Policy {
                                            limit,
                                            ..Default::default()
                                        },
                                        true,
                                        false,
                                    );
                                }
                                engine.process(
                                    f,
                                    Stamp {
                                        id,
                                        us: id * 33_333,
                                        revision: 1,
                                    },
                                    client,
                                )
                            },
                            |_, _, _| {},
                        )
                        .unwrap();
                    if id == 5 {
                        assert_eq!(path.unwrap().normals.len(), limit);
                    }
                }
            });
        }
    });
    let mut one = left.lock().unwrap();
    let two = right.lock().unwrap();
    assert!(std::ptr::eq(one.resources(), two.resources()));
    one.pause();
    assert_eq!(one.evaluate(|_| (), |_, _, _| {}), Err(Error::Paused));
    one.resume().unwrap();
    assert!(one.snapshot().last.is_none() && one.published().is_none());
    assert!(two.snapshot().last.is_some() && two.published().unwrap().id == 5);
    host.detach(a).unwrap();
    let next = host.mount(Some(42), GAME_ID, create).unwrap();
    assert_eq!(one.resume(), Err(Error::Retired));
    assert_eq!(one.evaluate(|_| (), |_, _, _| {}), Err(Error::Retired));
    assert!(
        host.get(next)
            .unwrap()
            .lock()
            .unwrap()
            .snapshot()
            .last
            .is_none()
    );
}

#[test]
fn retirement_during_analysis_discards_the_in_flight_result() {
    let mut host = Host::default();
    let id = host
        .mount(None, GAME_ID, |lease| {
            Some(Arc::new(Mutex::new(Instance::new(lease, false).unwrap())))
        })
        .unwrap();
    let worker = host.get(id).unwrap().clone();
    let mut ran = false;
    let result = worker.lock().unwrap().evaluate(
        |_| {
            ran = true;
            host.detach(id).unwrap();
            7
        },
        |_, _, _| panic!("retired event"),
    );
    assert!(ran && result == Err(Error::Retired));
}
