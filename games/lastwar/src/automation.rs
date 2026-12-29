//! Typed domain observations are shared by monitoring and offline decisions.
use crate::layers::{LayerId, Layers, SearchContent};
pub use crate::modules::{
    formation::{FormationModule, FormationScene},
    search::{OpenSearch, Search, SearchScene, SearchState},
    world::{EventScene, World, WorldScene},
};
use sdk::{
    action::Target,
    prelude::*,
    runtime::scene::{Interaction, SceneEvent},
};
pub const EXECUTABLE: &str = "LastWar.exe";
pub const MACOS_BUNDLE_ID: &str = "com.lastwar.ios";

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub enum Goal {
    OpenSearch,
    EnterWorld,
    ClosePanel,
}

#[derive(Default, Clone, Copy)]
pub struct Facts {
    pub world: bool,
    pub search: bool,
    pub event: bool,
    pub roster: bool,
    pub content: Option<SearchContent>,
    pub back: Option<Target>,
    pub search_button: Option<Target>,
    pub battle: Option<Target>,
}
impl Facts {
    pub fn from_layers(layers: &Layers) -> Self {
        let available = |key| layers.get(key).interaction == Interaction::Available;
        let bind = |key, point| {
            if !available(key) {
                return None;
            }
            Some(Target {
                center: layers.mapping.client(layers.layout, point)?,
                layout: layers.layout,
                scene: layers.revision,
                valid_until: layers.now.saturating_add(150_000),
                shortcut: None,
            })
        };
        let controls = layers.observation.controls;
        Self {
            world: available(LayerId::World),
            search: available(LayerId::Search),
            event: available(LayerId::EventPanel),
            roster: available(LayerId::Roster),
            content: layers.observation.search,
            back: controls.back.and_then(|p| bind(LayerId::EventPanel, p)),
            search_button: controls.open_search.and_then(|p| bind(LayerId::Toolbar, p)),
            battle: controls.battle.and_then(|p| bind(LayerId::Formation, p)),
        }
    }
}

#[derive(Game, Default)]
#[game(id="lastwar", scenes(WorldScene=LayerId::World,SearchScene=LayerId::Search,EventScene=LayerId::EventPanel,FormationScene=LayerId::Formation))]
pub struct LastWar {
    pub world: World,
    pub search: Search,
    pub formation: FormationModule,
}
pub type Modules = Schedule<LayerId, Facts, Goal>;
pub(crate) fn signal(event: SceneEvent<LayerId>) -> Signal<LayerId> {
    match event {
        SceneEvent::Enter(k) => Signal::Enter(k),
        SceneEvent::Exit(k) => Signal::Exit(k),
        SceneEvent::Changed(k) => Signal::Changed(k),
    }
}
/// Forward confirmed transitions once. The active Ricochet predictor has its own high-rate path.
pub fn publish(
    schedule: &mut Modules,
    layers: &Layers,
    stamp: Stamp,
    mut emit: impl FnMut(Selection<Goal>),
) {
    let facts = Facts::from_layers(layers);
    let views = crate::layers::IDS.map(|key| (key, *layers.get(key)));
    let input = Input {
        stamp,
        frame: None,
        observation: &facts,
        layers: &views,
        capabilities: Capabilities::default(),
    };
    for &event in &layers.events {
        schedule.publish(signal(event), &input, &mut emit);
    }
    schedule.observe(&input, emit);
}
