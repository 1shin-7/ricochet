//! An instance owns one input lane. Planning and feedback use current observations,
//! never the success of submit(). Effects are acknowledged exactly once per ticket.
use action::{Executor, Failure, PreparedAction, Target, Ticket};
use layout::Mapping;
use std::collections::VecDeque;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Retry {
    Never,
    Safe { max_attempts: u16 },
}
#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
pub struct ActionPlan {
    pub target: Target,
    pub feedback_us: u64,
    pub retry: Retry,
}
impl ActionPlan {
    pub fn activate(target: Target) -> Self {
        Self {
            target,
            feedback_us: 2_000_000,
            retry: Retry::Never,
        }
    }
}
#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
pub enum Decision<G> {
    Satisfied,
    Wait,
    Require(G),
    Plan(ActionPlan),
    Failed(Failure),
}
pub struct Observation<'a> {
    pub frame: u64,
    pub observed_us: u64,
    pub now: u64,
    pub scene: u64,
    pub mapping: &'a Mapping,
    pub interactive: bool,
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Report<G> {
    pub request: u64,
    pub goal: G,
    pub attempts: u16,
    pub result: Result<(), Failure>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Transition {
    Requested(u64),
    Submitted(u64, Ticket),
    Confirmed(u64),
    Retry(u64),
    Failed(u64, Failure),
}
impl Transition {
    pub fn request(&self) -> u64 {
        match *self {
            Self::Requested(n)
            | Self::Submitted(n, _)
            | Self::Confirmed(n)
            | Self::Retry(n)
            | Self::Failed(n, _) => n,
        }
    }
}
struct Pending {
    ticket: Ticket,
    source: u64,
    sent: u64,
    deadline: u64,
    retry: Retry,
}
struct Request<G> {
    id: u64,
    goal: G,
    stack: Vec<G>,
    deadline: u64,
    attempts: u16,
    step_attempts: u16,
    pending: Option<Pending>,
}
pub struct Lane<G, E> {
    executor: E,
    queue: VecDeque<Request<G>>,
    next: u64,
    capacity: usize,
    transitions: Vec<Transition>,
    last: Option<(u64, u64)>,
}
impl<G: Copy + Eq, E: Executor> Lane<G, E> {
    pub fn new(executor: E, capacity: usize) -> Self {
        Self {
            executor,
            capacity,
            queue: VecDeque::new(),
            next: 0,
            transitions: vec![],
            last: None,
        }
    }
    pub fn active(&self) -> Option<u64> {
        self.queue.front().map(|r| r.id)
    }
    pub fn executor(&self) -> &E {
        &self.executor
    }
    pub fn events(&mut self) -> impl Iterator<Item = Transition> + '_ {
        self.transitions.drain(..)
    }
    pub fn request(&mut self, goal: G, deadline: u64) -> Result<u64, Failure> {
        if let Some(r) = self.queue.iter().find(|r| r.goal == goal) {
            return Ok(r.id);
        }
        if self.queue.len() >= self.capacity {
            return Err(Failure::Busy);
        }
        self.next = self.next.checked_add(1).ok_or(Failure::Rejected)?;
        self.queue.push_back(Request {
            id: self.next,
            goal,
            stack: vec![goal],
            deadline,
            attempts: 0,
            step_attempts: 0,
            pending: None,
        });
        self.transitions.push(Transition::Requested(self.next));
        Ok(self.next)
    }
    fn finish(&mut self, i: usize, result: Result<(), Failure>) -> Report<G> {
        let r = self.queue.remove(i).unwrap();
        if let Err(reason) = result {
            if let Some(p) = r.pending {
                self.executor.cancel(p.ticket)
            }
            self.transitions.push(Transition::Failed(r.id, reason))
        } else {
            self.transitions.push(Transition::Confirmed(r.id))
        }
        Report {
            request: r.id,
            goal: r.goal,
            attempts: r.attempts,
            result,
        }
    }
    pub fn cancel(&mut self, id: u64) -> Option<Report<G>> {
        let i = self.queue.iter().position(|r| r.id == id)?;
        Some(self.finish(i, Err(Failure::Cancelled)))
    }
    pub fn disconnect(&mut self) -> Vec<Report<G>> {
        let mut reports = vec![];
        while !self.queue.is_empty() {
            reports.push(self.finish(0, Err(Failure::Cancelled)))
        }
        self.last = None;
        reports
    }
    pub fn expire(&mut self, now: u64) -> Vec<Report<G>> {
        let mut out = vec![];
        while let Some(i) = self.queue.iter().position(|r| now >= r.deadline) {
            let reason = if self.queue[i].pending.is_some() {
                Failure::Uncertain
            } else {
                Failure::Expired
            };
            out.push(self.finish(i, Err(reason)));
        }
        out
    }
    /// Called by the observation owner, once per accepted frame. Only one step
    /// can be submitted per frame, even if a dependency chain is already satisfied.
    pub fn observe(
        &mut self,
        view: Observation<'_>,
        mut resolve: impl FnMut(G) -> Decision<G>,
    ) -> Option<Report<G>> {
        if view.observed_us > view.now
            || self
                .last
                .is_some_and(|(id, us)| id >= view.frame || us > view.observed_us)
        {
            return None;
        }
        self.last = Some((view.frame, view.observed_us));
        let r = self.queue.front_mut()?;
        if view.now >= r.deadline {
            let e = if r.pending.is_some() {
                Failure::Uncertain
            } else {
                Failure::Expired
            };
            return Some(self.finish(0, Err(e)));
        }
        if let Some(p) = &r.pending
            && (view.frame <= p.source || view.observed_us <= p.sent)
        {
            return None;
        }
        for _ in 0..32 {
            let goal = *r.stack.last().unwrap();
            let choice = resolve(goal);
            if matches!(choice, Decision::Satisfied) {
                r.pending = None;
                r.stack.pop();
                r.step_attempts = 0;
                if r.stack.is_empty() {
                    return Some(self.finish(0, Ok(())));
                }
                continue;
            }
            if let Some(p) = &r.pending {
                if view.now < p.deadline {
                    return None;
                }
                if !matches!(p.retry,Retry::Safe{max_attempts} if r.step_attempts<max_attempts) {
                    return Some(self.finish(0, Err(Failure::Uncertain)));
                }
                self.executor.cancel(p.ticket);
                r.pending = None;
                self.transitions.push(Transition::Retry(r.id));
            }
            match choice {
                Decision::Satisfied => unreachable!(),
                Decision::Failed(e) => return Some(self.finish(0, Err(e))),
                Decision::Wait => return None,
                Decision::Require(dep) => {
                    if r.stack.len() >= 16 || r.stack.contains(&dep) {
                        return Some(self.finish(0, Err(Failure::Cycle)));
                    }
                    r.stack.push(dep);
                    r.step_attempts = 0;
                }
                Decision::Plan(plan) => {
                    if !view.interactive {
                        return None;
                    }
                    let primitive = match plan.target.resolve(
                        self.executor.capabilities(),
                        view.mapping,
                        view.scene,
                        view.now,
                    ) {
                        Ok(p) => p,
                        Err(e) => return Some(self.finish(0, Err(e))),
                    };
                    let Some(attempt) = r.attempts.checked_add(1) else {
                        return Some(self.finish(0, Err(Failure::Rejected)));
                    };
                    let act = PreparedAction {
                        request: r.id,
                        attempt,
                        primitive,
                        deadline_us: plan.target.valid_until.min(r.deadline),
                    };
                    match self.executor.submit(act) {
                        Err(e) => return Some(self.finish(0, Err(e))),
                        Ok(ticket) => {
                            r.attempts = attempt;
                            r.step_attempts += 1;
                            r.pending = Some(Pending {
                                ticket,
                                source: view.frame,
                                sent: view.now,
                                deadline: view.now.saturating_add(plan.feedback_us),
                                retry: plan.retry,
                            });
                            self.transitions.push(Transition::Submitted(r.id, ticket));
                            return None;
                        }
                    }
                }
            }
        }
        Some(self.finish(0, Err(Failure::Cycle)))
    }
}
