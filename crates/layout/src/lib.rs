//! All rectangles are half-open, expressed in client pixels. No implicit OS chrome.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}
impl Rect {
    pub fn new(x: f64, y: f64, w: f64, h: f64) -> Self {
        Self { x, y, w, h }
    }
    pub fn uv(self, u: f64, v: f64) -> (f64, f64) {
        (self.x + self.w * u, self.y + self.h * v)
    }
    pub fn local(self, x: f64, y: f64) -> (f64, f64) {
        ((x - self.x) / self.w, (y - self.y) / self.h)
    }
    pub fn contains(self, x: f64, y: f64) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
    pub fn intersect(self, r: Self) -> Option<Self> {
        let x = self.x.max(r.x);
        let y = self.y.max(r.y);
        let w = (self.x + self.w).min(r.x + r.w) - x;
        let h = (self.y + self.h).min(r.y + r.h) - y;
        (w > 0. && h > 0.).then(|| Self::new(x, y, w, h))
    }
    pub fn relative(self, uv: Self) -> Self {
        let (x, y) = self.uv(uv.x, uv.y);
        Self::new(x, y, self.w * uv.w, self.h * uv.h)
    }
    pub fn cell(self, col: usize, row: usize, cols: usize, rows: usize) -> Option<Self> {
        (col < cols && row < rows).then(|| {
            self.relative(Self::new(
                col as f64 / cols as f64,
                row as f64 / rows as f64,
                1. / cols as f64,
                1. / rows as f64,
            ))
        })
    }
    pub fn place(self, size: Size, anchor: Anchor) -> Self {
        let (w, h) = match size {
            Size::Fit(aspect) => {
                let w = self.w.min(self.h * aspect);
                (w, w / aspect)
            }
            Size::Bound(w, h) => {
                let k = (self.w / w).min(self.h / h).min(1.);
                (w * k, h * k)
            }
            Size::Stretch => (self.w, self.h),
            Size::Fixed(w, h) => (w, h),
        };
        Self::new(
            self.x + (self.w - w) * anchor.0,
            self.y + (self.h - h) * anchor.1,
            w,
            h,
        )
    }
}
pub enum Size {
    Fit(f64),
    Bound(f64, f64),
    Stretch,
    Fixed(f64, f64),
}
pub struct Anchor(pub f64, pub f64);
pub const CENTER: Anchor = Anchor(0.5, 0.5);
pub const BOTTOM: Anchor = Anchor(0.5, 1.);
pub const TOP: Anchor = Anchor(0.5, 0.);

#[derive(Default)]
pub struct Layout {
    pub nodes: Vec<Node>,
    revision: u64,
}
pub struct Node {
    pub bounds: Rect,
    pub visible: Option<Rect>,
}
impl Layout {
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn reset(&mut self, root: Rect) {
        self.revision += 1;
        self.nodes.clear();
        self.nodes.push(Node {
            bounds: root,
            visible: Some(root),
        })
    }
    pub fn attach(&mut self, parent: usize, size: Size, anchor: Anchor) -> usize {
        let p = &self.nodes[parent];
        let bounds = p.bounds.place(size, anchor);
        let visible = p.visible.and_then(|v| v.intersect(bounds));
        let i = self.nodes.len();
        self.nodes.push(Node { bounds, visible });
        i
    }
}
#[test]
fn resize_roundtrip() {
    let mut tree = Layout::default();
    for w in 320..2400 {
        let r = Rect::new(4., 38., w as f64, 1137.);
        tree.reset(r);
        let child = tree.attach(0, Size::Fit(9. / 16.), CENTER);
        let board = tree.nodes[child].visible.unwrap();
        let pos = board.uv(0.27, 0.94);
        let (x, y) = board.local(pos.0, pos.1);
        assert!((x - 0.27).abs() < 1e-9 && (y - 0.94).abs() < 1e-9);
        assert!((board.uv(0.5, 0.5).0 - r.uv(0.5, 0.5).0).abs() < 1e-7);
        let bar = tree.attach(child, Size::Bound(640., 300.), BOTTOM);
        assert!(tree.nodes[bar].bounds.w <= board.w + 1e-6);
    }
}

pub mod mapping;
pub use mapping::*;
