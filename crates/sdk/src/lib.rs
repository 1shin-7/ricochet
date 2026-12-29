//! Embeddable SDK surface.
pub use {action, diagnostics, geometry, layout, runtime, vision};

#[cfg(feature = "macros")]
pub use sdk_macros::*;
pub mod prelude {
    pub use action::{Capabilities, Failure};
    pub use runtime::{
        Frame, Stamp,
        behavior::*,
        driver::{Driver, Gate, Trace},
        feedback::{Receipt, TypedIntent},
        host::{Host, InstanceId},
        intent::{ActionPlan, Decision, Lane},
        scene::{Evidence, Layer, Resolver, Rule},
    };
    #[cfg(feature = "macros")]
    pub use sdk_macros::*;
    pub use vision::assets::{Asset, AssetBundle, Store};
}

#[cfg(feature = "macros")]
#[doc=include_str!("../declarations.md")]
pub mod declarations {}
