#![cfg(feature = "macros")]
use sdk::layout::Rect;
use sdk::prelude::*;
use sdk::vision::{
    Format,
    provider::{Crop, Detector, Evidence as Finding, FrameKey, Provider},
};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

#[derive(AssetBundle)]
#[assets(namespace = "test.digits", version = 3)]
struct Colors {
    #[asset("tests/luma.txt")]
    first: Asset,
    #[asset("tests/luma.txt")]
    alias: Asset,
}
#[test]
fn concurrent_preparation_shares_the_result_and_releases_unused_data() {
    let store = Store::default();
    let bundle = Colors::embedded();
    let count = AtomicUsize::new(0);
    let load = |a| {
        store
            .prepare(a, |b| {
                count.fetch_add(1, Ordering::Relaxed);
                Ok(std::str::from_utf8(b)
                    .unwrap()
                    .trim()
                    .parse::<u8>()
                    .unwrap())
            })
            .unwrap()
    };
    let (first, other) = std::thread::scope(|s| {
        let thread = s.spawn(|| load(bundle.first));
        (load(bundle.alias), thread.join().unwrap())
    });
    assert_eq!(*first, 73);
    assert!(Arc::ptr_eq(&first, &other));
    let weak = Arc::downgrade(&other);
    drop(first);
    drop(other);
    store.trim();
    assert!(weak.upgrade().is_none());
    let mut variant = bundle.alias;
    variant.key.variant = 1;
    assert!(!Arc::ptr_eq(&load(bundle.first), &load(variant)));
    assert_eq!(count.load(Ordering::Relaxed), 3);
}
struct Band;
impl Detector for Band {
    type Output = u8;
    fn detect(&mut self, f: Frame<'_>, r: Rect, params: u64, _: &mut Vec<u8>) -> Finding<u8> {
        Finding::Found(f.at(r.x as usize, r.y as usize)[params as usize], 0.95)
    }
}
#[test]
fn crops_survive_callback_and_results_expire_on_reconfiguration() {
    let owned = {
        let pixels = vec![1, 2, 3, 7, 8, 9, 0, 0];
        let frame = Frame::new(&pixels, 2, 1, 8, 3, Format::Rgb).unwrap();
        Crop::copy(frame, Rect::new(1., 0., 2., 1.)).unwrap()
    };
    let mut p = Provider::new(Band);
    let frame = owned.frame();
    let roi = frame.rect();
    let key = FrameKey {
        generation: 2,
        frame: 3,
        layout: 4,
        resources: 5,
    };
    for _ in 0..3 {
        assert_eq!(p.query(key, frame, roi, 1), &Finding::Found(8, 0.95))
    }
    assert_eq!(p.query(key, frame, roi, 2), &Finding::Found(9, 0.95));
    assert_eq!(
        p.query(FrameKey { layout: 6, ..key }, frame, roi, 1),
        &Finding::Found(8, 0.95)
    );
    assert_eq!((p.hits, p.misses), (2, 3));
}

mod nested {
    use super::*;
    #[on(Signal::Started)]
    pub(super) fn initialize(mut state: Write<'_, u32>, config: Config<'_, u32>) {
        *state = *config;
    }
}
#[when(|o|*o)]
fn count(
    mut state: Write<'_, u32>,
    assets: Assets<'_, Arc<u32>>,
    frame: Option<Frame<'_>>,
) -> Request<u32> {
    *state += **assets + frame.is_some() as u32;
    Request(*state)
}
#[intent(4)]
fn observe(value: Read<'_, u32>) -> Decision<u32> {
    if *value >= 4 {
        Decision::Satisfied
    } else {
        Decision::Wait
    }
}
#[derive(GameModule)]
#[module(id="sample",observation=bool,goal=u32,handlers(nested::initialize,count,observe))]
struct Example {
    state: u32,
    config: u32,
    assets: Arc<u32>,
}
#[derive(Game)]
#[game(id = "simple")]
struct Sample {
    sample: Example,
}

struct Manual(Example);
impl GameModule for Manual {
    type State = u32;
    type Assets = Arc<u32>;
    type Config = u32;
    type Page = ();
    type Goal = u32;
    type Observation = bool;
    const ID: &'static str = "manual";
    fn parts(&mut self) -> (&mut u32, &Arc<u32>, &u32) {
        self.0.parts()
    }
    fn handlers() -> Vec<Handler<Self>> {
        vec![
            Handler::<Self>::bind::<(deps::Write, deps::Config)>(
                "initialize",
                Trigger::On(|e| e == Signal::Started),
                |(state, config)| {
                    nested::initialize(state, config);
                    Effect::None
                },
            ),
            Handler::<Self>::bind::<(deps::Write, deps::Assets, deps::OptionalFrame)>(
                "count",
                Trigger::When(|o| *o),
                |(state, assets, frame)| count(state, assets, frame).into(),
            ),
            Handler::<Self>::bind::<(deps::Read,)>("observe", Trigger::Intent(4), |(state,)| {
                observe(state).into()
            }),
        ]
    }
}
fn sample() -> Example {
    Example {
        state: 0,
        config: 2,
        assets: Arc::new(1),
    }
}
#[test]
fn generated_and_handwritten_modules_observe_identical_frames_once() {
    assert_eq!(
        Example::handlers()
            .iter()
            .map(Handler::dependencies)
            .collect::<Vec<_>>(),
        Manual::handlers()
            .iter()
            .map(Handler::dependencies)
            .collect::<Vec<_>>()
    );
    let mut a = Sample { sample: sample() }.assemble().unwrap();
    let mut b = Schedule::default();
    b.mount(Manual(sample())).unwrap();
    assert_eq!(a.mount(sample()), Err(RegistrationError::DuplicateModule));
    assert_eq!(
        a.mount(Manual(sample())),
        Err(RegistrationError::AmbiguousIntent)
    );
    for schedule in [&mut a, &mut b] {
        let mut input = Input {
            stamp: Stamp::default(),
            observation: &true,
            layers: &[],
            capabilities: Capabilities::default(),
            frame: None,
        };
        schedule.publish(Signal::Started, &input, |_| {});
        let mut requests = vec![];
        for (id, accepted) in [(1, true), (1, true), (2, true), (1, false)] {
            input.stamp.id = id;
            schedule.observe(&input, |s| {
                if let Effect::Request(n) = s.effect {
                    requests.push(n)
                }
            });
            if !accepted {
                assert!(
                    schedule.resolve(4, &input).is_none(),
                    "a stale source cannot dispatch a decision"
                );
                continue;
            }
            let effect = schedule.resolve(4, &input).unwrap().effect;
            assert_eq!(
                matches!(effect, Effect::Decision(Decision::Satisfied)),
                requests.len() >= 2
            );
        }
        assert_eq!(requests, [3, 4]);
    }
}
