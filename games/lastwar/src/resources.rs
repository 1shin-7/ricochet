//! Embedded calibration is checked and decoded before any scene queries.
//! Palette predicates are compiled by the build script and covered by the same digest.
use sdk::prelude::{Asset, AssetBundle, Store};
use serde::Deserialize;
use std::sync::{Arc, OnceLock};

#[derive(AssetBundle)]
#[assets(namespace = "lastwar.ui", version = 1)]
struct Interface {
    #[asset("resources/ui/windows.json")]
    metrics: Asset,
}

#[derive(Deserialize, Debug)]
pub(crate) struct Metrics {
    pub event_aspect: f64,
    pub search_width: f64,
    pub search_ratio: f64,
    pub search_height: f64,
}
#[cfg(test)]
thread_local! {
    static DECODES: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}
fn decode(bytes: &[u8]) -> Result<Metrics, String> {
    #[cfg(test)]
    DECODES.set(DECODES.get() + 1);
    let m: Metrics = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    if ![
        m.event_aspect,
        m.search_width,
        m.search_height,
        m.search_ratio,
    ]
    .iter()
    .all(|n| n.is_finite() && *n > 0.)
    {
        return Err("invalid UI proportions".into());
    }
    Ok(m)
}

#[derive(Debug)]
pub struct Resources {
    pub(crate) metrics: Arc<Metrics>,
    pub digest: [u8; 32],
    pub version: u32,
}
impl Resources {
    fn prepare(store: &Store<Metrics>, source: Asset) -> Result<Self, String> {
        let metrics = store.prepare_version(source, 1, decode)?;
        Ok(Self {
            metrics,
            digest: crate::asset::RESOURCE_DIGEST,
            version: source.version,
        })
    }
    pub fn shared() -> &'static Self {
        static INSTANCE: OnceLock<Resources> = OnceLock::new();
        INSTANCE.get_or_init(|| {
            Self::prepare(&Store::default(), Interface::embedded().metrics)
                .expect("invalid embedded Last War UI calibration")
        })
    }
    pub fn revision(&self) -> u64 {
        u64::from_le_bytes(self.digest[..8].try_into().unwrap()) | 1
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shared_calibration_has_one_conversion_and_rejects_bad_declarations() {
        let store = Store::default();
        let asset = Interface::embedded().metrics;
        let start = DECODES.get();
        let a = Resources::prepare(&store, asset).unwrap();
        let b = Resources::prepare(&store, asset).unwrap();
        assert_eq!(DECODES.get() - start, 1);
        assert!(Arc::ptr_eq(&a.metrics, &b.metrics));
        assert!(
            Resources::prepare(
                &store,
                Asset {
                    version: 2,
                    ..asset
                }
            )
            .is_err()
        );
        assert!(
            Resources::prepare(
                &store,
                Asset {
                    bytes: b"{}",
                    ..asset
                }
            )
            .is_err()
        );
    }
}
