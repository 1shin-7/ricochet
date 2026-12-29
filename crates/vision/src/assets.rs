//! Resource preparation is per host. Each store has exactly one output type.
//! The digest identifies the source; variant identifies conversion/model settings.
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, OnceLock},
};
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub struct AssetKey {
    pub digest: [u8; 32],
    pub variant: u64,
}
#[derive(Clone, Copy, Debug)]
pub struct Asset {
    pub namespace: &'static str,
    pub name: &'static str,
    pub version: u32,
    pub key: AssetKey,
    pub bytes: &'static [u8],
}
pub trait AssetBundle: Sized {
    fn embedded() -> Self;
}
type Prepared<T> = Arc<OnceLock<Result<Arc<T>, String>>>;
pub struct Store<T>(Mutex<HashMap<(AssetKey, u32), Prepared<T>>>);
impl<T> Default for Store<T> {
    fn default() -> Self {
        Self(Mutex::new(HashMap::new()))
    }
}
impl<T> Store<T> {
    pub fn prepare(
        &self,
        asset: Asset,
        convert: impl FnOnce(&[u8]) -> Result<T, String>,
    ) -> Result<Arc<T>, String> {
        self.prepare_version(asset, asset.version, convert)
    }
    pub fn prepare_version(
        &self,
        asset: Asset,
        expected: u32,
        convert: impl FnOnce(&[u8]) -> Result<T, String>,
    ) -> Result<Arc<T>, String> {
        if expected == 0 || asset.version != expected {
            return Err(format!(
                "{}.{} requires version {expected}, found {}",
                asset.namespace, asset.name, asset.version
            ));
        }
        if <[u8; 32]>::from(Sha256::digest(asset.bytes)) != asset.key.digest {
            return Err(format!(
                "{}.{} invalid asset digest",
                asset.namespace, asset.name
            ));
        }
        let slot = self
            .0
            .lock()
            .unwrap()
            .entry((asset.key, asset.version))
            .or_default()
            .clone();
        slot.get_or_init(|| convert(asset.bytes).map(Arc::new))
            .clone()
    }
    /// Explicitly invalidate after a failed model load or when the game is unloaded.
    pub fn invalidate(&self, key: AssetKey) {
        self.0.lock().unwrap().retain(|(k, _), _| *k != key);
    }
    pub fn trim(&self) {
        self.0.lock().unwrap().retain(|_, v| {
            Arc::strong_count(v) > 1 || matches!(v.get(),Some(Ok(x)) if Arc::strong_count(x)>1)
        });
    }
}
