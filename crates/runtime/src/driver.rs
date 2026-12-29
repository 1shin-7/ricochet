//! One owner per instance. This lower-rate driver never holds a frame while waiting
//! for a platform acknowledgement or for the next observation.
use crate::{
    Stamp,
    behavior::{Effect, Input, RegistrationError, Schedule, Selection, Signal, Usage},
    feedback::{Feedback, Receipt, TypedIntent},
    intent::{Decision, Lane, Observation, Report, Transition},
};
use action::{Executor, Failure};
use layout::Mapping;

pub struct Gate<'a> {
    pub mapping: &'a Mapping,
    pub scene: u64,
    pub interactive: bool,
    pub now_us: u64,
}
/// Observations and lifecycle handlers can only enqueue goals. Only intent
/// resolution in the single lane can cause a submission.
pub enum Trace<G> {
    Selected {
        request: Option<u64>,
        goal: Option<G>,
        selection: Selection<G>,
    },
    Enqueued {
        goal: G,
        outcome: Result<u64, Failure>,
    },
    Action(Transition),
}
pub struct Driver<K, O, G, E> {
    schedule: Schedule<K, O, G>,
    lane: Lane<G, E>,
    last: Option<Stamp>,
    accepted: u64,
    timeout_us: u64,
    feedback: Feedback<O>,
}
impl<K: Copy + Ord + 'static, O: 'static, G: Copy + Ord + 'static, E: Executor> Driver<K, O, G, E> {
    pub fn new(schedule: Schedule<K, O, G>, executor: E, capacity: usize, timeout_us: u64) -> Self {
        Self {
            schedule,
            lane: Lane::new(executor, capacity),
            last: None,
            accepted: 0,
            timeout_us,
            feedback: Feedback::new(capacity),
        }
    }
    pub fn executor(&self) -> &E {
        self.lane.executor()
    }
    pub fn request(&mut self, goal: G, deadline_us: u64) -> Result<u64, Failure> {
        self.lane.request(goal, deadline_us)
    }
    pub fn request_typed<I: TypedIntent<G, O>>(
        &mut self,
        intent: I,
        deadline_us: u64,
    ) -> Result<Receipt<I::Output>, Failure> {
        self.feedback
            .subscribe(intent, |goal| self.lane.request(goal, deadline_us))
    }
    pub fn enable(&mut self, name: &str, enabled: bool) -> bool {
        self.schedule.enable(name, enabled)
    }
    pub fn set_budget(&mut self, max_calls: usize) {
        self.schedule.set_budget(max_calls)
    }
    pub fn usage(&self) -> Usage {
        self.schedule.usage()
    }
    pub fn set_priority(&mut self, name: &str, priority: i32) -> Result<bool, RegistrationError> {
        self.schedule.set_priority(name, priority)
    }
    pub fn cancel(&mut self, id: u64) -> Option<Report<G>> {
        let report = self.lane.cancel(id)?;
        self.feedback.deliver(&report, None);
        Some(report)
    }
    /// Timer driven expiry remains available when no frames arrive.
    pub fn expire(&mut self, now_us: u64) -> Vec<Report<G>> {
        let reports = self.lane.expire(now_us);
        for report in &reports {
            self.feedback.deliver(report, None);
        }
        reports
    }
    pub fn transitions(&mut self) -> impl Iterator<Item = Transition> + '_ {
        self.lane.events()
    }
    pub fn disconnect(mut self) -> Vec<Report<G>> {
        let reports = self.lane.disconnect();
        for report in &reports {
            self.feedback.deliver(report, None);
        }
        reports
    }
    pub fn advance(
        &mut self,
        mut input: Input<'_, K, O>,
        signals: impl IntoIterator<Item = Signal<K>>,
        gate: Gate<'_>,
        mut trace: impl FnMut(Trace<G>),
    ) -> Option<Report<G>> {
        let s = input.stamp;
        if s.us > gate.now_us
            || self
                .last
                .is_some_and(|old| (s.revision, s.id) <= (old.revision, old.id) || s.us < old.us)
        {
            return None;
        }
        self.last = Some(s);
        self.accepted += 1;
        input.capabilities = self.lane.executor().capabilities();
        let lane = &mut self.lane;
        self.schedule.reserve_intent(lane.active().is_some());
        let mut emit = |selection: Selection<G>| {
            let effect = selection.effect;
            trace(Trace::Selected {
                request: None,
                goal: None,
                selection,
            });
            if let Effect::Request(goal) = effect {
                let outcome = lane.request(goal, gate.now_us.saturating_add(self.timeout_us));
                trace(Trace::Enqueued { goal, outcome });
            }
        };
        for signal in signals {
            self.schedule.publish(signal, &input, &mut emit)
        }
        self.schedule.observe(&input, &mut emit);
        self.schedule.reserve_intent(false);
        for t in lane.events() {
            trace(Trace::Action(t))
        }
        let request = lane.active();
        let view = Observation {
            observed_us: s.us,
            now: gate.now_us,
            frame: self.accepted,
            scene: gate.scene,
            mapping: gate.mapping,
            interactive: gate.interactive,
        };
        let report = lane.observe(view, |goal| {
            let selection = match self.schedule.try_resolve(goal, &input) {
                Ok(Some(selection)) => selection,
                Ok(None) => return Decision::Failed(Failure::Unsupported),
                Err(_) => return Decision::Wait,
            };
            let effect = selection.effect;
            trace(Trace::Selected {
                request,
                goal: Some(goal),
                selection,
            });
            match effect {
                Effect::Decision(d) => d,
                Effect::None => Decision::Wait,
                Effect::Request(_) => Decision::Failed(Failure::Rejected),
            }
        });
        for t in lane.events() {
            trace(Trace::Action(t))
        }
        if let Some(r) = &report {
            self.feedback.deliver(r, Some(input.observation));
        }
        report
    }
}
