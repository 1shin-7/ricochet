#![cfg(feature = "macros")]
use sdk::prelude::*;

#[on(Signal::Tick)]
fn inspect(frame: Frame<'_>) -> Request<u8> {
    Request(frame.at(0, 0)[0])
}
#[intent(3, priority = 4)]
fn inspect_goal(_frame: Frame<'_>) -> Decision<u8> {
    Decision::Satisfied
}
#[intent(3)]
fn wait_for_pixels() -> Decision<u8> {
    Decision::Wait
}
#[derive(GameModule, Default)]
#[module(id="camera",goal=u8,handlers(inspect,inspect_goal,wait_for_pixels))]
struct Camera {
    state: (),
    assets: (),
    config: (),
}

#[test]
fn absent_required_frame_does_not_dispatch_or_consume_fallback() {
    let mut schedule = Schedule::default();
    schedule.mount(Camera::default()).unwrap();
    let mut input = Input {
        stamp: Stamp::default(),
        frame: None,
        observation: &(),
        layers: &[],
        capabilities: Capabilities::default(),
    };
    let mut calls = Vec::new();
    schedule.publish(Signal::Tick, &input, |s| calls.push(s.effect));
    assert!(calls.is_empty());
    assert!(matches!(
        schedule.resolve(3, &input).unwrap().effect,
        Effect::Decision(Decision::Wait)
    ));
    input.frame = Some(Frame::new(&[73, 10, 3], 1, 1, 3, 3, sdk::vision::Format::Rgb).unwrap());
    input.stamp.id += 1;
    schedule.publish(Signal::Tick, &input, |s| calls.push(s.effect));
    assert!(matches!(calls.as_slice(), [Effect::Request(73)]));
    assert!(matches!(
        schedule.resolve(3, &input).unwrap().effect,
        Effect::Decision(Decision::Satisfied)
    ));
}

#[derive(Scene)]
#[scene(id = "panel")]
struct Panel;
#[derive(Scene)]
#[scene(id = "panel")]
struct Alias;

#[on(Signal::Tick,page=())]
fn read_panel() -> Request<u8> {
    Request(15)
}
#[intent(3)]
fn confirmed() -> Decision<u8> {
    Decision::Satisfied
}
#[derive(GameModule, Default)]
#[module(id="panel",goal=u8,priority=10,requires(Camera),handlers(read_panel,confirmed))]
struct Reader {
    state: (),
    assets: (),
    config: (),
}
#[derive(Game, Default)]
#[game(id="dashboard",scenes(Panel=()))]
struct Dashboard {
    camera: Camera,
    reader: Reader,
}

fn camera_input(id: u64) -> Input<'static, (), ()> {
    use sdk::runtime::scene::{Interaction, Presence, Visibility};
    Input {
        stamp: Stamp {
            id,
            us: id * 100,
            revision: 1,
        },
        frame: Some(Frame::new(&[33, 44, 55], 1, 1, 3, 3, sdk::vision::Format::Rgb).unwrap()),
        observation: &(),
        layers: &[(
            (),
            Layer {
                presence: Presence::Present,
                visibility: Visibility::Visible,
                interaction: Interaction::Available,
                confidence: 1.,
                revision: 1,
                content: None,
            },
        )],
        capabilities: Capabilities::default(),
    }
}

#[test]
fn assembly_rejects_missing_dependencies_and_pages_without_partial_mounts() {
    let mut schedule = Schedule::default();
    assert!(matches!(
        schedule.mount(Reader::default()),
        Err(RegistrationError::InvalidDependency { .. })
    ));
    schedule.mount(Camera::default()).unwrap();
    assert!(matches!(
        schedule.mount(Reader::default()),
        Err(RegistrationError::UnregisteredScene { .. })
    ));
    assert!(!schedule.enable("panel", true));
    schedule.register_scene::<Panel>(()).unwrap();
    assert!(matches!(
        schedule.register_scene::<Alias>(()),
        Err(RegistrationError::DuplicateScene(_))
    ));
    assert!(schedule.scene::<Alias>().is_none());
    schedule.mount(Reader::default()).unwrap();
    assert!(schedule.enable("panel", true));
}

#[test]
fn priorities_dependencies_and_per_frame_limits_control_real_dispatch() {
    let mut modules = Dashboard::default().assemble().unwrap();
    assert!(modules.scene::<Panel>().is_some());
    let tick = |s: &mut Schedule<(), (), u8>, id| {
        let mut output = Vec::new();
        s.publish(Signal::Tick, &camera_input(id), |sel| {
            if let Effect::Request(n) = sel.effect {
                output.push(n)
            }
        });
        output
    };
    assert_eq!(tick(&mut modules, 1), [15, 33]);
    assert_eq!(
        modules.set_priority("panel", 0),
        Err(RegistrationError::AmbiguousIntent)
    );
    assert_eq!(tick(&mut modules, 2), [15, 33]);
    modules.set_budget(1);
    assert_eq!(tick(&mut modules, 3), [15]);
    assert!(tick(&mut modules, 3).is_empty());
    assert!(tick(&mut modules, 2).is_empty());
    assert_eq!(modules.usage().throttled, 3);
    assert!(modules.set_priority("panel", -1).unwrap());
    assert_eq!(tick(&mut modules, 4), [33]);
    assert!(modules.enable("camera", false));
    assert!(tick(&mut modules, 5).is_empty());
    modules.enable("panel", false);
    modules.enable("camera", true);
    modules.set_budget(2);
    assert_eq!(tick(&mut modules, 6), [33]);
    modules.enable("panel", true);
    assert_eq!(tick(&mut modules, 7), [33, 15]);
}
