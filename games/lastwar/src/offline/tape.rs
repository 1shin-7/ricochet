//! Only input commands drive the replay. Every resulting decision, ticket,
//! feedback value and terminal layer is compared to its committed record.
use super::*;
use diagnostics::{Envelope, encode_events, replay_events};

#[derive(Serialize, Deserialize)]
pub(super) enum Command {
    Request(u64),
    Budget(u16),
    Issue(Stamp, Rect),
    Observe {
        serial: u64,
        at: u64,
        sample: Box<LayerObservation>,
    },
    Cancel(u64),
    Expire(u64),
    Stop,
}

pub(super) struct Tape {
    id: InstanceId,
    entries: Vec<Envelope>,
}
impl Tape {
    pub fn new(id: InstanceId, config: Config, resources: &Resources) -> Self {
        let mut t = Self {
            id,
            entries: vec![],
        };
        t.emit(
            "setup",
            0,
            None,
            None,
            &(config, resources.version, resources.digest),
        );
        t
    }
    pub fn command(
        &mut self,
        us: u64,
        frame: Option<u64>,
        request: Option<u64>,
        command: &Command,
    ) {
        self.emit("input", us, frame, request, command);
    }
    pub fn emit(
        &mut self,
        kind: &str,
        us: u64,
        frame: Option<u64>,
        request: Option<u64>,
        payload: &impl Serialize,
    ) {
        self.entries.push(Envelope {
            instance: self.id.slot,
            generation: self.id.generation,
            sequence: self.entries.len() as u64 + 1,
            us,
            frame,
            request,
            module: "lastwar".into(),
            kind: kind.into(),
            schema: 1,
            payload: serde_json::to_vec(payload).expect("serializable event data"),
        });
    }
    pub fn trace(&mut self, now: u64, frame: u64, event: Trace<Goal>) {
        match event {
            Trace::Selected {
                request,
                goal,
                selection: s,
            } => {
                let decision = match s.effect {
                    Effect::None => None,
                    Effect::Decision(d) => Some(d),
                    Effect::Request(g) => Some(Decision::Require(g)),
                };
                self.emit(
                    "handler",
                    now,
                    Some(frame),
                    request,
                    &(s.handler, goal, decision),
                );
                self.entries.last_mut().unwrap().module = s.module.to_owned();
            }
            Trace::Enqueued { goal, outcome } => {
                self.emit("enqueue", now, Some(frame), outcome.ok(), &(goal, outcome))
            }
            Trace::Action(t) => self.emit("transition", now, Some(frame), Some(t.request()), &t),
        }
    }
    pub fn encode(&self) -> io::Result<Vec<u8>> {
        encode_events(&self.entries)
    }
}

/// Rehydrate accepted observations without reopening media. Execution uses
/// the expected configuration and the currently embedded resource bundle.
pub fn replay(bytes: &[u8], expected: Config) -> io::Result<Outcome> {
    let mut machine = None;
    let mut seen = 0;
    replay_events(bytes, |clock, e| {
        let now = clock
            .now(e.instance, e.generation)
            .ok_or_else(|| io::Error::other("missing replay clock"))?;
        let run = machine.get_or_insert_with(|| {
            Simulation::new(
                InstanceId {
                    slot: e.instance,
                    generation: e.generation,
                },
                expected,
            )
        });
        if e.kind == "input" {
            if run.stopped || seen != run.tape.entries.len() {
                return Err(io::Error::other(
                    "input before the previous output was committed",
                ));
            }
            match serde_json::from_slice(&e.payload)? {
                Command::Request(until) => {
                    let _ = run.request(until);
                }
                Command::Budget(limit) => run.set_budget(limit),
                Command::Issue(s, r) => {
                    run.issue(s, r);
                }
                Command::Observe { serial, at, sample } => run.accept(serial, *sample, at)?,
                Command::Cancel(id) => run.cancel(id),
                Command::Expire(at) => run.expire(at),
                Command::Stop => run.seal(),
            }
        }
        if run.tape.entries.get(seen) != Some(&e) || run.clock < now {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("divergence at {} ({})", e.sequence, e.kind),
            ));
        }
        seen += 1;
        Ok(())
    })?;
    machine
        .filter(|m| m.stopped && m.tape.entries.len() == seen)
        .map(|m| m.outcome)
        .ok_or_else(|| io::Error::new(io::ErrorKind::UnexpectedEof, "incomplete decision stream"))
}
