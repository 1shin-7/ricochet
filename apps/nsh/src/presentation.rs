#[cfg(test)]
use crate::render::preview;
use crate::{
    Preview,
    application::Options,
    render::{Traces, compose},
};
use geometry::Trace;
use lastwar::session::Engine;
use ricochet_platform::{MAX_AGE, Mark, Placement, ReadbackStats};
use runtime::Stamp;
use std::{
    sync::{
        Arc, OnceLock,
        atomic::{AtomicU64, Ordering},
    },
    time::Instant,
};

pub struct Layer {
    pub captured: Instant,
    pub placement: Placement,
    pub marks: Vec<Mark>,
    pub empty: &'static str,
    stamp: Stamp,
    projected: Option<Vec<Mark>>,
    pub(crate) timing: Option<Arc<Measurement>>,
}

impl PartialEq for Layer {
    fn eq(&self, other: &Self) -> bool {
        self.captured == other.captured
            && self.stamp == other.stamp
            && self.placement == other.placement
            && self.empty == other.empty
            && self.marks == other.marks
            && self.projected == other.projected
    }
}

pub(crate) struct LiveFrame<'a> {
    pub captured: Instant,
    pub stamp: Stamp,
    pub placement: Placement,
    pub readback: Option<ReadbackStats>,
    pub source: Option<&'a Trace>,
    pub analysis_us: u128,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LostAt {
    Publication,
    BeforeSubmit,
    BeforePaint,
    Expired,
}

pub(crate) enum Feedback {
    Reused {
        age_us: u64,
    },
    Painted {
        age_us: u64,
        delay_us: u64,
        paint_us: u64,
    },
    Hidden {
        reason: &'static str,
        lost: Option<LostAt>,
        age_us: u64,
    },
}

/// A history record retains this small receipt without holding the layer, its
/// vectors or the source pixels. The canvas acknowledges the first paint once.
pub(crate) struct Measurement {
    pub readback: Option<ReadbackStats>,
    pub missed: u64,
    pub discarded: Option<u64>,
    pub projection_us: u64,
    pub marks_us: u64,
    pub published: OnceLock<u64>,
    pub received: OnceLock<u64>,
    pub submitted: OnceLock<u64>,
    pub age_us: u64,
    pub estimated_us: u64,
    pub compensation_us: u64,
    pub feedback: OnceLock<Feedback>,
    started: Instant,
    estimate: Arc<AtomicU64>,
}

fn elapsed(from: Instant, until: Instant) -> u64 {
    until.saturating_duration_since(from).as_micros() as u64
}

#[derive(Default)]
pub(crate) struct Timing {
    previous: Option<Stamp>,
    skipped: Option<u64>,
    estimate: Arc<AtomicU64>,
}
impl Timing {
    pub fn render(&mut self, input: LiveFrame<'_>, engine: &Engine, options: Options) -> Preview {
        self.render_at(input, engine, options, Instant::now())
    }

    fn render_at(
        &mut self,
        input: LiveFrame<'_>,
        engine: &Engine,
        options: Options,
        now: Instant,
    ) -> Preview {
        let LiveFrame {
            captured,
            stamp,
            placement,
            readback,
            source,
            analysis_us,
        } = input;
        let previous = self.previous.replace(stamp);
        let continuing = previous.is_some_and(|old| {
            old.revision == stamp.revision && stamp.id > old.id && stamp.us >= old.us
        });
        let missed = if continuing {
            stamp.id - previous.unwrap().id - 1
        } else {
            if previous.is_some() {
                self.estimate = Arc::default();
            }
            self.skipped = None;
            0
        };
        let discarded = readback.and_then(|r| self.skipped.map(|n| r.skipped.saturating_sub(n)));
        self.skipped = readback.map(|r| r.skipped);
        let estimated_us = self.estimate.load(Ordering::Acquire);
        let age_us = elapsed(captured, now);
        let horizon = age_us.saturating_add(estimated_us);
        let visible = options.lines
            && source.is_some()
            && !(options.hide_when_firing && engine.shot().is_some());
        let projection = if visible && engine.stamp() == Some(stamp) {
            engine.projected_trace(horizon)
        } else {
            None
        };
        let solved = Instant::now();
        let (mut frame, alternate) = compose(
            Default::default(),
            (placement.width, placement.height),
            engine,
            Traces {
                source,
                projected: projection.as_ref(),
            },
            options,
            analysis_us,
            true,
        );
        let marks_us = solved.elapsed().as_micros() as u64;
        let empty = if engine.last.is_some() {
            i18n::no_markers()
        } else {
            i18n::unknown_scene()
        };
        let mut layer = Layer::new(
            captured,
            stamp,
            placement,
            std::mem::take(&mut frame.marks),
            empty,
        );
        layer.projected = alternate;
        layer.timing = Some(Arc::new(Measurement {
            readback,
            age_us,
            estimated_us,
            discarded,
            missed,
            marks_us,
            projection_us: elapsed(now, solved),
            published: OnceLock::new(),
            received: OnceLock::new(),
            submitted: OnceLock::new(),
            compensation_us: if projection.is_some() { horizon } else { 0 },
            started: now,
            estimate: self.estimate.clone(),
            feedback: OnceLock::new(),
        }));
        frame.layer = Some(Arc::new(layer));
        frame
    }
}
impl Layer {
    pub(crate) fn new(
        captured: Instant,
        stamp: Stamp,
        placement: Placement,
        marks: Vec<Mark>,
        empty: &'static str,
    ) -> Self {
        Self {
            captured,
            stamp,
            placement,
            marks,
            empty,
            projected: None,
            timing: None,
        }
    }
    pub fn overlay_marks(&self) -> &[Mark] {
        self.projected.as_deref().unwrap_or(&self.marks)
    }

    /// A matching drawing is reusable only after the canvas actually painted
    /// it. A pending or superseded submission cannot stand in for a new frame.
    pub fn reuse(&self, previous: &Self) -> bool {
        let Some(m) = &self.timing else { return false };
        self.placement == previous.placement
            && self.stamp.revision == previous.stamp.revision
            && previous.captured.elapsed() <= MAX_AGE
            && previous.timing.as_ref().is_some_and(|old| {
                matches!(
                    old.feedback.get(),
                    Some(Feedback::Painted { .. } | Feedback::Reused { .. })
                )
            })
            && self.overlay_marks() == previous.overlay_marks()
            && m.feedback
                .set(Feedback::Reused {
                    age_us: elapsed(self.captured, Instant::now()),
                })
                .is_ok()
    }
    /// Measure the canvas command build, not a GPU scan-out or swap-chain fence.
    pub fn painted(&self, start: Instant, end: Instant) {
        let Some(measurement) = &self.timing else {
            return;
        };
        let age_us = elapsed(self.captured, end);
        let delay_us = elapsed(measurement.started, end);
        let paint_us = elapsed(start, end);
        if measurement
            .feedback
            .set(Feedback::Painted {
                age_us,
                delay_us,
                paint_us,
            })
            .is_ok()
            && end.saturating_duration_since(self.captured) <= MAX_AGE
        {
            // One canvas owns painting. Smoothing suppresses occasional scheduling jitter.
            let previous = measurement.estimate.load(Ordering::Relaxed);
            let next = if previous == 0 {
                delay_us
            } else {
                (3 * previous + delay_us) / 4
            };
            measurement.estimate.store(next, Ordering::Release);
        }
    }
    fn record(&self, stage: impl FnOnce(&Measurement) -> &OnceLock<u64>) {
        if let Some(m) = &self.timing {
            let _ = stage(m).set(elapsed(m.started, Instant::now()));
        }
    }
    pub(crate) fn published(&self) {
        self.record(|m| &m.published);
    }
    pub fn received(&self) {
        self.record(|m| &m.received);
    }
    pub fn submitted(&self) {
        self.record(|m| &m.submitted);
    }

    pub fn superseded(&self) {
        if let Some(m) = &self.timing {
            let stage = if m.submitted.get().is_some() {
                LostAt::BeforePaint
            } else if m.received.get().is_some() {
                LostAt::BeforeSubmit
            } else {
                LostAt::Publication
            };
            self.hide(i18n::replaced_by_a_newer_frame(), Some(stage));
        }
    }
    pub fn hidden(&self, reason: &'static str) {
        self.hide(
            reason,
            (reason == i18n::frame_expired()).then_some(LostAt::Expired),
        );
    }
    fn hide(&self, reason: &'static str, lost: Option<LostAt>) {
        if let Some(m) = &self.timing
            && m.feedback.get().is_none()
        {
            let _ = m.feedback.set(Feedback::Hidden {
                reason,
                lost,
                age_us: elapsed(self.captured, Instant::now()),
            });
        }
    }
    pub fn validate(
        &self,
        now: Instant,
        current: Result<Placement, &'static str>,
    ) -> Result<(), &'static str> {
        if self.overlay_marks().is_empty() {
            return Err(self.empty);
        }
        if current? != self.placement {
            return Err(i18n::waiting_for_a_frame());
        }
        if now.saturating_duration_since(self.captured) > MAX_AGE {
            return Err(i18n::frame_expired());
        }
        Ok(())
    }
}

impl Drop for Layer {
    fn drop(&mut self) {
        self.superseded();
    }
}

#[cfg(test)]
mod recording;

#[cfg(test)]
mod tests {
    use super::*;
    use geometry::V;
    use lastwar::event_ricochet::laboratory::synthetic;
    use std::time::Duration;

    #[test]
    fn projection_without_preview_emits_one_display_list() {
        let mut engine = Engine::default();
        engine.set_advice(false);
        synthetic(10, &mut engine);
        let pose = synthetic(11, &mut engine);
        let opts = Options {
            preview: false,
            walls: true,
            ..Default::default()
        };
        let bounds = Placement {
            left: 0,
            top: 0,
            width: 640,
            height: 1080,
            dpi: 96,
        };
        let at = Instant::now();
        let frame = Timing::default().render_at(
            LiveFrame {
                captured: at,
                stamp: engine.stamp().unwrap(),
                placement: bounds,
                readback: None,
                source: Some(&pose.trace),
                analysis_us: 0,
            },
            &engine,
            opts,
            at + Duration::from_millis(16),
        );
        let layer = frame.layer.unwrap();
        let expected = preview(
            Default::default(),
            (640, 1080),
            &engine,
            engine.projected_trace(16000).as_ref(),
            opts,
            0,
            true,
        );
        assert_eq!(layer.overlay_marks(), expected.marks);
        assert!(std::ptr::eq(layer.overlay_marks(), layer.marks.as_slice()));
    }

    #[test]
    fn moving_layer_uses_projected_trace_and_preview_keeps_source_time() {
        let mut engine = Engine::default();
        engine.set_advice(false);
        synthetic(10, &mut engine);
        let pose = synthetic(11, &mut engine);
        let stamp = engine.stamp().unwrap();
        let options = Options {
            preview: true,
            ..Default::default()
        };
        let mut frame = preview(
            Default::default(),
            (640, 1080),
            &engine,
            Some(&pose.trace),
            options,
            0,
            true,
        );
        let raw = std::mem::take(&mut frame.marks);
        let predicted = engine.projected_trace(16_000).unwrap();
        let expected = preview(
            Default::default(),
            frame.dimensions,
            &engine,
            Some(&predicted),
            options,
            0,
            true,
        )
        .marks;
        assert_ne!(raw, expected);
        let at = Instant::now();
        let bounds = Placement {
            left: 0,
            top: 0,
            width: 640,
            height: 1080,
            dpi: 96,
        };
        let mut timing = Timing::default();
        let ms = Duration::from_millis;
        let frame = timing.render_at(
            LiveFrame {
                captured: at,
                stamp,
                placement: bounds,
                readback: None,
                source: Some(&pose.trace),
                analysis_us: 0,
            },
            &engine,
            options,
            at + ms(16),
        );
        let layer = frame.layer.unwrap();
        assert_eq!(layer.marks, raw);
        assert_eq!(frame.bounces, pose.trace.normals.len());
        assert_eq!(layer.overlay_marks(), expected);
        layer.painted(at + ms(21), at + ms(22));
        layer.painted(at + ms(28), at + ms(31));

        // A later observation spans two missing IDs. Only the first paint
        // contributes its 6 ms delay to the 5 ms age of the next source frame.
        let mut sample = |i, age| {
            let pose = synthetic(i, &mut engine);
            let captured = at + ms(i as u64 * 17);
            let frame = timing.render_at(
                LiveFrame {
                    captured,
                    stamp: engine.stamp().unwrap(),
                    placement: bounds,
                    readback: None,
                    source: Some(&pose.trace),
                    analysis_us: 0,
                },
                &engine,
                options,
                captured + ms(age),
            );
            frame.layer.unwrap()
        };
        let next = sample(14, 5);
        let receipt = next.timing.as_ref().unwrap();
        assert_eq!(
            (
                receipt.missed,
                receipt.estimated_us,
                receipt.compensation_us
            ),
            (2, 6000, 11000)
        );
        let late = sample(15, 91);
        assert_eq!(late.overlay_marks(), late.marks);
        assert_eq!(late.timing.as_ref().unwrap().compensation_us, 0);
        let reset = sample(1, 7);
        assert_eq!(reset.timing.as_ref().unwrap().estimated_us, 0);
    }
    #[test]
    fn delayed_or_displaced_predictions_are_hidden_independently() {
        let now = Instant::now();
        let p = Placement {
            left: -200,
            top: 15,
            width: 720,
            height: 1280,
            dpi: 144,
        };
        let mut layer = Layer::new(
            now,
            Stamp::default(),
            p,
            vec![Mark::Dot(V(80., 25.), 5., 0xffffff)],
            i18n::no_trajectory(),
        );
        assert!(layer.validate(now, Ok(p)).is_ok());
        assert!(layer.validate(now, Err(i18n::waiting_for_focus())).is_err());
        assert!(layer.validate(now, Ok(Placement { left: 0, ..p })).is_err());
        assert!(layer.validate(now, Ok(Placement { dpi: 96, ..p })).is_err());
        assert!(
            layer
                .validate(now + MAX_AGE + Duration::from_millis(1), Ok(p))
                .is_err()
        );
        layer.marks.clear();
        assert!(layer.validate(now, Ok(p)).is_err());
    }
}
