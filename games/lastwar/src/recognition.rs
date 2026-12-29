use super::*;
use vision::Pixel;
mod panels;
pub(crate) use panels::Color;
pub(crate) use panels::Scan;
pub use panels::ScanStats;

#[derive(Default)]
pub(crate) struct Scratch {
    pub(crate) event: event_ricochet::detection::Scratch,
    panels: panels::Panels,
}
impl Scratch {
    pub(crate) fn reset_panels(&mut self) {
        self.panels = Default::default();
    }
}

/// File imports may include a caption. Capture hosts pass the client rectangle directly.
pub fn client_area(f: Frame) -> Rect {
    let mut top = 0;
    let caption = |y| {
        (0..18)
            .filter(|i| {
                let [r, g, b] = f.at(f.width * (i + 1) / 20, y);
                r > 210 && g > 210 && b > 210 && r.abs_diff(b) < 26
            })
            .count()
            >= 14
    };
    if f.width >= 100 && f.height >= 150 && caption(3) {
        top = 3;
        while top < 128 && top < f.height / 5 && caption(top) {
            top += 1
        }
        if top < 15 || top == 128 || top == f.height / 5 {
            top = 0
        }
    }
    if top == 0 {
        f.rect()
    } else {
        Rect::new(1., top as _, (f.width - 2) as _, (f.height - top - 1) as _)
    }
}
pub fn detect(f: Frame) -> Observation {
    observe(f, client_area(f))
}
pub(crate) fn pct(f: Frame, r: Rect, b: [f64; 4], color: impl Fn(Pixel) -> bool) -> f64 {
    f.density(r.relative(Rect::new(b[0], b[1], b[2], b[3])), 16, color)
}
pub fn observe(f: Frame, client: Rect) -> Observation {
    observe_cached(f, client, None, &mut Default::default())
}
pub(super) fn observe_cached(
    f: Frame,
    client: Rect,
    cache: Option<&Board>,
    work: &mut Scratch,
) -> Observation {
    if !client.w.is_finite()
        || !client.h.is_finite()
        || client.w < 48.
        || client.h < 64.
        || client.intersect(f.rect()) != Some(client)
    {
        return Observation {
            kind: Kind::Unknown,
            panel: client,
            board: None,
            layers: layers::LayerObservation::default(),
        };
    }
    if let Some((panel, board)) =
        event_ricochet::detection::detect_board(f, client, cache, &mut work.event)
    {
        return Observation {
            kind: Kind::Ricochet,
            panel,
            board: Some(board),
            layers: layers::LayerObservation::ricochet(panel),
        };
    }
    let (kind, panel, layers) = work.panels.read(f, client);
    Observation {
        kind,
        panel,
        layers,
        board: None,
    }
}
