//! A deterministic driver for inspecting real observations. The only executor
//! is an in-memory simulator and the tape contains no captured pixels.
mod tape;
use crate::{
    Resources,
    automation::{Facts, Goal, LastWar, OpenSearch, signal},
    layers::{IDS, LayerId, LayerObservation, Layers, SearchContent},
    recognition,
};
use layout::Rect;
use sdk::{
    action::{PreparedAction, Simulator, Ticket},
    prelude::*,
    runtime::{
        intent::{Report, Transition},
        jobs::{TaskStamp, Versions},
    },
    vision::provider::Crop,
};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, io};
pub use tape::replay;
use tape::{Command, Tape};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Config {
    pub capabilities: Capabilities,
    pub max_age_us: u64,
    pub budget: u16,
    pub reject_next: Option<Failure>,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            capabilities: Capabilities {
                pointer: true,
                ..Default::default()
            },
            max_age_us: 150_000,
            budget: 24,
            reject_next: None,
        }
    }
}
#[derive(Clone, Default, Debug, Serialize, PartialEq)]
pub struct Outcome {
    pub accepted: Vec<u64>,
    pub discarded: Vec<u64>,
    pub transitions: Vec<Transition>,
    pub actions: Vec<PreparedAction>,
    pub cancelled: Vec<Ticket>,
    pub reports: Vec<Report<Goal>>,
    pub feedback: Vec<(u64, Result<SearchContent, Failure>)>,
    pub layers: Vec<(LayerId, Layer)>,
    pub content: Option<SearchContent>,
}
pub struct Run {
    pub bytes: Vec<u8>,
    pub outcome: Outcome,
}

/// A queue receives an owned RGB crop, never a borrowed platform surface.
pub struct Job {
    instance: InstanceId,
    serial: u64,
    pixels: Crop,
    client: Rect,
}
pub struct Completion {
    instance: InstanceId,
    serial: u64,
    sample: LayerObservation,
}
impl Job {
    pub fn analyze(self) -> Completion {
        Completion {
            instance: self.instance,
            serial: self.serial,
            sample: crate::observe(self.pixels.frame(), self.client).layers,
        }
    }
}
pub struct Simulation {
    id: InstanceId,
    config: Config,
    tape: Tape,
    driver: Driver<LayerId, Facts, Goal, Simulator>,
    receipts: Vec<Receipt<SearchContent>>,
    outcome: Outcome,
    layers: Layers,
    scan: recognition::Scratch,
    client: Option<Rect>,
    versions: Versions,
    pending: BTreeMap<u64, (TaskStamp, bool)>,
    issued: Option<Stamp>,
    serial: u64,
    last: Option<Stamp>,
    clock: u64,
    stopped: bool,
}
impl Simulation {
    pub fn new(id: InstanceId, config: Config) -> Self {
        let sim = Simulator {
            capabilities: config.capabilities,
            reject_next: config.reject_next,
            ..Default::default()
        };
        let mut driver = Driver::new(
            LastWar::default().assemble().expect("invalid module graph"),
            sim,
            8,
            500_000,
        );
        driver.set_budget(config.budget.into());
        let resources = Resources::shared();
        Self {
            id,
            config,
            tape: Tape::new(id, config, resources),
            driver,
            receipts: vec![],
            outcome: Outcome::default(),
            layers: Layers::default(),
            scan: Default::default(),
            client: None,
            versions: Versions {
                config: 1,
                model: resources.revision(),
                layout: 0,
                scene: 1,
            },
            pending: BTreeMap::new(),
            issued: None,
            serial: 0,
            last: None,
            clock: 0,
            stopped: false,
        }
    }
    pub fn layers(&self) -> &Layers {
        &self.layers
    }
    pub fn actions(&self) -> &[PreparedAction] {
        &self.driver.executor().submitted
    }
    pub fn request(&mut self, deadline: u64) -> Result<u64, Failure> {
        self.tape
            .command(self.clock, None, None, &Command::Request(deadline));
        let result = self.driver.request_typed(OpenSearch, deadline).map(|r| {
            let id = r.id();
            self.receipts.push(r);
            id
        });
        self.tape
            .emit("request", self.clock, None, result.ok(), &result);
        result
    }
    pub fn set_budget(&mut self, budget: u16) {
        self.tape
            .command(self.clock, None, None, &Command::Budget(budget));
        if self.config.budget != budget {
            self.config.budget = budget;
            self.driver.set_budget(budget.into());
            self.versions.config += 1;
        }
    }
    fn issue(&mut self, stamp: Stamp, client: Rect) -> u64 {
        self.tape.command(
            stamp.us,
            Some(stamp.id),
            None,
            &Command::Issue(stamp, client),
        );
        self.clock = self.clock.max(stamp.us);
        // An old source callback can arrive before a newer worker finishes.
        // It must not change the current layout or invalidate the newer job.
        let fresh = self
            .issued
            .is_none_or(|s| (s.revision, s.id) < (stamp.revision, stamp.id) && s.us <= stamp.us);
        if fresh {
            self.issued = Some(stamp);
            if self.client != Some(client) {
                self.versions.layout += 1;
                self.client = Some(client);
            }
        }
        self.serial += 1;
        let task = TaskStamp {
            instance: self.id,
            source: stamp,
            depends: self.versions,
            deadline_us: stamp.us.saturating_add(self.config.max_age_us),
        };
        self.pending.insert(self.serial, (task, fresh));
        self.serial
    }
    pub fn submit(&mut self, stamp: Stamp, f: Frame<'_>) -> Job {
        let client = crate::client_area(f);
        Job {
            instance: self.id,
            serial: self.issue(stamp, client),
            pixels: Crop::copy(f, f.rect()).expect("nonempty frame"),
            client,
        }
    }
    pub fn complete(&mut self, observation: Completion, now_us: u64) -> io::Result<()> {
        if self.id != observation.instance {
            return Err(io::Error::other("wrong session generation"));
        }
        self.accept(observation.serial, observation.sample, now_us)
    }
    pub fn sample(&mut self, stamp: Stamp, f: Frame<'_>) -> io::Result<()> {
        let client = crate::client_area(f);
        let serial = self.issue(stamp, client);
        let layers = recognition::observe_cached(f, client, None, &mut self.scan).layers;
        self.accept(serial, layers, stamp.us)
    }
    fn accept(&mut self, serial: u64, sample: LayerObservation, at: u64) -> io::Result<()> {
        let (task, fresh) = self
            .pending
            .remove(&serial)
            .ok_or_else(|| io::Error::other("unknown observation"))?;
        let stamp = task.source;
        self.clock = self.clock.max(at);
        self.tape.command(
            stamp.us,
            Some(stamp.id),
            None,
            &Command::Observe {
                serial,
                at,
                sample: Box::new(sample.clone()),
            },
        );
        let accepted = fresh
            && task.valid(self.id, self.versions, self.clock)
            && stamp.us <= at
            && self.last.is_none_or(|s| {
                (s.revision, s.id) < (stamp.revision, stamp.id) && s.us <= stamp.us
            });
        self.tape.emit(
            "accept",
            self.clock,
            Some(stamp.id),
            None,
            &(serial, accepted),
        );
        if !accepted {
            self.outcome.discarded.push(stamp.id);
            return Ok(());
        }
        self.outcome.accepted.push(stamp.id);
        self.last = Some(stamp);
        self.layers.update(stamp.us, sample);
        self.versions.scene = self.layers.revision + 1;
        let facts = Facts::from_layers(&self.layers);
        let views = IDS.map(|k| (k, *self.layers.get(k)));
        let input = Input {
            stamp,
            frame: None,
            observation: &facts,
            layers: &views,
            capabilities: self.config.capabilities,
        };
        let gate = Gate {
            mapping: &self.layers.mapping,
            scene: self.layers.revision,
            now_us: self.clock,
            interactive: self.layers.layout != 0,
        };
        let signals = self.layers.events.iter().copied().map(signal);
        let report = self.driver.advance(input, signals, gate, |event| {
            if let Trace::Action(t) = event {
                self.outcome.transitions.push(t)
            }
            self.tape.trace(self.clock, stamp.id, event)
        });
        self.finish_step(report);
        Ok(())
    }
    fn finish_step(&mut self, reports: impl IntoIterator<Item = Report<Goal>>) {
        let frame = self.last.map(|s| s.id);
        for t in self.driver.transitions() {
            self.outcome.transitions.push(t);
            self.tape
                .emit("transition", self.clock, frame, Some(t.request()), &t);
        }
        for report in reports {
            self.tape
                .emit("report", self.clock, frame, Some(report.request), &report);
            self.outcome.reports.push(report);
        }
        for action in &self.driver.executor().submitted[self.outcome.actions.len()..] {
            self.tape
                .emit("action", self.clock, frame, Some(action.request), action);
            self.outcome.actions.push(*action);
        }
        self.receipts.retain_mut(|r| {
            let Some(result) = r.try_result() else {
                return true;
            };
            self.tape
                .emit("feedback", self.clock, frame, Some(r.id()), &result);
            self.outcome.feedback.push((r.id(), result));
            false
        });
    }
    pub fn cancel(&mut self, request: u64) {
        self.tape
            .command(self.clock, None, Some(request), &Command::Cancel(request));
        let report = self.driver.cancel(request);
        self.finish_step(report);
    }
    pub fn expire(&mut self, at: u64) {
        self.clock = self.clock.max(at);
        self.tape
            .command(self.clock, None, None, &Command::Expire(at));
        let reports = self.driver.expire(self.clock);
        self.finish_step(reports);
    }
    fn seal(&mut self) {
        self.tape.command(self.clock, None, None, &Command::Stop);
        let ids: Vec<_> = self.receipts.iter().map(Receipt::id).collect();
        for id in ids {
            let report = self.driver.cancel(id);
            self.finish_step(report);
        }
        self.outcome.cancelled = self.driver.executor().cancelled.clone();
        self.outcome.layers = IDS.map(|k| (k, *self.layers.get(k))).into();
        self.outcome.content = self.layers.observation.search;
        self.tape.emit(
            "terminal",
            self.clock,
            self.last.map(|s| s.id),
            None,
            &self.outcome,
        );
        self.stopped = true;
    }
    pub fn finish(mut self) -> io::Result<Run> {
        self.seal();
        Ok(Run {
            bytes: self.tape.encode()?,
            outcome: self.outcome,
        })
    }
}
