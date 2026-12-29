//! No derive or attribute macros are required to declare the same dependencies.
use sdk::prelude::*;

struct Local<const MODE: u8>(u32);
impl<const MODE: u8> GameModule for Local<MODE> {
    type Page = ();
    type Observation = ();
    type Goal = u32;
    type State = u32;
    type Assets = ();
    type Config = ();
    const ID: &'static str = "local";
    fn handlers() -> Vec<Handler<Self>> {
        let trigger = Trigger::On(|e| e == Signal::Tick);
        let call = match MODE {
            0 => Handler::<Self>::bind::<(deps::Read, deps::Write)>(
                "alias",
                trigger,
                |(a, mut b)| {
                    *b += *a;
                    Effect::None
                },
            ),
            1 => Handler::<Self>::bind::<(deps::Write, deps::Write)>(
                "alias",
                trigger,
                |(mut a, mut b)| {
                    *a += 1;
                    *b += 2;
                    Effect::None
                },
            ),
            _ => Handler::<Self>::bind::<(deps::Read, deps::Read)>(
                "both",
                trigger,
                |(left, right)| Request(*left + *right).into(),
            ),
        };
        vec![
            Handler::<Self>::bind::<(deps::Write,)>(
                "bump",
                Trigger::On(|e| e == Signal::Started),
                |(mut n,)| {
                    *n += 5;
                    Effect::None
                },
            ),
            call,
        ]
    }
    fn parts(&mut self) -> (&mut u32, &(), &()) {
        (&mut self.0, &(), &())
    }
}

#[test]
fn exclusive_borrows_are_rejected_before_publication() {
    let mut s = Schedule::default();
    for result in [s.mount(Local::<0>(1)), s.mount(Local::<1>(2))] {
        assert_eq!(
            result,
            Err(RegistrationError::ExclusiveState {
                module: "local",
                handler: "alias"
            })
        );
    }
    let input = Input {
        stamp: Stamp::default(),
        layers: &[],
        frame: None,
        observation: &(),
        capabilities: Capabilities::default(),
    };
    s.publish(Signal::Started, &input, |_| {
        panic!("partially mounted handler executed")
    });
    s.mount(Local::<2>(7)).unwrap();
    s.publish(Signal::Started, &input, |_| {});
    let mut effects = vec![];
    s.publish(Signal::Tick, &input, |selection| {
        effects.push(selection.effect)
    });
    assert!(matches!(effects.as_slice(), [Effect::Request(24)]));
}
