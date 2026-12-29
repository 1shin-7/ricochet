//! A consumer with a separate dependency graph and no access to runtime internals.
use sdk::{
    action::{Simulator, Target},
    prelude::*,
};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Goal {
    Open,
    Count,
}
pub struct Panel {
    pub visible: bool,
    pub hit: Option<Target>,
    pub count: Option<u32>,
}
#[cfg_attr(feature = "macros", derive(Intent))]
#[cfg_attr(feature = "macros", output(u32))]
pub struct Count;
#[cfg(not(feature = "macros"))]
impl Intent for Count {
    type Output = u32;
}
impl TypedIntent<Goal, Panel> for Count {
    fn goal(&self) -> Goal {
        Goal::Count
    }
    fn output(self, observation: &Panel) -> Result<u32, Failure> {
        observation.count.ok_or(Failure::MissingTarget)
    }
}

#[cfg_attr(feature = "macros", intent(Goal::Open))]
fn open(panel: Observed<'_, Panel>) -> Decision<Goal> {
    if panel.visible {
        return Decision::Satisfied;
    }
    panel.hit.map_or(Decision::Wait, |target| {
        Decision::Plan(ActionPlan::activate(target))
    })
}
#[cfg_attr(feature = "macros", intent(Goal::Count))]
fn count(panel: Observed<'_, Panel>) -> Decision<Goal> {
    if panel.visible {
        Decision::Satisfied
    } else {
        Decision::Require(Goal::Open)
    }
}
#[cfg_attr(feature = "macros", on(Signal::Tick))]
fn tick(mut state: Write<'_, u32>) {
    *state += 1
}

#[derive(Default)]
#[cfg_attr(feature = "macros", derive(GameModule))]
#[cfg_attr(feature="macros",module(id="counter",goal=Goal,observation=Panel,handlers(tick,open,count)))]
struct Counter {
    state: u32,
    assets: (),
    config: (),
}
#[cfg(not(feature = "macros"))]
impl GameModule for Counter {
    type Goal = Goal;
    type Page = ();
    type Observation = Panel;
    type State = u32;
    type Assets = ();
    type Config = ();
    const ID: &'static str = "counter";
    fn parts(&mut self) -> (&mut u32, &(), &()) {
        (&mut self.state, &self.assets, &self.config)
    }
    fn handlers() -> Vec<Handler<Self>> {
        vec![
            Handler::<Self>::bind::<(deps::Write,)>(
                "tick",
                Trigger::On(|e| e == Signal::Tick),
                |(state,)| {
                    tick(state);
                    Effect::None
                },
            ),
            Handler::<Self>::bind::<(deps::Observed,)>(
                "open",
                Trigger::Intent(Goal::Open),
                |(p,)| open(p).into(),
            ),
            Handler::<Self>::bind::<(deps::Observed,)>(
                "count",
                Trigger::Intent(Goal::Count),
                |(p,)| count(p).into(),
            ),
        ]
    }
}

pub fn driver() -> Driver<(), Panel, Goal, Simulator> {
    let mut s = Schedule::default();
    s.mount(Counter::default()).unwrap();
    Driver::new(
        s,
        Simulator {
            capabilities: Capabilities {
                pointer: true,
                ..Default::default()
            },
            ..Default::default()
        },
        2,
        500,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use sdk::layout::{Mapping, Point, Rect, Rotation, Viewport};

    fn sample() -> (Mapping, Panel) {
        let mut mapping = Mapping::default();
        let r = Rect::new(0., 0., 64., 64.);
        let layout = mapping
            .bind(Viewport {
                capture: r,
                client: r,
                surface: r,
                input: r,
                rotation: Rotation::None,
                dpi: 96,
            })
            .unwrap();
        (
            mapping,
            Panel {
                visible: false,
                hit: Some(Target {
                    center: Point::new(20., 13.),
                    layout,
                    scene: 1,
                    valid_until: 500,
                    shortcut: None,
                }),
                count: None,
            },
        )
    }
    fn frame(d: &mut Driver<(), Panel, Goal, Simulator>, m: &Mapping, p: &Panel, id: u64) {
        let stamp = Stamp {
            id,
            us: id * 10,
            revision: 1,
        };
        let gate = Gate {
            mapping: m,
            scene: 1,
            interactive: true,
            now_us: stamp.us,
        };
        let input = Input {
            stamp,
            frame: None,
            observation: p,
            layers: &[],
            capabilities: Capabilities::default(),
        };
        d.advance(input, [Signal::Tick], gate, |_| {});
    }

    #[test]
    fn only_fresh_feedback_completes_the_typed_request() {
        let (m, mut p) = sample();
        let mut d = driver();
        let mut a = d.request_typed(Count, 500).unwrap();
        let mut b = d.request_typed(Count, 500).unwrap();
        assert_eq!(a.id(), b.id());
        assert!(matches!(d.request_typed(Count, 500), Err(Failure::Busy)));
        frame(&mut d, &m, &p, 1);
        assert_eq!(d.executor().submitted.len(), 1);
        assert_eq!(a.try_result(), None);
        p.visible = true;
        p.count = Some(41);
        frame(&mut d, &m, &p, 1);
        assert_eq!(a.try_result(), None);
        p.count = Some(73);
        frame(&mut d, &m, &p, 2);
        p.count = Some(99);
        frame(&mut d, &m, &p, 3);
        assert_eq!(a.try_result(), Some(Ok(73)));
        assert_eq!(b.try_result(), Some(Ok(73)));
        assert_eq!(b.try_result(), None);
        assert_eq!(d.executor().submitted.len(), 1);
    }

    #[test]
    fn frame_budget_preserves_the_waiting_dependency() {
        let (m, mut p) = sample();
        let mut d = driver();
        d.set_budget(1);
        let mut ticket = d.request_typed(Count, 500).unwrap();
        frame(&mut d, &m, &p, 1);
        assert!(d.executor().submitted.is_empty());
        assert_eq!(d.usage().invoked, 1);
        assert_eq!(d.usage().throttled, 2);
        frame(&mut d, &m, &p, 2);
        assert_eq!(d.executor().submitted.len(), 1);
        p.visible = true;
        p.count = Some(21);
        frame(&mut d, &m, &p, 3);
        assert_eq!(ticket.try_result(), None);
        frame(&mut d, &m, &p, 4);
        assert_eq!(ticket.try_result(), Some(Ok(21)));
    }

    #[test]
    fn terminal_failures_and_output_validation_reach_receipts() {
        let (mut d, (m, mut p)) = (driver(), sample());
        let mut cancelled = d.request_typed(Count, 200).unwrap();
        d.cancel(cancelled.id());
        assert_eq!(cancelled.try_result(), Some(Err(Failure::Cancelled)));
        let mut timeout = d.request_typed(Count, 100).unwrap();
        d.expire(100);
        assert_eq!(timeout.try_result(), Some(Err(Failure::Expired)));
        p.visible = true;
        let mut incomplete = d.request_typed(Count, 500).unwrap();
        frame(&mut d, &m, &p, 12);
        assert_eq!(incomplete.try_result(), Some(Err(Failure::MissingTarget)));
        p.visible = false;
        let mut pending = d.request_typed(Count, 500).unwrap();
        frame(&mut d, &m, &p, 13);
        d.expire(500);
        assert_eq!(pending.try_result(), Some(Err(Failure::Uncertain)));
        let mut dropped = d.request_typed(Count, 1000).unwrap();
        d.disconnect();
        assert_eq!(dropped.try_result(), Some(Err(Failure::Cancelled)));
    }
}
