//! Completion runs on the observation that closed the root goal. A receipt
//! owns its result; frame and observation references never escape dispatch.
use crate::{behavior::Intent, intent::Report};
use action::Failure;
use std::{
    collections::BTreeMap,
    sync::mpsc::{self, Receiver, TryRecvError},
};

pub trait TypedIntent<G, O>: Intent + Send + 'static {
    fn goal(&self) -> G;
    fn output(self, observation: &O) -> Result<Self::Output, Failure>;
}

#[must_use = "poll the receipt for the confirmed result or keep its ID for cancellation"]
pub struct Receipt<T> {
    id: u64,
    rx: Option<Receiver<Result<T, Failure>>>,
}
impl<T> Receipt<T> {
    pub fn id(&self) -> u64 {
        self.id
    }
    /// Pending and previously consumed receipts return None.
    pub fn try_result(&mut self) -> Option<Result<T, Failure>> {
        let result = match self.rx.as_ref()?.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Err(Failure::Cancelled),
        };
        self.rx = None;
        Some(result)
    }
}

type Listener<O> = Box<dyn FnOnce(Result<&O, Failure>) + Send>;
pub(crate) struct Feedback<O> {
    listeners: BTreeMap<u64, Vec<Listener<O>>>,
    available: usize,
}
impl<O> Feedback<O> {
    pub fn new(capacity: usize) -> Self {
        Self {
            listeners: BTreeMap::new(),
            available: capacity,
        }
    }
    pub fn subscribe<G, I: TypedIntent<G, O>>(
        &mut self,
        intent: I,
        enqueue: impl FnOnce(G) -> Result<u64, Failure>,
    ) -> Result<Receipt<I::Output>, Failure> {
        if self.available == 0 {
            return Err(Failure::Busy);
        }
        let id = enqueue(intent.goal())?;
        let (tx, rx) = mpsc::sync_channel(1);
        self.listeners
            .entry(id)
            .or_default()
            .push(Box::new(move |result| {
                let _ = tx.try_send(result.and_then(|o| intent.output(o)));
            }));
        self.available -= 1;
        Ok(Receipt { id, rx: Some(rx) })
    }
    pub fn deliver<G>(&mut self, report: &Report<G>, observation: Option<&O>) {
        if let Some(subscribers) = self.listeners.remove(&report.request) {
            self.available += subscribers.len();
            let result = report.result.and(observation.ok_or(Failure::Invalidated));
            for subscriber in subscribers {
                subscriber(result);
            }
        }
    }
}
