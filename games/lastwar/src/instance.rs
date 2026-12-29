//! The frontend owns its I/O. Each game instance owns one predictor and
//! one schedule. Both observe the same stamp, including across replay seeks.
use crate::{
    Kind, Resources,
    automation::{self, LastWar, Modules},
    session::Engine,
    targeting::Policy,
};
use runtime::{Session, Stamp, behavior::Game, host::Lease};

pub const GAME_ID: &str = LastWar::ID;

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Retired,
    Paused,
    Assembly(runtime::behavior::RegistrationError),
}

pub struct Instance {
    lease: Lease,
    live: bool,
    paused: bool,
    engine: Engine,
    modules: Modules,
    published: Option<Stamp>,
    resources: &'static Resources,
}

impl Instance {
    pub fn new(lease: Lease, live: bool) -> Result<Self, Error> {
        if !lease.active() {
            return Err(Error::Retired);
        }
        let resources = Resources::shared();
        let modules = Self::assemble()?;
        let mut engine = Engine::default();
        if live {
            engine.enable_background(lease.id())
        }
        Ok(Self {
            lease,
            live,
            paused: false,
            engine,
            modules,
            published: None,
            resources,
        })
    }

    fn assemble() -> Result<Modules, Error> {
        LastWar::default().assemble().map_err(Error::Assembly)
    }
    pub fn resources(&self) -> &'static Resources {
        self.resources
    }
    pub fn snapshot(&self) -> &Engine {
        &self.engine
    }
    pub fn published(&self) -> Option<Stamp> {
        self.published
    }
    pub fn active(&self) -> bool {
        self.lease.active()
    }
    pub fn pause(&mut self) {
        if !self.paused {
            self.paused = true;
            self.engine.stop_background();
        }
    }
    pub fn resume(&mut self) -> Result<(), Error> {
        if !self.active() {
            return Err(Error::Retired);
        }
        if self.paused {
            self.restart()?;
            if self.live {
                self.engine.enable_background(self.lease.id());
            }
            self.paused = false;
        }
        Ok(())
    }
    pub fn restart(&mut self) -> Result<(), Error> {
        if !self.active() {
            return Err(Error::Retired);
        }
        self.modules = Self::assemble()?;
        self.engine.reset();
        self.published = None;
        Ok(())
    }

    /// Work on the capture thread. No borrowed frame or lock on the host
    /// crosses a diagnostic callback. A detached source cannot publish.
    pub fn evaluate<T>(
        &mut self,
        run: impl FnOnce(&mut Engine) -> T,
        mut selected: impl FnMut(Stamp, &'static str, &'static str),
    ) -> Result<T, Error> {
        if !self.active() {
            return Err(Error::Retired);
        }
        if self.paused {
            return Err(Error::Paused);
        }
        let result = run(&mut self.engine);
        if !self.active() {
            return Err(Error::Retired);
        }
        let Some(stamp) = self.engine.stamp() else {
            return Ok(result);
        };
        if self.published == Some(stamp) {
            return Ok(result);
        }
        if self
            .published
            .is_some_and(|s| s.revision != stamp.revision || s.id > stamp.id || s.us > stamp.us)
        {
            self.modules = Self::assemble()?;
        }
        if self.engine.kind != Kind::Ricochet || !self.engine.layers.events.is_empty() {
            automation::publish(&mut self.modules, &self.engine.layers, stamp, |selection| {
                selected(stamp, selection.module, selection.handler)
            });
        }
        self.published = Some(stamp);
        Ok(result)
    }
}

impl Engine {
    pub fn configure(&mut self, policy: Policy, advice: bool, positions: bool) {
        self.set_policy(policy);
        self.set_advice(advice);
        self.positions = positions && advice;
    }
}
