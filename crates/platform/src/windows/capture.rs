//! Windows Graphics Capture publishes the latest client frame per session.
mod queue;
mod readback;
use super::discovery::{self, DpiScope, checked_bounds, client_bounds, identity_matches};
use crate::{CapturedFrame, FrameSource, MAX_AGE, Placement, ReadbackStats, Target};
use image::RgbaImage;
use queue::Ticket;
use readback::Readback;
use runtime::{Latest, Stamp};
use std::{
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
use windows_capture::{
    capture::{CaptureControl, Context, GraphicsCaptureApiHandler},
    frame::Frame,
    graphics_capture_api::InternalCaptureControl,
    settings::*,
    window::Window,
};
use windows_sys::Win32::{
    Foundation::{HWND, RECT},
    Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute},
    System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency},
    UI::WindowsAndMessaging::*,
};

pub type Error = Box<dyn std::error::Error + Send + Sync>;

// WGC SystemRelativeTime is the compositor's QPC timestamp converted to
// 100 ns ticks. Record callback latency independently of staging and analysis.
fn composition_time(arrived: Instant, timestamp: i64, counter: i64, frequency: i64) -> Instant {
    if timestamp <= 0 || counter <= 0 || frequency <= 0 {
        return arrived;
    }
    let now = i128::from(counter) * 10_000_000 / i128::from(frequency);
    let nanos = (now - i128::from(timestamp)) * 100;
    u64::try_from(nanos)
        .ok()
        .and_then(|n| arrived.checked_sub(Duration::from_nanos(n)))
        .unwrap_or(arrived)
}

// WGC may supply the visible frame, the full window rectangle or only
// the client. Never stretch an old texture to a newly resized window.
fn crop(client: Placement, texture: (u32, u32), frames: &[Placement]) -> Option<(u32, u32)> {
    let mut found = None;
    let mut error = u32::MAX;
    for f in frames {
        let dx = texture.0.abs_diff(f.width);
        let dy = texture.1.abs_diff(f.height);
        if dx > 2 || dy > 2 || dx + dy >= error {
            continue;
        }
        let x = i64::from(client.left) - i64::from(f.left);
        let y = i64::from(client.top) - i64::from(f.top);
        if x < 0
            || y < 0
            || x + i64::from(client.width) > i64::from(texture.0)
            || y + i64::from(client.height) > i64::from(texture.1)
        {
            continue;
        }
        found = Some((x as u32, y as u32));
        error = dx + dy;
    }
    found
}

fn mapping(hwnd: HWND, texture: (u32, u32)) -> Option<(Placement, u32, u32)> {
    let _dpi = DpiScope::enter();
    let client = client_bounds(hwnd)?;
    if client.width.checked_mul(client.height)? > 34_000_000 {
        return None;
    }
    let mut frame = RECT::default();
    let mut window = RECT::default();
    // SAFETY: both queries have correctly sized RECT outputs. Fallback
    // candidates still need to match the actual graphics surface.
    let visible = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS as u32,
            (&mut frame as *mut RECT).cast(),
            size_of::<RECT>() as u32,
        ) >= 0
    };
    let outer = unsafe { GetWindowRect(hwnd, &mut window) != 0 };
    let candidates = [
        visible
            .then(|| checked_bounds(frame, client.dpi))
            .flatten()
            .unwrap_or(client),
        outer
            .then(|| checked_bounds(window, client.dpi))
            .flatten()
            .unwrap_or(client),
        client,
    ];
    let (x, y) = crop(client, texture, &candidates)?;
    Some((client, x, y))
}

#[derive(Default)]
struct Pool(Mutex<Vec<Vec<u8>>>);
impl Pool {
    fn copy<'a>(
        &self,
        w: u32,
        h: u32,
        source: impl Fn(usize) -> Option<&'a [u8]>,
    ) -> Option<RgbaImage> {
        let row = w as usize * 4;
        let h = h as usize;
        if row == 0 || h == 0 {
            return None;
        }
        let mut v = self.0.lock().ok()?.pop().unwrap_or_default();
        v.clear();
        v.reserve(row.checked_mul(h)?);
        for y in 0..h {
            v.extend_from_slice(source(y)?.get(..row)?);
        }
        RgbaImage::from_raw(w, h as u32, v)
    }
}

struct ClientFrame {
    stamp: Stamp,
    bounds: Placement,
    epoch: u64,
    captured: Instant,
    pool: Arc<Pool>,
    readback: ReadbackStats,
    pic: RgbaImage,
}

impl CapturedFrame for ClientFrame {
    fn stamp(&self) -> Stamp {
        self.stamp
    }
    fn readback(&self) -> Option<ReadbackStats> {
        Some(self.readback)
    }
    fn placement(&self) -> Placement {
        self.bounds
    }
    fn captured(&self) -> Instant {
        self.captured
    }
    fn pic(&self) -> &RgbaImage {
        &self.pic
    }
    fn take_pixels(&mut self) -> RgbaImage {
        std::mem::take(&mut self.pic)
    }
}
impl Drop for ClientFrame {
    fn drop(&mut self) {
        if !self.pic.is_empty()
            && let Ok(mut pool) = self.pool.0.lock()
            && pool.len() < 2
        {
            pool.push(std::mem::take(&mut self.pic).into_raw())
        }
    }
}

type Waker = Arc<dyn Fn() + Send + Sync>;

#[derive(Default)]
struct Notifications {
    waker: Option<Waker>,
    pending: bool,
}

struct Stream {
    hwnd: usize,
    pid: u32,
    latest: Latest<ClientFrame>,
    // Odd epochs are paused. A callback started before pause can never
    // republish its old contents into the resumed session.
    epoch: AtomicU64,
    revision: AtomicU64,
    pool: Arc<Pool>,
    notifications: Mutex<Notifications>,
    terminal: OnceLock<Option<String>>,
}

impl Stream {
    fn new(hwnd: usize, pid: u32) -> Self {
        Self {
            hwnd,
            pid,
            latest: Latest::default(),
            epoch: AtomicU64::new(0),
            revision: AtomicU64::new(0),
            pool: Arc::new(Pool::default()),
            notifications: Mutex::default(),
            terminal: OnceLock::new(),
        }
    }
    fn publish(&self, item: ClientFrame) {
        if self.current(item.epoch, item.stamp, item.captured)
            && self.latest.publish(item.stamp, Some(item))
        {
            self.notify();
        }
    }
    fn current(&self, epoch: u64, stamp: Stamp, captured: Instant) -> bool {
        self.terminal.get().is_none()
            && epoch == self.epoch.load(Ordering::Acquire)
            && stamp.revision == self.revision.load(Ordering::Acquire)
            && captured.elapsed() <= MAX_AGE
    }
    fn notify(&self) {
        let waker = {
            let mut state = self.notifications.lock().unwrap();
            state.pending = state.waker.is_none();
            state.waker.clone()
        };
        if let Some(wake) = waker {
            wake()
        }
    }
    fn register(&self, waker: Waker) {
        let pending = {
            let mut state = self.notifications.lock().unwrap();
            state.waker = Some(waker.clone());
            std::mem::take(&mut state.pending)
        };
        if pending {
            waker()
        }
    }
    fn finish(&self, error: Option<String>) {
        if self.terminal.set(error).is_ok() {
            self.pause();
            self.notify();
        }
    }
    fn hwnd(&self) -> HWND {
        self.hwnd as HWND
    }
    fn pause(&self) {
        self.epoch.fetch_or(1, Ordering::AcqRel);
        self.latest.take();
    }
    fn take(&self) -> Option<ClientFrame> {
        if self.terminal.get().is_some() {
            return None;
        }
        self.resume();
        self.latest.take().filter(|frame| {
            self.current(frame.epoch, frame.stamp, frame.captured)
                && Arc::ptr_eq(&frame.pool, &self.pool)
        })
    }
    fn resume(&self) -> u64 {
        let epoch = self.epoch.load(Ordering::Acquire);
        if epoch & 1 == 1 {
            self.epoch.fetch_add(1, Ordering::AcqRel) + 1
        } else {
            epoch
        }
    }
}

pub(crate) struct Live {
    stream: Arc<Stream>,
    control: Option<CaptureControl<Handler, Error>>,
}
struct Handler {
    stream: Arc<Stream>,
    staging: Readback,
    frequency: i64,
    base: Option<i64>,
    id: u64,
    revision: u64,
    layout: Option<(u32, u32, u32, u32, u32, u64)>,
}

impl GraphicsCaptureApiHandler for Handler {
    type Flags = Arc<Stream>;
    type Error = Error;
    fn new(ctx: Context<Self::Flags>) -> Result<Self, Self::Error> {
        let mut frequency = 0;
        // SAFETY: the output points to a live i64. A failed query leaves
        // calibration disabled, preserving the callback timestamp.
        if unsafe { QueryPerformanceFrequency(&mut frequency) } == 0 {
            frequency = 0;
        }
        Ok(Self {
            frequency,
            staging: Readback::new(ctx.device, ctx.device_context, ctx.flags.clone())?,
            stream: ctx.flags,
            base: None,
            id: 0,
            revision: 0,
            layout: None,
        })
    }
    fn on_frame_arrived(
        &mut self,
        frame: &mut Frame,
        control: InternalCaptureControl,
    ) -> Result<(), Self::Error> {
        if self.stream.terminal.get().is_some() {
            control.stop();
            return Ok(());
        }
        let arrived = Instant::now();
        let mut counter = 0;
        // SAFETY: the output is valid for the duration of this call.
        if unsafe { QueryPerformanceCounter(&mut counter) } == 0 {
            counter = 0;
        }
        let epoch = self.stream.epoch.load(Ordering::Acquire);
        if epoch & 1 != 0 {
            return Ok(());
        }
        let hwnd = self.stream.hwnd();
        if !identity_matches(hwnd, self.stream.pid) {
            self.stream.finish(None);
            control.stop();
            return Ok(());
        }
        if unsafe { IsIconic(hwnd) != 0 || IsWindowVisible(hwnd) == 0 } || discovery::cloaked(hwnd)
        {
            return Ok(());
        }
        let Some((bounds, x, y)) = mapping(hwnd, (frame.width(), frame.height())) else {
            return Ok(());
        };
        let (w, h) = (bounds.width, bounds.height);
        let key = (w, h, bounds.dpi, x, y, epoch);
        if self.layout != Some(key) {
            self.revision += 1;
            self.stream.revision.store(self.revision, Ordering::Release);
            self.layout = Some(key);
        }
        self.id += 1;
        let pts = frame.timestamp().Duration;
        let captured = composition_time(arrived, pts, counter, self.frequency);
        let stamp = Stamp {
            id: self.id,
            us: (pts.saturating_sub(*self.base.get_or_insert(pts)).max(0) / 10) as u64,
            revision: self.revision,
        };
        self.staging
            .submit(
                frame,
                (x, y),
                Ticket {
                    stamp,
                    bounds,
                    epoch,
                    arrived,
                    captured,
                },
            )
            .inspect_err(|error| {
                self.stream
                    .finish(Some(i18n::capture_read_failed(error)))
            })
    }
    fn on_closed(&mut self) -> Result<(), Self::Error> {
        self.stream.finish(None);
        Ok(())
    }
}

impl Live {
    pub fn open_target(target: &Target, exe: &str) -> Result<Self, Error> {
        Self::attach(discovery::locate(target, exe)?, target.pid)
    }
    fn attach(window: Window, pid: u32) -> Result<Self, Error> {
        let hwnd = window.as_raw_hwnd();
        if !identity_matches(hwnd, pid) {
            return Err(i18n::invalid_window().into());
        }
        let stream = Arc::new(Stream::new(hwnd as usize, pid));
        let settings = Settings::new(
            window,
            CursorCaptureSettings::WithoutCursor,
            DrawBorderSettings::Default,
            SecondaryWindowSettings::Default,
            MinimumUpdateIntervalSettings::Default,
            DirtyRegionSettings::Default,
            ColorFormat::Rgba8,
            stream.clone(),
        );
        let control = Handler::start_free_threaded(settings)?;
        Ok(Self {
            stream,
            control: Some(control),
        })
    }
}
impl FrameSource for Live {
    fn set_waker(&mut self, waker: Waker) -> bool {
        self.stream.register(waker);
        true
    }
    fn latest(&self) -> Option<Box<dyn CapturedFrame>> {
        self.stream
            .take()
            .map(|frame| Box::new(frame) as Box<dyn CapturedFrame>)
    }
    fn pause(&self) {
        self.stream.pause();
    }
    fn closed(&self) -> bool {
        self.stream.terminal.get().is_some()
            || !identity_matches(self.stream.hwnd(), self.stream.pid)
            || self.control.as_ref().is_none_or(|x| x.is_finished())
    }
    fn failure(&self) -> Option<String> {
        self.stream.terminal.get().cloned().flatten()
    }
}
impl Drop for Live {
    fn drop(&mut self) {
        self.pause();
        if let Some(ctrl) = self.control.take() {
            let _ = if ctrl.is_finished() {
                ctrl.wait()
            } else {
                ctrl.stop()
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn composition_instant_normalizes_nonstandard_qpc_frequency_and_clock_skew() {
        let now = Instant::now();
        let ticks = 39_875_000;
        let captured = composition_time(now, ticks, 96_000_000, 24_000_000);
        assert_eq!(now.duration_since(captured), Duration::from_micros(12_500));
        assert_eq!(
            composition_time(now, 40_100_000, 96_000_000, 24_000_000),
            now
        );
        assert_eq!(composition_time(now, ticks, 96_000_000, 0), now);
    }

    #[test]
    fn superseded_layout_is_hidden_before_the_next_gpu_copy_finishes() {
        let stream = Stream::new(0, 0);
        stream.revision.store(1, Ordering::Release);
        stream.publish(synthetic(&stream, 1));
        stream.revision.store(2, Ordering::Release);
        assert!(stream.take().is_none());
        stream.publish(synthetic(&stream, 2));
        assert_eq!(stream.take().unwrap().stamp.revision, 2);
    }

    fn synthetic(stream: &Stream, revision: u64) -> ClientFrame {
        ClientFrame {
            readback: ReadbackStats::default(),
            stamp: Stamp {
                id: 1,
                us: 12,
                revision,
            },
            bounds: Placement {
                left: 0,
                top: 0,
                width: 1,
                height: 1,
                dpi: 96,
            },
            epoch: 0,
            captured: Instant::now(),
            pool: stream.pool.clone(),
            pic: RgbaImage::from_pixel(1, 1, image::Rgba([1, 2, 3, 255])),
        }
    }

    #[test]
    fn device_removal_closes_the_source_and_signals_only_once() {
        let mut live = Live {
            stream: Arc::new(Stream::new(0, 0)),
            control: None,
        };
        let signals = Arc::new(AtomicU64::new(0));
        let count = signals.clone();
        assert!(live.set_waker(Arc::new(move || {
            count.fetch_add(1, Ordering::Relaxed);
        })));
        live.stream.finish(Some("device removed".into()));
        live.stream.finish(None);
        live.stream.publish(synthetic(&live.stream, 0));
        assert!(live.failure().is_some());
        assert!(live.latest().is_none());
        assert_eq!(signals.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn registration_wakes_for_pending_frame_and_later_publications() {
        let mut live = Live {
            stream: Arc::new(Stream::new(0, 0)),
            control: None,
        };
        live.stream.publish(synthetic(&live.stream, 0));
        let signals = Arc::new(AtomicU64::new(0));
        let count = signals.clone();
        live.set_waker(Arc::new(move || {
            count.fetch_add(1, Ordering::Relaxed);
        }));
        assert_eq!(signals.load(Ordering::Relaxed), 1);
        assert_eq!(live.latest().unwrap().stamp().id, 1);
        let mut second = synthetic(&live.stream, 0);
        second.stamp.id = 2;
        live.stream.publish(second);
        assert_eq!(signals.load(Ordering::Relaxed), 2);
        assert_eq!(live.latest().unwrap().stamp().id, 2);
    }

    #[test]
    fn source_rejects_frames_from_a_replaced_capture_with_the_same_epoch() {
        let stream = Stream::new(0, 0);
        stream.revision.store(3, Ordering::Release);
        let bounds = Placement {
            left: -1200,
            top: -38,
            width: 2,
            height: 1,
            dpi: 144,
        };
        let publish = |id, pool| {
            let stamp = Stamp {
                id,
                us: 30 * id,
                revision: 3,
            };
            let pic = RgbaImage::from_pixel(2, 1, image::Rgba([7, 8, 9, 255]));
            let ptr = pic.as_ptr();
            let frame = ClientFrame {
                readback: ReadbackStats::default(),
                stamp,
                bounds,
                epoch: 0,
                captured: Instant::now(),
                pool,
                pic,
            };
            stream.latest.publish(stamp, Some(frame));
            (stamp, ptr)
        };
        let old_pool = Arc::new(Pool::default());
        publish(1, old_pool.clone());
        assert!(stream.take().is_none());
        assert_eq!(old_pool.0.lock().unwrap().len(), 1);
        let (stamp, ptr) = publish(2, stream.pool.clone());
        let mut frame: Box<dyn CapturedFrame> = Box::new(stream.take().unwrap());
        assert_eq!(frame.placement(), bounds);
        assert_eq!(frame.stamp(), stamp);
        assert_eq!(frame.pic().as_ptr(), ptr);
        let preview = frame.take_pixels();
        drop(frame);
        assert_eq!(preview.as_ptr(), ptr);
        assert_eq!(preview.get_pixel(1, 0).0, [7, 8, 9, 255]);
        assert!(stream.pool.0.lock().unwrap().is_empty());
    }

    #[test]
    fn crops_caption_and_skips_stale_textures() {
        let client = Placement {
            left: -1200,
            top: 38,
            width: 1285,
            height: 1063,
            dpi: 120,
        };
        let frame = Placement {
            left: -1201,
            top: 0,
            width: 1287,
            height: 1102,
            ..client
        };
        let outer = Placement {
            left: -1208,
            top: 0,
            width: 1301,
            height: 1109,
            ..client
        };
        let candidates = [frame, outer, client];
        assert_eq!(crop(client, (1287, 1102), &candidates), Some((1, 38)));
        assert_eq!(crop(client, (1301, 1109), &candidates), Some((8, 38)));
        assert_eq!(crop(client, (1285, 1063), &candidates), Some((0, 0)));
        assert!(crop(client, (2078, 1207), &candidates).is_none());
        assert!(crop(client, (1285, 1062), &candidates).is_none());
    }
    #[test]
    fn staging_copies_stay_inside_current_texture() {
        let crop = Placement {
            left: -1200,
            top: 38,
            width: 1285,
            height: 1063,
            dpi: 120,
        };
        assert!(readback::region(crop, 1, 38, (1287, 1102)).is_some());
        assert!(readback::region(crop, 1, 38, (1287, 1063)).is_none());
        assert!(readback::region(crop, u32::MAX, 0, (1287, 1102)).is_none());
        assert!(readback::region(crop, 1, 38, (1285, 1102)).is_none());
    }
    #[test]
    fn resumed_stream_ignores_old_callbacks_and_expired_frames() {
        let stream = Stream::new(0, 0);
        stream.revision.store(1, Ordering::Release);
        let item = |id, epoch, age| {
            let stamp = Stamp {
                id,
                us: id,
                revision: 1,
            };
            let pic = RgbaImage::from_pixel(1, 1, image::Rgba([0, 0, id as u8, 255]));
            let packet = ClientFrame {
                readback: ReadbackStats::default(),
                stamp,
                bounds: Placement {
                    left: 0,
                    top: 0,
                    width: 1,
                    height: 1,
                    dpi: 96,
                },
                epoch,
                captured: Instant::now() - age,
                pool: stream.pool.clone(),
                pic,
            };
            stream.latest.publish(stamp, Some(packet));
        };
        let first = stream.resume();
        item(1, first, Duration::ZERO);
        stream.pause();
        item(2, first, Duration::ZERO);
        assert!(stream.take().is_none());
        let current = stream.resume();
        item(3, current, MAX_AGE + Duration::from_secs(1));
        assert!(stream.take().is_none());
        item(4, current, Duration::ZERO);
        item(5, current, Duration::ZERO);
        assert_eq!(stream.take().unwrap().pic().as_raw()[2], 5);
        assert!(stream.take().is_none());
    }
    #[test]
    fn padded_rows_are_copied_without_padding_and_reused() {
        let pool = Arc::new(Pool::default());
        let bytes = [1, 2, 3, 4, 0, 0, 0, 0, 5, 6, 7, 8];
        let pic = pool.copy(1, 2, |y| bytes.get(y * 8..)).unwrap();
        let ptr = pic.as_ptr();
        assert_eq!(pic.as_raw(), &[1, 2, 3, 4, 5, 6, 7, 8]);
        let frame = ClientFrame {
            readback: ReadbackStats::default(),
            stamp: Stamp::default(),
            epoch: 0,
            captured: Instant::now(),
            pool: pool.clone(),
            pic,
            bounds: Placement {
                left: 0,
                top: 0,
                width: 1,
                height: 2,
                dpi: 96,
            },
        };
        drop(frame);
        let pic = pool.copy(1, 2, |y| bytes.get(y * 8..)).unwrap();
        assert_eq!(ptr, pic.as_ptr());
        assert!(pool.copy(1, 2, |y| bytes[..10].get(y * 8..)).is_none());
    }
}
