//! Owns the concrete per-target session. Generations protect against OS handle reuse.
use std::sync::atomic::{AtomicBool, Ordering};
use std::{collections::BTreeMap, sync::Arc};
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Ord, PartialOrd)]
pub struct InstanceId {
    pub slot: u64,
    pub generation: u64,
}
pub struct Entry<T> {
    pub id: InstanceId,
    pub game: Arc<str>,
    scope: Scope,
    pub session: T,
}
/// A callback may outlive its frame source, but never its registration.
#[derive(Clone)]
pub struct Lease {
    id: InstanceId,
    live: Arc<AtomicBool>,
}
impl Lease {
    pub fn id(&self) -> InstanceId {
        self.id
    }
    pub fn active(&self) -> bool {
        self.live.load(Ordering::Acquire)
    }
}

struct Scope(Lease);
impl Drop for Scope {
    fn drop(&mut self) {
        self.0.live.store(false, Ordering::Release);
    }
}
pub struct Host<T> {
    instances: BTreeMap<u64, Entry<T>>,
    next: u64,
}
impl<T> Default for Host<T> {
    fn default() -> Self {
        Self {
            instances: BTreeMap::new(),
            next: 0,
        }
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostError {
    Occupied,
    Stale,
    Exhausted,
    Initialization,
}
pub struct Item<R> {
    pub id: InstanceId,
    pub result: Result<R, HostError>,
}
impl<T> Host<T> {
    pub fn attach(
        &mut self,
        slot: u64,
        game: impl Into<Arc<str>>,
        create: impl FnOnce(InstanceId) -> T,
    ) -> Result<InstanceId, HostError> {
        self.mount(Some(slot), game, |lease| Some(create(lease.id())))
    }
    /// Native targets supply a stable slot. For opaque handles allocate a fresh
    /// non-reusable slot, including after failed or interrupted construction.
    pub fn mount(
        &mut self,
        slot: Option<u64>,
        game: impl Into<Arc<str>>,
        create: impl FnOnce(Lease) -> Option<T>,
    ) -> Result<InstanceId, HostError> {
        let slot = match slot {
            Some(slot) => slot,
            None => {
                let mut candidate = self.next.checked_add(1).ok_or(HostError::Exhausted)?;
                while self.instances.contains_key(&candidate) {
                    candidate = candidate.checked_add(1).ok_or(HostError::Exhausted)?;
                }
                self.next = candidate - 1;
                candidate
            }
        };
        if self.instances.contains_key(&slot) {
            return Err(HostError::Occupied);
        }
        self.next = self.next.checked_add(1).ok_or(HostError::Exhausted)?;
        let id = InstanceId {
            slot,
            generation: self.next,
        };
        let scope = Scope(Lease {
            id,
            live: Arc::new(AtomicBool::new(true)),
        });
        let session = create(scope.0.clone()).ok_or(HostError::Initialization)?;
        self.instances.insert(
            slot,
            Entry {
                id,
                game: game.into(),
                scope,
                session,
            },
        );
        Ok(id)
    }
    pub fn current(&self, slot: u64) -> Option<InstanceId> {
        self.instances.get(&slot).map(|e| e.id)
    }
    pub fn get(&self, id: InstanceId) -> Result<&T, HostError> {
        self.instances
            .get(&id.slot)
            .filter(|e| e.id == id)
            .map(|e| &e.session)
            .ok_or(HostError::Stale)
    }
    pub fn get_mut(&mut self, id: InstanceId) -> Result<&mut T, HostError> {
        self.instances
            .get_mut(&id.slot)
            .filter(|e| e.id == id)
            .map(|e| &mut e.session)
            .ok_or(HostError::Stale)
    }
    pub fn detach(&mut self, id: InstanceId) -> Result<T, HostError> {
        self.get(id)?;
        let entry = self.instances.remove(&id.slot).unwrap();
        drop(entry.scope);
        Ok(entry.session)
    }
    pub fn entries(&self) -> impl Iterator<Item = &Entry<T>> {
        self.instances.values()
    }
    pub fn select<R>(
        &mut self,
        ids: impl IntoIterator<Item = InstanceId>,
        mut request: impl FnMut(&mut T) -> R,
    ) -> Vec<Item<R>> {
        ids.into_iter()
            .map(|id| Item {
                id,
                result: self.get_mut(id).map(&mut request),
            })
            .collect()
    }
}
