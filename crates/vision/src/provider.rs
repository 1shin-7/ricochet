use crate::{Format, Frame};
use layout::Rect;
use std::{collections::HashMap, sync::Arc};

#[derive(Debug, Clone, PartialEq)]
pub enum Evidence<T> {
    Found(T, f32),
    Missing,
    Deferred,
    Unavailable(String),
}
impl<T> Evidence<T> {
    pub fn score(&self) -> Option<f32> {
        match self {
            Self::Found(_, c) if c.is_finite() => Some(c.clamp(0., 1.)),
            Self::Missing => Some(0.),
            _ => None,
        }
    }
}
#[derive(Debug, Clone)]
pub struct TextRun {
    pub text: String,
    pub bounds: Rect,
    pub confidence: f32,
    pub number: Option<f64>,
}
#[derive(Debug, Clone)]
pub struct TextLine {
    pub line: TextRun,
    pub tokens: Vec<TextRun>,
}
#[derive(Debug, Clone)]
pub struct Object<T> {
    pub class: T,
    pub bounds: Rect,
    pub confidence: f32,
}
pub trait Detector {
    type Output;
    fn detect(
        &mut self,
        frame: Frame<'_>,
        region: Rect,
        params: u64,
        scratch: &mut Vec<u8>,
    ) -> Evidence<Self::Output>;
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameKey {
    pub generation: u64,
    pub frame: u64,
    pub layout: u64,
    pub resources: u64,
}
/// One cache per provider instance. Keys only cover one snapshot, even across seeks.
pub struct Provider<D: Detector> {
    detector: D,
    current: Option<FrameKey>,
    scratch: Vec<u8>,
    results: HashMap<([u64; 4], u64), Evidence<D::Output>>,
    pub hits: u64,
    pub misses: u64,
}
impl<D: Detector> Provider<D> {
    pub fn new(detector: D) -> Self {
        Self {
            detector,
            current: None,
            scratch: vec![],
            results: HashMap::new(),
            hits: 0,
            misses: 0,
        }
    }
    pub fn query(
        &mut self,
        key: FrameKey,
        frame: Frame<'_>,
        roi: Rect,
        params: u64,
    ) -> &Evidence<D::Output> {
        if self.current != Some(key) {
            self.results.clear();
            self.current = Some(key)
        }
        let region = [roi.x, roi.y, roi.w, roi.h].map(f64::to_bits);
        match self.results.entry((region, params)) {
            std::collections::hash_map::Entry::Occupied(o) => {
                self.hits += 1;
                o.into_mut()
            }
            std::collections::hash_map::Entry::Vacant(v) => {
                self.misses += 1;
                v.insert(match roi.intersect(frame.rect()) {
                    Some(r) if roi.w > 0. && roi.h > 0. => {
                        self.detector.detect(frame, r, params, &mut self.scratch)
                    }
                    _ => Evidence::Unavailable("empty ROI".into()),
                })
            }
        }
    }
}
/// Owned RGB crop for background providers that can outlive a capture callback.
#[derive(Clone)]
pub struct Crop {
    pixels: Arc<[u8]>,
    pub left: usize,
    pub top: usize,
    width: usize,
    height: usize,
}
impl Crop {
    pub fn copy(frame: Frame<'_>, roi: Rect) -> Option<Self> {
        let r = roi.intersect(frame.rect())?;
        let (left, top) = (r.x.floor() as usize, r.y.floor() as usize);
        let right = ((r.x + r.w).ceil() as usize).min(frame.width);
        let bottom = ((r.y + r.h).ceil() as usize).min(frame.height);
        if left >= right || top >= bottom {
            return None;
        }
        let mut pixels = Vec::with_capacity((right - left) * (bottom - top) * 3);
        for y in top..bottom {
            for x in left..right {
                pixels.extend(frame.at(x, y));
            }
        }
        Some(Self {
            pixels: pixels.into(),
            left,
            top,
            width: right - left,
            height: bottom - top,
        })
    }
    pub fn frame(&self) -> Frame<'_> {
        Frame::new(
            &self.pixels,
            self.width,
            self.height,
            self.width * 3,
            3,
            Format::Rgb,
        )
        .unwrap()
    }
}
