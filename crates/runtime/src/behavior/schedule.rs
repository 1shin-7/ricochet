use super::*;
use std::{cmp::Reverse, collections::BTreeMap};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RegistrationError {
    DuplicateModule,
    DuplicateHandler,
    AmbiguousIntent,
    EmptyName,
    DuplicateScene(&'static str),
    UnregisteredScene {
        module: &'static str,
        handler: &'static str,
    },
    InvalidDependency {
        module: &'static str,
        required: &'static str,
    },
    ExclusiveState {
        module: &'static str,
        handler: &'static str,
    },
}
pub struct Selection<G> {
    pub module: &'static str,
    pub handler: &'static str,
    pub effect: Effect<G>,
}

struct Entry<K, O, G> {
    module: &'static str,
    handler: &'static str,
    trigger: Trigger<K, O, G>,
    page: Option<K>,
    priority: (i32, i32),
    needs_frame: bool,
    slot: usize,
    index: usize,
}
impl<K: Copy + Ord, O, G> Entry<K, O, G> {
    fn eligible(&self, input: &Input<'_, K, O>, interactive: bool) -> bool {
        self.page.is_none_or(|page| {
            input.layers.iter().any(|(p, l)| {
                *p == page
                    && l.presence == Presence::Present
                    && if interactive {
                        l.interaction == Interaction::Available
                    } else {
                        matches!(l.visibility, Visibility::Visible | Visibility::Partial)
                    }
            })
        })
    }
}

struct Module<K, O, G> {
    id: &'static str,
    ty: TypeId,
    requires: Vec<usize>,
    enabled: bool,
    active: bool,
    priority: i32,
    bound: Box<dyn Mounted<K, O, G>>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Usage {
    pub invoked: usize,
    pub missing_frame: usize,
    pub throttled: usize,
}

struct Budget {
    limit: usize,
    usage: Usage,
    stamp: Option<Stamp>,
    reserved: usize,
}
impl Budget {
    fn begin(&mut self, stamp: Stamp) -> bool {
        if let Some(prev) = self.stamp {
            if (stamp.revision, stamp.id) < (prev.revision, prev.id) {
                return false;
            }
            if (stamp.revision, stamp.id) == (prev.revision, prev.id) {
                return prev.us == stamp.us;
            }
        }
        self.stamp = Some(stamp);
        self.usage = Usage::default();
        true
    }
    fn admit(&mut self, requires_frame: bool, frame: bool) -> Result<(), Deferred> {
        if requires_frame && !frame {
            self.usage.missing_frame += 1;
            return Err(Deferred::MissingFrame);
        }
        if self.usage.invoked >= self.limit.saturating_sub(self.reserved) {
            self.usage.throttled += 1;
            return Err(Deferred::Budget);
        }
        self.usage.invoked += 1;
        Ok(())
    }
}

pub(crate) enum Deferred {
    MissingFrame,
    Budget,
}

/// Per-instance deterministic dispatch. Registration order is topological:
/// a dependency must already be mounted, so cycles cannot enter the schedule.
pub struct Schedule<K, O, G> {
    modules: Vec<Module<K, O, G>>,
    scenes: BTreeMap<K, (&'static str, TypeId)>,
    conditions: Vec<Entry<K, O, G>>,
    events: Vec<Entry<K, O, G>>,
    intents: BTreeMap<G, Vec<Entry<K, O, G>>>,
    last: Option<Stamp>,
    budget: Budget,
}
impl<K, O, G> Default for Schedule<K, O, G> {
    fn default() -> Self {
        Self {
            modules: vec![],
            scenes: BTreeMap::new(),
            conditions: vec![],
            events: vec![],
            intents: BTreeMap::new(),
            last: None,
            budget: Budget {
                limit: usize::MAX,
                usage: Usage::default(),
                stamp: None,
                reserved: 0,
            },
        }
    }
}

impl<K: Copy + Ord + 'static, O: 'static, G: Copy + Ord + 'static> Schedule<K, O, G> {
    pub fn register_scene<S: Scene>(&mut self, page: K) -> Result<(), RegistrationError> {
        if S::ID.trim().is_empty() {
            return Err(RegistrationError::EmptyName);
        }
        if self.scenes.contains_key(&page)
            || self
                .scenes
                .values()
                .any(|(name, ty)| *name == S::ID || *ty == TypeId::of::<S>())
        {
            return Err(RegistrationError::DuplicateScene(S::ID));
        }
        self.scenes.insert(page, (S::ID, TypeId::of::<S>()));
        Ok(())
    }
    pub fn scene<S: Scene>(&self) -> Option<K> {
        self.scenes
            .iter()
            .find_map(|(&p, &(_, ty))| (ty == TypeId::of::<S>()).then_some(p))
    }
    pub fn mount<M: GameModule<Page = K, Observation = O, Goal = G>>(
        &mut self,
        module: M,
    ) -> Result<(), RegistrationError> {
        if M::ID.trim().is_empty() {
            return Err(RegistrationError::EmptyName);
        }
        if self.modules.iter().any(|m| m.id == M::ID) {
            return Err(RegistrationError::DuplicateModule);
        }
        let mut requires = vec![];
        for dep in M::requirements() {
            let invalid = RegistrationError::InvalidDependency {
                module: M::ID,
                required: dep.id,
            };
            let slot = self
                .modules
                .iter()
                .position(|m| m.ty == dep.ty && m.id == dep.id)
                .ok_or(invalid)?;
            if requires.contains(&slot) {
                return Err(invalid);
            }
            requires.push(slot);
        }
        let slot = self.modules.len();
        let handlers = M::handlers();
        let mut registrations = Vec::with_capacity(handlers.len());
        for (index, h) in handlers.iter().enumerate() {
            if h.name.trim().is_empty() {
                return Err(RegistrationError::EmptyName);
            }
            if handlers[..index].iter().any(|x| x.name == h.name) {
                return Err(RegistrationError::DuplicateHandler);
            }
            if h.page.is_some_and(|p| !self.scenes.contains_key(&p)) {
                return Err(RegistrationError::UnregisteredScene {
                    module: M::ID,
                    handler: h.name,
                });
            }
            let exclusive = h.access.contains(&Dependency::Write);
            if exclusive
                && h.access
                    .iter()
                    .filter(|a| matches!(a, Dependency::Write | Dependency::Read))
                    .count()
                    != 1
            {
                return Err(RegistrationError::ExclusiveState {
                    module: M::ID,
                    handler: h.name,
                });
            }
            let priority = (h.page_priority, h.priority);
            if let Trigger::Intent(goal) = h.trigger {
                let conflict = |e: &Entry<K, O, G>| {
                    e.priority == priority
                        && e.page == h.page
                        && matches!(e.trigger,Trigger::Intent(key) if key==goal)
                };
                if registrations.iter().any(conflict)
                    || self.intents.get(&goal).is_some_and(|entries| {
                        entries
                            .iter()
                            .any(|e| self.modules[e.slot].priority == M::PRIORITY && conflict(e))
                    })
                {
                    return Err(RegistrationError::AmbiguousIntent);
                }
            }
            registrations.push(Entry {
                module: M::ID,
                handler: h.name,
                trigger: h.trigger,
                page: h.page,
                priority,
                needs_frame: h.access.contains(&Dependency::Frame),
                slot,
                index,
            });
        }
        let active = requires.iter().all(|&i| self.modules[i].active);
        self.modules.push(Module {
            id: M::ID,
            ty: TypeId::of::<M>(),
            requires,
            enabled: true,
            active,
            priority: M::PRIORITY,
            bound: Box::new(Bound {
                data: module,
                handlers,
            }),
        });
        for entry in registrations {
            let list = match entry.trigger {
                Trigger::When(_) => &mut self.conditions,
                Trigger::On(_) => &mut self.events,
                Trigger::Intent(g) => self.intents.entry(g).or_default(),
            };
            list.push(entry);
        }
        self.order();
        Ok(())
    }
    fn order(&mut self) {
        for list in [&mut self.events, &mut self.conditions]
            .into_iter()
            .chain(self.intents.values_mut())
        {
            list.sort_unstable_by_key(|e| {
                (
                    Reverse((
                        matches!(e.trigger, Trigger::Intent(_)) && e.page.is_some(),
                        self.modules[e.slot].priority,
                        e.priority,
                        e.page.is_some(),
                    )),
                    e.slot,
                    e.index,
                )
            });
        }
    }
    pub fn enable(&mut self, name: &str, enabled: bool) -> bool {
        let Some(i) = self.modules.iter().position(|m| m.id == name) else {
            return false;
        };
        self.modules[i].enabled = enabled;
        for k in i..self.modules.len() {
            let module = &self.modules[k];
            self.modules[k].active =
                module.enabled && module.requires.iter().all(|&s| self.modules[s].active);
        }
        true
    }
    /// Reordering is atomic: a priority collision leaves the prior order intact.
    pub fn set_priority(&mut self, name: &str, priority: i32) -> Result<bool, RegistrationError> {
        let Some(i) = self.modules.iter().position(|m| m.id == name) else {
            return Ok(false);
        };
        for entries in self.intents.values() {
            for item in entries.iter().filter(|e| e.slot == i) {
                if entries.iter().any(|e| {
                    e.slot != i
                        && self.modules[e.slot].priority == priority
                        && e.page == item.page
                        && e.priority == item.priority
                }) {
                    return Err(RegistrationError::AmbiguousIntent);
                }
            }
        }
        self.modules[i].priority = priority;
        self.order();
        Ok(true)
    }
    /// Number of handler invocations allowed per accepted frame. Excess event
    /// and observation work is dropped. Intent resolution waits for fresh input.
    pub fn set_budget(&mut self, max_calls: usize) {
        self.budget.limit = max_calls;
    }
    pub(crate) fn reserve_intent(&mut self, active: bool) {
        self.budget.reserved = usize::from(active)
    }
    pub fn usage(&self) -> Usage {
        self.budget.usage
    }

    fn dispatch(
        e: &Entry<K, O, G>,
        modules: &mut [Module<K, O, G>],
        input: &Input<'_, K, O>,
    ) -> Selection<G> {
        Selection {
            module: e.module,
            handler: e.handler,
            effect: modules[e.slot].bound.invoke(e.index, input),
        }
    }
    pub fn observe(&mut self, input: &Input<'_, K, O>, mut emit: impl FnMut(Selection<G>)) {
        if !self.budget.begin(input.stamp) || self.last == Some(input.stamp) {
            return;
        }
        self.last = Some(input.stamp);
        for e in &self.conditions {
            if self.modules[e.slot].active
                && e.eligible(input, false)
                && let Trigger::When(check) = e.trigger
                && check(input.observation)
                && self
                    .budget
                    .admit(e.needs_frame, input.frame.is_some())
                    .is_ok()
            {
                emit(Self::dispatch(e, &mut self.modules, input))
            }
        }
    }
    pub fn publish(
        &mut self,
        event: Signal<K>,
        input: &Input<'_, K, O>,
        mut emit: impl FnMut(Selection<G>),
    ) {
        if !self.budget.begin(input.stamp) {
            return;
        }
        for e in &self.events {
            let active = match event {
                Signal::Enter(k) | Signal::Exit(k) | Signal::Changed(k) => {
                    e.page.is_none_or(|p| p == k)
                }
                _ => e.eligible(input, false),
            };
            if self.modules[e.slot].active
                && active
                && let Trigger::On(check) = e.trigger
                && check(event)
                && self
                    .budget
                    .admit(e.needs_frame, input.frame.is_some())
                    .is_ok()
            {
                emit(Self::dispatch(e, &mut self.modules, input))
            }
        }
    }
    pub fn resolve(&mut self, goal: G, input: &Input<'_, K, O>) -> Option<Selection<G>> {
        self.try_resolve(goal, input).ok().flatten()
    }
    pub(crate) fn try_resolve(
        &mut self,
        goal: G,
        input: &Input<'_, K, O>,
    ) -> Result<Option<Selection<G>>, Deferred> {
        if !self.budget.begin(input.stamp) {
            return Err(Deferred::Budget);
        }
        let Some(entries) = self.intents.get(&goal) else {
            return Ok(None);
        };
        let mut missing = false;
        for e in entries {
            if !self.modules[e.slot].active || !e.eligible(input, true) {
                continue;
            }
            match self.budget.admit(e.needs_frame, input.frame.is_some()) {
                Err(Deferred::MissingFrame) => {
                    missing = true;
                    continue;
                }
                Err(reason) => return Err(reason),
                Ok(()) => (),
            }
            let selection = Self::dispatch(e, &mut self.modules, input);
            if matches!(
                selection.effect,
                Effect::Decision(Decision::Failed(action::Failure::Unsupported))
            ) {
                continue;
            }
            return Ok(Some(selection));
        }
        if missing {
            Err(Deferred::MissingFrame)
        } else {
            Ok(None)
        }
    }
}
