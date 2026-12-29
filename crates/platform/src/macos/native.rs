use super::frames::{Clock, convert};
use crate::{CapturedFrame, FrameSource, MAX_AGE, Placement, Target, WindowBackend};
use image::RgbaImage;
use runtime::Stamp;
use std::{
    cell::RefCell,
    ffi::{CStr, CString, c_char, c_void},
    ptr::NonNull,
    rc::Rc,
    time::{Duration, Instant},
};

/// One immutable identity and one synchronized window catalog per backend.
pub struct MacOs(NonNull<c_void>);

// SAFETY: RCDiscovery owns no thread-affine UI. Matching reads immutable
// state, and the atomic catalog property publishes immutable snapshots.
// Each synchronous FFI call borrows self, so the final release cannot race it.
unsafe impl Send for MacOs {}
unsafe impl Sync for MacOs {}

impl MacOs {
    pub fn for_bundle(bundle: &str) -> Self {
        Self::new(bundle, false)
    }

    pub fn for_exact_name_or_bundle(name: &str) -> Self {
        Self::new(name, true)
    }

    fn new(identity: &str, allow_executable: bool) -> Self {
        let value = CString::new(identity).expect("application identifier contains NUL");
        // SAFETY: the constructor copies the UTF-8 string before returning.
        let handle = unsafe { rc_discovery_new(value.as_ptr(), allow_executable) };
        Self(NonNull::new(handle).expect("cannot allocate macOS window discovery"))
    }
}

impl Drop for MacOs {
    fn drop(&mut self) {
        // SAFETY: this releases the one retained discovery object.
        unsafe { rc_discovery_release(self.0.as_ptr()) };
    }
}

#[derive(Default)]
#[repr(C)]
struct Rect {
    left: i32,
    top: i32,
    width: u32,
    height: u32,
    dpi: u32,
}
impl Rect {
    fn placement(self) -> Placement {
        Placement {
            left: self.left,
            top: self.top,
            width: self.width,
            height: self.height,
            dpi: self.dpi,
        }
    }
}

#[repr(C)]
#[derive(Default)]
struct Pixels {
    bounds: Rect,
    stride: usize,
    data: *const u8,
    time_us: u64,
    age_us: u64,
}

type ProcessVisitor = unsafe extern "C" fn(*mut c_void, u32);
type WindowVisitor = unsafe extern "C" fn(*mut c_void, u64, *const c_char, u32, u32, bool);

unsafe extern "C" {
    fn rc_discovery_new(identity: *const c_char, allow_executable: bool) -> *mut c_void;
    fn rc_discovery_release(discovery: *mut c_void);
    fn rc_processes(discovery: *mut c_void, context: *mut c_void, visit: ProcessVisitor);
    fn rc_scan(
        discovery: *mut c_void,
        pids: *const u32,
        count: usize,
        context: *mut c_void,
        visit: WindowVisitor,
    ) -> i32;
    fn rc_placement(id: u64, result: *mut Rect) -> i32;
    fn rc_open(discovery: *mut c_void, id: u64) -> *mut c_void;
    fn rc_pause(handle: *mut c_void);
    fn rc_closed(handle: *mut c_void) -> bool;
    fn rc_close(handle: *mut c_void);
    fn rc_take(handle: *mut c_void, result: *mut Pixels) -> *mut c_void;
    fn rc_unlock(buffer: *mut c_void);
}

unsafe extern "C" fn process(context: *mut c_void, pid: u32) {
    // SAFETY: the synchronous visitor receives the caller's valid Vec.
    unsafe { &mut *context.cast::<Vec<u32>>() }.push(pid);
}

unsafe extern "C" fn window(
    context: *mut c_void,
    id: u64,
    title: *const c_char,
    width: u32,
    height: u32,
    minimized: bool,
) {
    // SAFETY: rc_scan visits windows on the caller's thread, before returning.
    let (rows, title) = unsafe {
        (
            &mut *context.cast::<Vec<Target>>(),
            CStr::from_ptr(title).to_string_lossy().into_owned(),
        )
    };
    rows.push(Target {
        id,
        title,
        pid: (id >> 32) as u32,
        width,
        height,
        minimized,
    });
}

impl WindowBackend for MacOs {
    fn processes(&self) -> Result<Vec<u32>, String> {
        let mut pids = Vec::<u32>::new();
        // SAFETY: the stack context outlives every synchronous callback.
        unsafe { rc_processes(self.0.as_ptr(), (&raw mut pids).cast(), process) };
        Ok(pids)
    }

    fn scan(&self, pids: &[u32]) -> Result<Vec<Target>, String> {
        if pids.is_empty() {
            return Ok(vec![]);
        }
        let mut rows: Vec<Target> = Vec::new();
        // SAFETY: both buffers live until rc_scan returns. No native block retains either.
        match unsafe {
            rc_scan(
                self.0.as_ptr(),
                pids.as_ptr(),
                pids.len(),
                (&raw mut rows).cast(),
                window,
            )
        } {
            0 => {
                rows.sort_by_key(|t| t.id);
                Ok(rows)
            }
            1 => Err(i18n::screen_permission_required().into()),
            _ => Err(i18n::window_scan_failed().into()),
        }
    }

    fn open_target(&self, target: &Target) -> Result<Box<dyn FrameSource>, String> {
        if target.minimized || target.id as u32 == 0 || target.id >> 32 != u64::from(target.pid) {
            return Err(i18n::rescan_window().into());
        }
        // SAFETY: only a token for an explicitly scanned and revalidated window is accepted.
        let ptr = NonNull::new(unsafe { rc_open(self.0.as_ptr(), target.id) })
            .ok_or(i18n::check_capture_permission())?;
        Ok(Box::new(Source {
            ptr,
            clock: RefCell::default(),
            spare: Rc::default(),
        }))
    }

    fn placement(&self, id: u64) -> Result<Placement, &'static str> {
        let mut rect = Rect::default();
        // SAFETY: the bridge writes only the caller's rect and checks the exact PID and ID.
        match unsafe { rc_placement(id, &mut rect) } {
            0 => Ok(rect.placement()),
            1 => Err(i18n::waiting_for_focus()),
            _ => Err(i18n::window_hidden_or_closed()),
        }
    }
}

type Spare = Rc<RefCell<Vec<u8>>>;

struct Source {
    ptr: NonNull<c_void>,
    clock: RefCell<Clock>,
    spare: Spare,
}

struct Locked(NonNull<c_void>);
impl Drop for Locked {
    fn drop(&mut self) {
        // SAFETY: exactly one lock and retain transferred by rc_take.
        unsafe { rc_unlock(self.0.as_ptr()) };
    }
}

impl FrameSource for Source {
    fn latest(&self) -> Option<Box<dyn CapturedFrame>> {
        let mut raw = Pixels::default();
        // SAFETY: the capture handle is retained until drop. The returned buffer stays
        // locked for the copy, even if ScreenCaptureKit publishes a newer frame.
        let guard = Locked(NonNull::new(unsafe {
            rc_take(self.ptr.as_ptr(), &mut raw)
        })?);
        let age = Duration::from_micros(raw.age_us);
        if age > MAX_AGE || raw.data.is_null() {
            return None;
        }
        let captured = Instant::now().checked_sub(age)?;
        let placement = raw.bounds.placement();
        let size = raw.stride.checked_mul(placement.height as usize)?;
        if size > isize::MAX as usize {
            return None;
        }
        // SAFETY: rc_take returns a validated, non-planar BGRA CVPixelBuffer with
        // stride * height contiguous bytes, and guard owns its read-only lock.
        let bytes = unsafe { std::slice::from_raw_parts(raw.data, size) };
        let pic = convert(
            bytes,
            placement.width,
            placement.height,
            raw.stride,
            self.spare.take(),
        )?;
        drop(guard);
        let stamp = self.clock.borrow_mut().next(
            raw.time_us,
            (placement.width, placement.height, placement.dpi),
        );
        Some(Box::new(Frame {
            captured,
            stamp,
            placement,
            pic,
            spare: self.spare.clone(),
        }))
    }

    fn pause(&self) {
        self.clock.borrow_mut().pause();
        // SAFETY: the capture handle remains owned by this session.
        unsafe { rc_pause(self.ptr.as_ptr()) };
    }

    fn closed(&self) -> bool {
        // SAFETY: the capture handle remains owned by this session.
        unsafe { rc_closed(self.ptr.as_ptr()) }
    }
}

impl Drop for Source {
    fn drop(&mut self) {
        // SAFETY: exactly one retained session was transferred by rc_open.
        unsafe { rc_close(self.ptr.as_ptr()) };
    }
}

struct Frame {
    captured: Instant,
    stamp: Stamp,
    placement: Placement,
    pic: RgbaImage,
    spare: Spare,
}
impl CapturedFrame for Frame {
    fn stamp(&self) -> Stamp {
        self.stamp
    }
    fn captured(&self) -> Instant {
        self.captured
    }
    fn placement(&self) -> Placement {
        self.placement
    }
    fn pic(&self) -> &RgbaImage {
        &self.pic
    }
    fn take_pixels(&mut self) -> RgbaImage {
        std::mem::take(&mut self.pic)
    }
}
impl Drop for Frame {
    fn drop(&mut self) {
        if !self.pic.is_empty() {
            *self.spare.borrow_mut() = self.take_pixels().into_raw();
        }
    }
}
