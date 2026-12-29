//! Opaque handles, no Java references or borrowed capture pixels survive step().
use super::ricochet_buffer;
use geometry::V;
use lastwar::{
    Transform,
    event_ricochet::{
        export::{Packet, View},
        laboratory::{COURSES, PITCH, Trial},
    },
    instance::{GAME_ID, Instance},
    targeting::{Policy, Priority},
};
use ricochet_platform::android::{Plane, PlaneStream};
use runtime::{Session, Stamp, host::Host};
use std::{
    ffi::c_void,
    sync::{Arc, LazyLock, Mutex},
    time::Instant,
};
use vision::Format;

type Handle = Arc<Mutex<State>>;
static SESSIONS: LazyLock<Mutex<Host<Handle>>> = LazyLock::new(Default::default);
struct State {
    instance: Instance,
    packet: Packet,
    trial: Option<Trial>,
    stream: PlaneStream,
}
fn open(course: i32, live: bool) -> Option<i64> {
    let trial = if course < 0 {
        None
    } else {
        Some(Trial::new(course as usize)?)
    };
    let mut host = SESSIONS.lock().ok()?;
    let id = host
        .mount(None, GAME_ID, |lease| {
            i64::try_from(lease.id().slot).ok()?;
            let instance = Instance::new(lease, live).ok()?;
            Some(Arc::new(Mutex::new(State {
                instance,
                packet: Packet::default(),
                trial,
                stream: PlaneStream::default(),
            })))
        })
        .ok()?;
    Some(id.slot as i64)
}
fn fetch(id: i64) -> Option<Handle> {
    let host = SESSIONS.lock().ok()?;
    let token = host.current(u64::try_from(id).ok()?)?;
    host.get(token).ok().cloned()
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_ricochet_session_Bridge_create(
    _: *mut c_void,
    _: *mut c_void,
    course: i32,
    live: u8,
) -> i64 {
    std::panic::catch_unwind(|| open(course, live != 0))
        .ok()
        .flatten()
        .unwrap_or(0)
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_ricochet_session_Bridge_destroy(
    _: *mut c_void,
    _: *mut c_void,
    id: i64,
) {
    let _ = std::panic::catch_unwind(|| {
        let removed = SESSIONS.lock().ok().and_then(|mut host| {
            let token = host.current(u64::try_from(id).ok()?)?;
            host.detach(token).ok()
        });
        drop(removed)
    });
}
fn copy(out: &mut [u8], bytes: &[u8]) -> Option<i32> {
    out.get_mut(..bytes.len())?.copy_from_slice(bytes);
    Some(bytes.len() as i32)
}
/// # Safety
/// The caller borrows two separate direct buffers until return. Address validation
/// precedes slice creation, including for sliced planes and partially padded last rows.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "system" fn Java_dev_ricochet_session_Bridge_step(
    env: *mut c_void,
    _: *mut c_void,
    id: i64,
    input: *mut c_void,
    bytes: i32,
    width: i32,
    height: i32,
    stride: i32,
    step: i32,
    frame_id: i64,
    us: i64,
    age: i64,
    config: i32,
    command: i32,
    x: f64,
    y: f64,
    out: *mut c_void,
    capacity: i32,
) -> i32 {
    std::panic::catch_unwind(|| {
        let started = Instant::now();
        if !(8..=4194304).contains(&capacity)
            || !x.is_finite()
            || !y.is_finite()
            || us < 0
            || frame_id < 0
        {
            return None;
        }
        let dst = unsafe { ricochet_buffer(env, out, capacity) };
        if dst.is_null() {
            return None;
        }
        let output = unsafe { std::slice::from_raw_parts_mut(dst, capacity as usize) };
        if command == 10 {
            let mut table = Vec::new();
            for (index, (key, title)) in COURSES.iter().enumerate() {
                for s in [key, title] {
                    table.extend((s.len() as u16).to_be_bytes());
                    table.extend_from_slice(s.as_bytes())
                }
                table.extend(Trial::new(index)?.period_us().to_be_bytes())
            }
            return copy(output, &table);
        }
        let h = fetch(id)?;
        let mut guard = h.lock().ok()?;
        let State {
            instance,
            packet,
            trial,
            stream,
        } = &mut *guard;
        if command == 9 {
            stream.reset();
            instance.pause();
            packet.reset();
            return Some(0);
        }
        instance.resume().ok()?;
        instance
            .evaluate(
                |engine| {
                    let policy = Policy {
                        nearest: config & 64 != 0,
                        priority: match config >> 7 & 3 {
                            1 => Priority::More,
                            2 => Priority::Full,
                            _ => Priority::Fewer,
                        },
                        limit: (config as usize & 31).min(lastwar::targeting::MAX_REFLECTIONS),
                    };
                    engine.configure(policy, config & 32 != 0, config & 512 != 0);
                    if let Some(t) = trial {
                        match command {
                            0 => (),
                            1 => t.advance(us as u64),
                            2 => {
                                t.seek(us as u64);
                                engine.reset()
                            }
                            3 => t.set_degrees(x),
                            4 => t.aim_at((V(x, y) - V(74., 70.2)) * (1. / PITCH)),
                            5 => {
                                t.release(policy.limit);
                            }
                            6 => {
                                t.reset();
                                engine.reset();
                                packet.reset()
                            }
                            7 => {
                                t.adopt(engine);
                            }
                            _ => return None,
                        }
                        let snapshot = t.observe(engine);
                        let tform = Transform {
                            left: 74.,
                            floor: 1242.,
                            pitch: PITCH,
                        };
                        return copy(
                            output,
                            packet.encode(
                                engine,
                                View {
                                    width: 706,
                                    height: 1536,
                                    transform: tform,
                                    trace: Some(&snapshot.trace),
                                    presented: None,
                                    trial: Some(t),
                                },
                            ),
                        );
                    }
                    if command != 0
                        || bytes < 1
                        || step < 3
                        || stride < 1
                        || width < 1
                        || height < 1
                    {
                        return None;
                    }
                    let src = unsafe { ricochet_buffer(env, input, bytes) };
                    if src.is_null()
                        || ((src as usize) < (dst as usize).checked_add(capacity as usize)?
                            && (dst as usize) < (src as usize).checked_add(bytes as usize)?)
                    {
                        return None;
                    }
                    let plane = Plane {
                        width: width as usize,
                        height: height as usize,
                        row_stride: stride as usize,
                        pixel_stride: step as usize,
                        format: if config & 1024 != 0 {
                            Format::Bgra
                        } else {
                            Format::Rgba
                        },
                    };
                    let sample = stream.acquire(
                        plane,
                        unsafe { std::slice::from_raw_parts(src, bytes as usize) },
                        frame_id as u64,
                        us as u64,
                    )?;
                    let f = sample.frame;
                    if sample.resized {
                        engine.reset();
                        packet.reset()
                    }
                    let trace = engine.process(
                        f,
                        Stamp {
                            id: frame_id as u64,
                            us: us as u64,
                            revision: sample.revision,
                        },
                        f.rect(),
                    );
                    let transform =
                        engine
                            .last
                            .as_ref()
                            .map(|b| b.transform)
                            .unwrap_or(Transform {
                                left: 0.,
                                pitch: 1.,
                                floor: 42.,
                            });
                    let delay = if age < 0 {
                        0
                    } else {
                        (age as u64).saturating_add(started.elapsed().as_micros() as u64)
                    };
                    let shown = trace.as_ref().and_then(|_| engine.projected_trace(delay));
                    copy(
                        output,
                        packet.encode(
                            engine,
                            View {
                                width: width as u32,
                                height: height as u32,
                                transform,
                                trace: trace.as_ref(),
                                presented: shown.as_ref(),
                                trial: None,
                            },
                        ),
                    )
                },
                |_, _, _| {},
            )
            .ok()
            .flatten()
    })
    .ok()
    .flatten()
    .unwrap_or(-1)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn closing_one_course_keeps_the_second_and_rejects_stale_handle() {
        let a = open(4, false).unwrap();
        let b = open(8, false).unwrap();
        let close = |id| {
            Java_dev_ricochet_session_Bridge_destroy(std::ptr::null_mut(), std::ptr::null_mut(), id)
        };
        let delayed = fetch(a).unwrap();
        close(a);
        assert!(
            delayed
                .lock()
                .unwrap()
                .instance
                .evaluate(|_| panic!("retired callback"), |_, _, _| {})
                .is_err()
        );
        assert!(fetch(a).is_none());
        let handle = fetch(b).unwrap();
        let mut state = handle.lock().unwrap();
        let lab = state.trial.as_mut().unwrap();
        let initial = lab.origin();
        lab.advance(300_000);
        assert!((initial - lab.origin()).len() > 1.);
        drop(state);
        close(b);
    }
}
