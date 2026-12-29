//! Frame evidence and confirmed state are distinct. The latter belongs to one session.
use crate::Kind;
pub use crate::{
    modules::search::{SearchContent, SearchTab},
    recognition::ScanStats,
};
use layout::{CaptureSpace, Mapping, Point, Rect, Rotation, Viewport};
use runtime::scene::{Evidence, Interaction, Layer, Resolver, Rule, SceneEvent};

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
#[repr(usize)]
pub enum LayerId {
    World,
    Toolbar,
    Search,
    Announcement,
    Base,
    EventPanel,
    Formation,
    Battlefield,
    Roster,
    Ricochet,
}
use LayerId::*;
pub(crate) const IDS: [LayerId; 10] = [
    World,
    Toolbar,
    Search,
    Announcement,
    Base,
    EventPanel,
    Formation,
    Battlefield,
    Roster,
    Ricochet,
];

#[derive(Clone, Copy, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Region {
    pub bounds: Option<Rect>,
    pub evidence: Evidence,
}
#[derive(Clone, Copy, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Controls {
    pub back: Option<Point<CaptureSpace>>,
    pub open_search: Option<Point<CaptureSpace>>,
    pub search: Option<Point<CaptureSpace>>,
    pub battle: Option<Point<CaptureSpace>>,
}
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct LayerObservation {
    regions: [Region; IDS.len()],
    pub search: Option<SearchContent>,
    pub controls: Controls,
    #[serde(skip)]
    pub stats: ScanStats,
    pub client: Option<Rect>,
}
impl LayerObservation {
    pub fn get(&self, id: LayerId) -> Region {
        self.regions[id as usize]
    }
    pub(crate) fn set(&mut self, id: LayerId, bounds: Rect, evidence: Evidence) {
        self.regions[id as usize] = Region {
            bounds: Some(bounds),
            evidence,
        };
    }
    pub(crate) fn ricochet(panel: Rect) -> Self {
        let mut sample = Self::default();
        sample.set(Ricochet, panel, Evidence::seen(1.));
        sample
    }
}

pub struct Layers {
    resolver: Resolver<LayerId>,
    pub(crate) mapping: Mapping,
    pub(crate) layout: u64,
    pub(crate) revision: u64,
    pub(crate) now: u64,
    pub observation: LayerObservation,
    pub events: Vec<SceneEvent<LayerId>>,
}
impl Default for Layers {
    fn default() -> Self {
        let rules = vec![
            Rule::new(World).exclusive(1),
            Rule::new(Toolbar).parent(World),
            Rule::new(Search).parent(World).blocks(World),
            Rule::new(Announcement)
                .blocks(Toolbar)
                .timing(0, 32_000, 350_000),
            Rule::new(Base).exclusive(1),
            Rule::new(EventPanel)
                .blocks(Base)
                .blocks(World)
                .blocks(Search)
                .blocks(Toolbar),
            Rule::new(Formation).exclusive(1),
            Rule::new(Battlefield).parent(Formation),
            Rule::new(Roster).parent(Formation),
            Rule::new(Ricochet).exclusive(1),
        ];
        Self {
            resolver: Resolver::new(rules).expect("invalid Last War layer graph"),
            mapping: Mapping::default(),
            layout: 0,
            revision: 0,
            now: 0,
            observation: LayerObservation::default(),
            events: Vec::new(),
        }
    }
}
impl Layers {
    pub fn get(&self, id: LayerId) -> &Layer {
        self.resolver.get(id).expect("unregistered layer")
    }
    pub fn reset(&mut self) {
        self.revision += 1;
        self.layout = 0;
        self.now = 0;
        self.resolver.reset();
        self.observation = LayerObservation::default();
        self.events.clear();
    }
    pub fn update(&mut self, now: u64, sample: LayerObservation) {
        if now < self.now {
            self.reset();
        }
        self.now = now;
        let layout = sample
            .client
            .and_then(|capture| {
                self.mapping.bind(Viewport {
                    capture,
                    client: Rect::new(0., 0., capture.w, capture.h),
                    surface: capture,
                    input: capture,
                    rotation: Rotation::None,
                    dpi: 96,
                })
            })
            .unwrap_or(0);
        self.events = self
            .resolver
            .update(now, IDS.map(|id| (id, sample.get(id).evidence)));
        if !self.events.is_empty() || layout != self.layout {
            self.revision += 1;
        }
        self.layout = layout;
        self.observation = sample;
    }
    pub(crate) fn confirmed(&self, kind: Kind) -> Kind {
        let id = match kind {
            Kind::Ricochet => Ricochet,
            Kind::Formation => Formation,
            Kind::Search => Search,
            Kind::Overlay => EventPanel,
            Kind::Unknown => return Kind::Unknown,
        };
        if self.get(id).interaction == Interaction::Available {
            kind
        } else {
            Kind::Unknown
        }
    }
}
