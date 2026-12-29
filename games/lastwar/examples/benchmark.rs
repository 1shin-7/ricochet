use lastwar::{
    detect, export,
    instance::{GAME_ID, Instance},
    journal,
};
use runtime::host::Host;
use runtime::{Format, Frame, Session, Stamp};
use std::{
    alloc::{GlobalAlloc, Layout, System},
    path::Path,
    sync::atomic::{AtomicU64, Ordering::Relaxed},
    time::Instant,
};

// Counts requested bytes and allocation/reallocation calls, not resident memory.
struct Count;
static ALLOCS: AtomicU64 = AtomicU64::new(0);
static BYTES: AtomicU64 = AtomicU64::new(0);

fn allocation(bytes: usize) {
    ALLOCS.fetch_add(1, Relaxed);
    BYTES.fetch_add(bytes as u64, Relaxed);
}

// SAFETY: the counter never allocates, and every operation forwards the caller's
// original layout, pointer and size directly to the same system allocator.
unsafe impl GlobalAlloc for Count {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        allocation(layout.size());
        unsafe { System.alloc(layout) }
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        allocation(layout.size());
        unsafe { System.alloc_zeroed(layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        allocation(size);
        unsafe { System.realloc(ptr, layout, size) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}
#[global_allocator]
static HEAP: Count = Count;

fn stats(mut samples: Vec<u128>) -> String {
    let mut diffs: Vec<_> = samples.windows(2).map(|w| w[0].abs_diff(w[1])).collect();
    diffs.sort_unstable();
    let jitter = diffs[(diffs.len() - 1) * 95 / 100] as f64 / 1000.;
    let over = samples.iter().filter(|v| **v > 11111).count();
    samples.sort_unstable();
    let pct = |p: usize| samples[(samples.len() - 1) * p / 100] as f64 / 1000.;
    format!(
        "P50={:.3} P95={:.3} P99={:.3} ms delta95={jitter:.3} ms over90Hz={over}",
        pct(50),
        pct(95),
        pct(99)
    )
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let root = test_data::game().join("event_ricochet/windows");
    let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/regression");
    std::fs::create_dir_all(&out)?;
    for name in ["standard", "narrow", "wide"] {
        let pic = image::open(root.join(format!("{name}.png")))?.into_rgba8();
        let (w, h) = pic.dimensions();
        let f = Frame::new(&pic, w as _, h as _, w as usize * 4, 4, Format::Rgba).unwrap();
        let mut host = Host::default();
        let create = |live| move |lease| Instance::new(lease, live).ok();
        let id = host.mount(None, GAME_ID, create(false)).unwrap();
        let session = host.get_mut(id).unwrap();
        let client = lastwar::client_area(f);
        let mut samples = Vec::with_capacity(100);
        let (mut allocations, mut bytes_requested) = (0, 0);
        for i in 1..=105 {
            let a = ALLOCS.load(Relaxed);
            let b = BYTES.load(Relaxed);
            let t = Instant::now();
            let path = session
                .evaluate(
                    |engine| {
                        engine.process(
                            f,
                            Stamp {
                                id: i,
                                us: i * 11_111,
                                revision: 1,
                            },
                            client,
                        )
                    },
                    |_, _, _| {},
                )
                .unwrap();
            let elapsed = t.elapsed().as_micros();
            if i > 5 {
                assert!(path.is_some());
                allocations += ALLOCS.load(Relaxed) - a;
                bytes_requested += BYTES.load(Relaxed) - b;
                samples.push(elapsed)
            }
        }
        let engine = session.snapshot();
        assert_eq!(engine.models, 1);
        let zip = out.join(format!("{name}.zip"));
        let bytes = export::snapshot(engine)?;
        std::fs::write(&zip, &bytes)?;
        let replay = journal::replay(&zip, true)?;
        assert_eq!((replay.paths, replay.mismatches), (1, 0));
        let sample = &replay.snapshots[0];
        assert!(sample.advice.is_some() && sample.targets.len() == 2 && sample.player.is_some());
        let mut times = vec![];
        for _ in 0..30 {
            let start = Instant::now();
            let obs = detect(f);
            times.push(start.elapsed().as_micros());
            assert!(obs.board.is_some())
        }
        // Run separately so worker allocations cannot contaminate synchronous counts.
        let id = host.mount(None, GAME_ID, create(true)).unwrap();
        let live = host.get_mut(id).unwrap();
        let mut latency = Vec::with_capacity(100);
        let mut advised = 0;
        for i in 1..=105 {
            let t = Instant::now();
            let trace = live
                .evaluate(
                    |engine| {
                        engine.process(
                            f,
                            Stamp {
                                id: i,
                                us: i * 11_111,
                                revision: 1,
                            },
                            client,
                        )
                    },
                    |_, _, _| {},
                )
                .unwrap();
            if i > 5 {
                latency.push(t.elapsed().as_micros());
                assert!(trace.is_some());
                advised += usize::from(live.snapshot().advice.is_some());
            }
        }
        println!(
            "{name} {w}x{h} sync {} alloc/frame={:.1} bytes/frame={:.1} live {} advice={advised}/100 detection {} v3={} bytes",
            stats(samples),
            allocations as f64 / 100.,
            bytes_requested as f64 / 100.,
            stats(latency),
            stats(times),
            bytes.len()
        )
    }
    Ok(())
}
