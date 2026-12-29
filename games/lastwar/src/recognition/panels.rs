//! Regional observations share one frame-local provider. The region tree and
//! detector allocations belong to a session and survive ordinary frame changes.
use crate::{
    Kind, Resources,
    asset::*,
    layers::{LayerId, LayerObservation},
    modules::{formation, search, world},
};
use layout::{BOTTOM as BASE, CENTER, CaptureSpace, Layout, Point, Rect, Size, TOP};
use runtime::scene::Evidence;
use vision::{
    Frame, Pixel,
    provider::{Detector, Evidence as Finding, FrameKey, Provider},
};

#[derive(Clone, Copy, Debug, Default)]
pub struct ScanStats {
    pub layout: u64,
    pub frame: u64,
    pub computed: u64,
    pub reused: u64,
}

#[repr(usize)]
#[derive(Clone, Copy)]
pub(crate) enum Color {
    Blue,
    Paper,
    Green,
    Dark,
    Ink,
    Text,
    Tab,
    Highlight,
    Resource,
    Axis,
}
const RULES: [fn(Pixel) -> bool; 10] = [
    blue,
    paper,
    level_bar,
    dark,
    announcement_ink,
    announcement_text,
    tab_active,
    card_highlight,
    resource_text,
    |[r, g, b]| b > 185 && b.saturating_sub(r) > 25 && g > 140,
];

#[derive(Clone, Copy, Default)]
struct Area {
    score: f64,
    center: Option<Point<CaptureSpace>>,
}
struct Density;
impl Detector for Density {
    type Output = Area;
    fn detect(
        &mut self,
        f: Frame<'_>,
        region: Rect,
        params: u64,
        _: &mut Vec<u8>,
    ) -> Finding<Area> {
        let n = (params & 255) as usize;
        let rule = RULES[params as usize >> 8];
        let (mut count, mut sx, mut sy) = (0, 0., 0.);
        for j in 0..n {
            for i in 0..n {
                let (x, y) = region.uv((i as f64 + 0.5) / n as f64, (j as f64 + 0.5) / n as f64);
                if rule(f.sample(x, y)) {
                    count += 1;
                    sx += x;
                    sy += y;
                }
            }
        }
        let score = count as f64 / (n * n) as f64;
        let center = (count > 0).then(|| Point::new(sx / count as f64, sy / count as f64));
        Finding::Found(Area { score, center }, 1.)
    }
}
pub(crate) struct Scan<'a, 'b> {
    pub frame: Frame<'a>,
    key: FrameKey,
    provider: &'b mut Provider<Density>,
}
impl Scan<'_, '_> {
    fn probe(&mut self, rect: Rect, color: Color, n: u8) -> Area {
        let id = ((color as u64) << 8) | u64::from(n);
        match self.provider.query(self.key, self.frame, rect, id) {
            Finding::Found(value, _) => *value,
            _ => Area::default(),
        }
    }
    pub fn score(&mut self, rect: Rect, color: Color, n: u8) -> f64 {
        self.probe(rect, color, n).score
    }
    pub fn density(&mut self, base: Rect, [x, y, w, h]: [f64; 4], color: Color) -> f64 {
        self.score(base.relative(Rect::new(x, y, w, h)), color, 16)
    }
    pub fn button(
        &mut self,
        rect: Rect,
        color: Color,
        threshold: f64,
    ) -> Option<Point<CaptureSpace>> {
        let area = self.probe(rect, color, 16);
        area.center.filter(|_| area.score > threshold)
    }
}

#[derive(Clone, Copy)]
struct Regions {
    sheet: Rect,
    toolbar: Rect,
    event: Rect,
    frame: Rect,
}

pub(super) struct Panels {
    tree: Layout,
    regions: Option<Regions>,
    frame: u64,
    provider: Provider<Density>,
}
impl Default for Panels {
    fn default() -> Self {
        Self {
            tree: Layout::default(),
            regions: None,
            frame: 0,
            provider: Provider::new(Density),
        }
    }
}

impl Panels {
    fn regions(&mut self, client: Rect, resources: &Resources) -> Regions {
        if let Some(r) = self.regions
            && self.tree.nodes[0].bounds == client
        {
            return r;
        }
        let m = &resources.metrics;
        self.tree.reset(client);
        let sheet = self.tree.attach(
            0,
            Size::Bound(
                client.h * m.search_width,
                client.h * m.search_height.min(m.search_width * m.search_ratio),
            ),
            BASE,
        );
        let sheet = self.tree.nodes[sheet].bounds;
        let toolbar = self.tree.attach(0, Size::Fixed(sheet.w, sheet.w), TOP);
        let frame = self.tree.attach(0, Size::Fit(m.event_aspect), CENTER);
        let frame = self.tree.nodes[frame].bounds;
        let event = self.tree.attach(0, Size::Fixed(frame.w, client.h), CENTER);
        let r = Regions {
            sheet,
            toolbar: self.tree.nodes[toolbar].bounds,
            event: self.tree.nodes[event].bounds,
            frame,
        };
        self.regions = Some(r);
        r
    }
    pub(super) fn read(&mut self, f: Frame, client: Rect) -> (Kind, Rect, LayerObservation) {
        let resources = Resources::shared();
        let r = self.regions(client, resources);
        self.frame += 1;
        let key = FrameKey {
            generation: 1,
            frame: self.frame,
            layout: self.tree.revision(),
            resources: resources.revision(),
        };
        let mut sample = LayerObservation::default();
        sample.client = Some(client);
        let hits = self.provider.hits;
        let misses = self.provider.misses;
        let mut scan = Scan {
            frame: f,
            key,
            provider: &mut self.provider,
        };
        let event = world::event(&mut scan, client, r.event, &mut sample);
        let sheet = search::read(&mut scan, r.sheet, event, &mut sample);
        world::read(&mut scan, client, r.toolbar, sheet, event, &mut sample);
        let formation = formation::read(&mut scan, client, &mut sample);
        sample.stats = ScanStats {
            frame: self.frame,
            layout: key.layout,
            computed: self.provider.misses - misses,
            reused: self.provider.hits - hits,
        };
        sample.set(
            LayerId::Ricochet,
            r.frame,
            if sheet || event || formation {
                Evidence::Veto
            } else {
                Evidence::Missing
            },
        );
        let (kind, bounds) = if sheet {
            (Kind::Search, r.sheet)
        } else if event {
            (Kind::Overlay, r.event)
        } else if formation {
            (Kind::Formation, client)
        } else {
            (Kind::Unknown, client)
        };
        (kind, bounds, sample)
    }
}
