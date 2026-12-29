//! Platform adapters consume resolved UI actions only. No game or process APIs.
use layout::{ClientSpace, InputSpace, Mapping, Point};
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Capabilities {
    pub touch: bool,
    pub pointer: bool,
    pub keyboard: bool,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Key {
    Enter,
    Escape,
    Tab,
    Function(u8),
}
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Primitive {
    Tap(Point<InputSpace>),
    Click(Point<InputSpace>),
    Press(Key),
    Swipe {
        from: Point<InputSpace>,
        to: Point<InputSpace>,
        duration_us: u64,
    },
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Failure {
    Unsupported,
    Invalidated,
    Expired,
    Busy,
    Rejected,
    Uncertain,
    Cancelled,
    Cycle,
    MissingTarget,
}
#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
pub struct Target {
    pub center: Point<ClientSpace>,
    pub layout: u64,
    pub scene: u64,
    pub valid_until: u64,
    pub shortcut: Option<Key>,
}
impl Target {
    pub fn resolve(
        self,
        cap: Capabilities,
        mapping: &Mapping,
        scene: u64,
        now: u64,
    ) -> Result<Primitive, Failure> {
        if now >= self.valid_until {
            return Err(Failure::Expired);
        }
        if scene != self.scene {
            return Err(Failure::Invalidated);
        }
        let p = mapping
            .input(self.layout, self.center)
            .ok_or(Failure::Invalidated)?;
        if cap.keyboard
            && let Some(key) = self.shortcut
        {
            return Ok(Primitive::Press(key));
        }
        if cap.pointer {
            Ok(Primitive::Click(p))
        } else if cap.touch {
            Ok(Primitive::Tap(p))
        } else {
            Err(Failure::Unsupported)
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PreparedAction {
    pub request: u64,
    pub attempt: u16,
    pub primitive: Primitive,
    pub deadline_us: u64,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Ticket(pub u64);
pub trait Executor {
    fn capabilities(&self) -> Capabilities;
    /// A ticket only acknowledges submission. Only a later observation can confirm the goal.
    fn submit(&mut self, action: PreparedAction) -> Result<Ticket, Failure>;
    fn cancel(&mut self, ticket: Ticket);
}
#[derive(Default)]
pub struct Simulator {
    pub capabilities: Capabilities,
    pub submitted: Vec<PreparedAction>,
    pub cancelled: Vec<Ticket>,
    pub reject_next: Option<Failure>,
}
impl Executor for Simulator {
    fn capabilities(&self) -> Capabilities {
        self.capabilities
    }
    fn submit(&mut self, action: PreparedAction) -> Result<Ticket, Failure> {
        if let Some(e) = self.reject_next.take() {
            return Err(e);
        }
        self.submitted.push(action);
        Ok(Ticket(self.submitted.len() as u64))
    }
    fn cancel(&mut self, ticket: Ticket) {
        self.cancelled.push(ticket)
    }
}
