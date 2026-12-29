#![cfg(any(target_os = "android", feature = "jvm-test"))]
mod codec;
mod session;
use std::{ffi::c_void, slice};
unsafe extern "C" {
    fn ricochet_buffer(env: *mut c_void, obj: *mut c_void, len: i32) -> *mut u8;
}

/// # Safety
/// The caller supplies a writable direct buffer, borrowed for this call only.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_dev_ricochet_session_Bridge_resources(
    env: *mut c_void,
    _: *mut c_void,
    buffer: *mut c_void,
    capacity: i32,
) -> i32 {
    std::panic::catch_unwind(|| {
        if capacity < 32 {
            return -1;
        }
        let dst = unsafe { ricochet_buffer(env, buffer, capacity) };
        if dst.is_null() {
            return -1;
        }
        let digest = &lastwar::Resources::shared().digest;
        unsafe { std::ptr::copy_nonoverlapping(digest.as_ptr(), dst, digest.len()) };
        digest.len() as i32
    })
    .unwrap_or(-1)
}
/// # Safety
/// The request is replaced in place by the trace, without retaining the buffer.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_dev_ricochet_session_Bridge_trace(
    env: *mut c_void,
    _: *mut c_void,
    buffer: *mut c_void,
    capacity: i32,
    used: i32,
) -> i32 {
    if !(8..=4194304).contains(&capacity) || used < 0 || used > capacity || used % 8 != 0 {
        return -1;
    }
    let p = unsafe { ricochet_buffer(env, buffer, capacity) };
    if p.is_null() || !p.cast::<f64>().is_aligned() {
        return -1;
    }
    std::panic::catch_unwind(|| {
        let all = unsafe { slice::from_raw_parts_mut(p.cast::<f64>(), capacity as usize / 8) };
        codec::process(all, used as usize / 8).unwrap_or(-1)
    })
    .unwrap_or(-1)
}
