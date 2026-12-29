//! Native progress is the only advancing clock. Seeks have their own short
//! fence because Media Foundation may still report the previous position.
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Transport {
    pub us: u64,
    pub duration: u64,
    pub running: bool,
    pub loaded: bool,
    pub ended: bool,
    pub dragging: bool,
    resume: bool,
    pending: Option<Instant>,
}
fn micros(seconds: f32) -> u64 {
    if seconds.is_finite() && seconds > 0. {
        (seconds as f64 * 1e6).round() as u64
    } else {
        0
    }
}
impl Transport {
    pub fn accepts_annotation(&self, at: u64, same_frame: Option<bool>) -> bool {
        if !self.loaded || self.dragging {
            return false;
        }
        if self.running {
            return self.us.abs_diff(at) <= 65_000;
        }
        // At 90 Hz even an 11 ms difference can mean a different collision.
        same_frame.unwrap_or(self.us.abs_diff(at) <= 5_000)
    }
    pub fn loaded(&mut self, seconds: f32) {
        self.loaded = true;
        self.duration = micros(seconds);
        self.us = self.clamp(self.us);
    }
    pub fn pause(&mut self) {
        self.running = false;
        self.resume = false;
        self.dragging = false;
    }
    pub fn finish(&mut self) {
        self.pause();
        self.pending = None;
        self.ended = true;
        if self.duration > 0 {
            self.us = self.duration;
        }
    }
    fn clamp(self, us: u64) -> u64 {
        if self.duration == 0 {
            us
        } else {
            us.min(self.duration)
        }
    }
    pub fn seek(&mut self, us: u64, now: Instant) {
        self.us = self.clamp(us);
        self.ended = self.duration > 0 && self.us == self.duration;
        self.pending = Some(now);
    }
    pub fn scrub(&mut self, us: u64, commit: bool, now: Instant) {
        if !self.dragging {
            self.resume = self.running;
        }
        self.dragging = !commit;
        self.seek(us, now);
        self.running = commit && self.resume && !self.ended;
    }
    pub fn progress(&mut self, seconds: f32, duration: f32, now: Instant) {
        if !self.running || self.dragging || !seconds.is_finite() || seconds < 0. {
            return;
        }
        let next = micros(seconds);
        if let Some(issued) = self.pending {
            if now.saturating_duration_since(issued) < Duration::from_millis(400)
                && next.abs_diff(self.us) > 150_000
            {
                return;
            }
            self.pending = None;
        } else if next < self.us {
            return;
        }
        if micros(duration) > 0 {
            self.duration = micros(duration)
        }
        self.us = self.clamp(next);
    }
}

#[derive(Default)]
pub(super) struct Follow {
    pub started: bool,
    last: Option<u64>,
    sent_at: Option<Instant>,
}
impl Follow {
    /// Keep one outstanding target and replace it with the most recent
    /// native time on completion. A drag never starts a chain of decoders.
    pub fn sample(&mut self, t: Transport, now: Instant) -> Option<u64> {
        if t.dragging
            || self.sent_at.is_some_and(|sent| {
                now.saturating_duration_since(sent) < Duration::from_millis(900)
            })
        {
            return None;
        }
        if self
            .last
            .is_some_and(|us| us == t.us || t.running && t.us.abs_diff(us) < 32_000)
        {
            return None;
        }
        self.last = Some(t.us);
        self.sent_at = Some(now);
        Some(t.us)
    }
    pub fn received(&mut self) {
        self.sent_at = None;
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn paused_90hz_step_hides_previous_marks_until_the_requested_frame() {
        let mut t = Transport::default();
        t.loaded(1.);
        t.seek(111_111, Instant::now());
        assert!(!t.accepts_annotation(100_000, Some(false)));
        assert!(t.accepts_annotation(111_111, Some(true)));
        assert!(t.accepts_annotation(111_113, None));
        t.running = true;
        assert!(t.accepts_annotation(100_000, Some(false)));
        assert!(!t.accepts_annotation(0, Some(false)));
        t.scrub(100_000, false, Instant::now());
        assert!(!t.accepts_annotation(100_000, Some(true)));
    }
    #[test]
    fn paused_seek_retains_the_requested_position_and_rejects_late_progress() {
        let now = Instant::now();
        let mut t = Transport::default();
        t.loaded(9.);
        t.running = true;
        t.progress(7., 9., now);
        t.scrub(800_000, false, now);
        t.progress(7.03, 9., now);
        assert_eq!(t.us, 800_000);
        assert!(!t.running);
        t.scrub(920_000, true, now);
        assert!(t.running);
        t.progress(7.07, 9., now);
        assert_eq!(t.us, 920_000);
        t.progress(0.95, 9., now);
        assert_eq!(t.us, 950_000);
        t.pause();
        t.scrub(100_000, true, now);
        t.progress(0.99, 9., now);
        assert_eq!(t.us, 100_000);
        assert!(!t.running);
        t.scrub(11_000_000, true, now);
        assert!(t.ended);
        assert_eq!(t.us, 9_000_000);
    }
    #[test]
    fn analysis_cannot_advance_video_or_accumulate_decoder_requests() {
        let at = Instant::now();
        let mut f = Follow::default();
        let mut t = Transport::default();
        t.loaded(60.);
        t.running = true;
        assert_eq!(f.sample(t, at), Some(0));
        t.progress(2., 60., at);
        assert!(f.sample(t, at).is_none());
        t.progress(3., 60., at);
        f.received();
        assert_eq!(f.sample(t, at), Some(3_000_000));
        f.received();
        t.scrub(36_000, false, at);
        assert!(f.sample(t, at).is_none());
        t.scrub(40_000, true, at);
        assert_eq!(f.sample(t, at), Some(40_000));
        t.finish();
        assert_eq!(t.us, 60_000_000);
        assert!(!t.running);
    }
}
