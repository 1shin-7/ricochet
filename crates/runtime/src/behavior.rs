//! Modules own concrete state. Only the cold, heterogeneous dispatch boundary
//! is erased. A handler never retains a reference to its invocation.
use crate::{
    Frame, Stamp,
    intent::Decision,
    scene::{Interaction, Layer, Presence, Visibility},
};
use action::Capabilities;
pub mod deps;
mod schedule;
pub use schedule::*;
use std::{
    any::TypeId,
    ops::{Deref, DerefMut},
};

macro_rules! borrowed {($($t:ident),*)=>{$(
 pub struct $t<'a,T>(pub &'a T);
 impl<T>Deref for $t<'_,T>{type Target=T;fn deref(&self)->&T{self.0}}
)*}}
borrowed!(Read, Assets, Config, Observed);
pub struct Write<'a, T>(pub &'a mut T);
impl<T> Deref for Write<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        self.0
    }
}
impl<T> DerefMut for Write<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        self.0
    }
}
#[derive(Clone, Copy)]
pub struct Clock {
    pub now_us: u64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Signal<K> {
    Started,
    Stopped,
    Enter(K),
    Exit(K),
    Changed(K),
    Tick,
    Error,
}
pub struct Input<'a, K, O> {
    pub stamp: Stamp,
    pub frame: Option<Frame<'a>>,
    pub observation: &'a O,
    pub layers: &'a [(K, Layer)],
    pub capabilities: Capabilities,
}
pub trait GameModule: Sized + Send + 'static {
    type Page: Copy + Ord + Send + 'static;
    type Goal: Copy + Ord + Send + 'static;
    type Observation: 'static;
    type State;
    type Assets;
    type Config;
    const ID: &'static str;
    const PRIORITY: i32 = 0;
    fn requirements() -> Vec<Requirement> {
        Vec::new()
    }
    fn handlers() -> Vec<Handler<Self>>;
    fn parts(&mut self) -> (&mut Self::State, &Self::Assets, &Self::Config);
}
pub type Assembly<T> = Result<
    Schedule<<T as Game>::Page, <T as Game>::Observation, <T as Game>::Goal>,
    RegistrationError,
>;
pub trait Game: Sized {
    type Page: Copy + Ord + Send + 'static;
    type Goal: Copy + Ord + Send + 'static;
    type Observation: 'static;
    const ID: &'static str;
    fn assemble(self) -> Assembly<Self>;
}
pub trait Scene: 'static {
    const ID: &'static str;
}
pub trait Intent {
    type Output: Send + 'static;
}
#[derive(Debug, Clone, Copy)]
pub enum Effect<G> {
    None,
    Request(G),
    Decision(Decision<G>),
}
impl<G> From<()> for Effect<G> {
    fn from(_: ()) -> Self {
        Self::None
    }
}
impl<G> From<Decision<G>> for Effect<G> {
    fn from(v: Decision<G>) -> Self {
        Self::Decision(v)
    }
}
pub struct Request<G>(pub G);
pub trait Reaction<G> {
    fn effect(self) -> Effect<G>;
}
impl<G> Reaction<G> for () {
    fn effect(self) -> Effect<G> {
        Effect::None
    }
}
impl<G> Reaction<G> for Request<G> {
    fn effect(self) -> Effect<G> {
        Effect::Request(self.0)
    }
}
impl<G> From<Request<G>> for Effect<G> {
    fn from(v: Request<G>) -> Self {
        Self::Request(v.0)
    }
}
pub enum Trigger<K, O, G> {
    When(fn(&O) -> bool),
    On(fn(Signal<K>) -> bool),
    Intent(G),
}
impl<K: Copy, O, G: Copy> Copy for Trigger<K, O, G> {}
impl<K: Copy, O, G: Copy> Clone for Trigger<K, O, G> {
    fn clone(&self) -> Self {
        *self
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dependency {
    Read,
    Write,
    Assets,
    Config,
    Observed,
    Stamp,
    Clock,
    Capabilities,
    Frame,
    OptionalFrame,
}

pub struct Requirement {
    id: &'static str,
    ty: TypeId,
}
impl Requirement {
    pub fn of<M: GameModule>() -> Self {
        Self {
            id: M::ID,
            ty: TypeId::of::<M>(),
        }
    }
}

type Callback<M> =
    Box<dyn for<'a> Fn(&mut deps::Context<'a, M>) -> Effect<<M as GameModule>::Goal> + Send>;
pub struct Handler<M: GameModule> {
    name: &'static str,
    trigger: Trigger<M::Page, M::Observation, M::Goal>,
    page: Option<M::Page>,
    page_priority: i32,
    priority: i32,
    access: &'static [Dependency],
    call: Callback<M>,
}

impl<M: GameModule> Handler<M> {
    pub fn bind<D: deps::Bindings<M> + 'static>(
        name: &'static str,
        trigger: Trigger<M::Page, M::Observation, M::Goal>,
        call: for<'a> fn(D::Values<'a>) -> Effect<M::Goal>,
    ) -> Self {
        Self {
            name,
            trigger,
            page: None,
            page_priority: 0,
            priority: 0,
            access: D::ACCESS,
            call: Box::new(move |cx| call(D::bind(cx))),
        }
    }
    pub fn page(mut self, page: M::Page, priority: i32) -> Self {
        self.page = Some(page);
        self.page_priority = priority;
        self
    }
    pub fn priority(mut self, priority: i32) -> Self {
        self.priority = priority;
        self
    }
    pub fn dependencies(&self) -> &'static [Dependency] {
        self.access
    }
}

trait Mounted<K, O, G>: Send {
    fn invoke(&mut self, index: usize, input: &Input<'_, K, O>) -> Effect<G>;
}
struct Bound<M: GameModule> {
    data: M,
    handlers: Vec<Handler<M>>,
}
impl<M: GameModule> Mounted<M::Page, M::Observation, M::Goal> for Bound<M> {
    fn invoke(
        &mut self,
        index: usize,
        input: &Input<'_, M::Page, M::Observation>,
    ) -> Effect<M::Goal> {
        let (state, assets, config) = self.data.parts();
        (self.handlers[index].call)(&mut deps::Context {
            state: Some(state),
            shared: None,
            assets,
            config,
            input,
        })
    }
}
