//! Optional presentation-time index for desktop video. Only packet metadata
//! crosses the pipe. The active decoder and its rewind buffer remain untouched.
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::{
    io::{BufRead, BufReader, Read},
    path::Path,
    process::{Command, Stdio},
    sync::{Arc, OnceLock, mpsc},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

// At 90 fps this covers more than six hours within a 16 MiB timestamp table.
const MAX_PACKETS: usize = 2_000_000;
const TIMEOUT: Duration = Duration::from_secs(60);

pub struct FrameIndex {
    frames: Arc<OnceLock<Option<Vec<i64>>>>,
    cancel: mpsc::Sender<()>,
    worker: Option<JoinHandle<()>>,
}
impl FrameIndex {
    /// Start only after the caller has explicitly selected a local video.
    pub fn open(path: &Path) -> Self {
        let path = path.to_owned();
        let frames = Arc::new(OnceLock::new());
        let output = frames.clone();
        let (cancel, stopped) = mpsc::channel();
        let worker = thread::Builder::new()
            .name("video-index".into())
            .spawn(move || {
                let _ = output.set(probe(&path, stopped));
            })
            .ok();
        if worker.is_none() {
            let _ = frames.set(None);
        }
        Self {
            frames,
            cancel,
            worker,
        }
    }

    fn times(&self) -> Option<&[i64]> {
        self.frames.get()?.as_deref()
    }
    pub fn ready(&self) -> bool {
        self.times().is_some()
    }
    pub fn failed(&self) -> bool {
        matches!(self.frames.get(), Some(None))
    }

    /// Zero-based nearest frame and total. Equal distances prefer the earlier
    /// frame, matching the decoder's cached seek.
    pub fn position(&self, us: u64) -> Option<(usize, usize)> {
        let times = self.times()?;
        let next = times.partition_point(|&t| (t as u64) < us);
        let i = if next > 0
            && (next == times.len() || us - times[next - 1] as u64 <= times[next] as u64 - us)
        {
            next - 1
        } else {
            next
        };
        Some((i, times.len()))
    }
    /// Endpoints, a pending probe, and an unavailable index have no neighbor.
    pub fn neighbor(&self, us: u64, forward: bool) -> Option<u64> {
        let (i, _) = self.position(us)?;
        let target = if forward {
            i.checked_add(1)?
        } else {
            i.checked_sub(1)?
        };
        self.times()?.get(target).map(|&t| t as u64)
    }
}

impl Drop for FrameIndex {
    fn drop(&mut self) {
        let _ = self.cancel.send(());
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn probe(path: &Path, stopped: mpsc::Receiver<()>) -> Option<Vec<i64>> {
    if stopped.try_recv().is_ok() || !path.is_file() {
        return None;
    }
    let mut cmd = Command::new("ffprobe");
    #[cfg(windows)]
    cmd.creation_flags(0x08000000);
    let mut child = cmd
        .args([
            "-v",
            "error",
            "-protocol_whitelist",
            "file",
            "-max_alloc",
            "67108864",
            "-threads",
            "1",
            "-select_streams",
            "v:0",
            "-show_entries",
            "packet=pts_time,flags",
            "-of",
            "compact=p=1:nk=0",
            "-i",
        ])
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;

    // Keep ownership of the process separate from the blocking pipe read.
    // Cancellation and timeout therefore also interrupt an idle or stuck probe.
    let reader = child.stdout.take().and_then(|pipe| {
        thread::Builder::new()
            .name("video-index-pipe".into())
            .spawn(move || read_times(BufReader::new(pipe)))
            .ok()
    });
    let start = Instant::now();
    let success = loop {
        if reader.is_none() || start.elapsed() >= TIMEOUT {
            break false;
        }
        match child.try_wait() {
            Ok(Some(exit)) => break exit.success(),
            Ok(None) => {}
            Err(_) => break false,
        }
        if !matches!(
            stopped.recv_timeout(Duration::from_millis(10)),
            Err(mpsc::RecvTimeoutError::Timeout)
        ) {
            break false;
        }
    };
    if !success {
        let _ = child.kill();
        let _ = child.wait();
    }
    let result = reader?.join().ok()?;
    success.then_some(result)?
}

fn pts_us(s: &str) -> Option<i64> {
    let (whole, frac) = s.strip_prefix('-').unwrap_or(s).split_once('.')?;
    if frac.len() != 6
        || !whole
            .bytes()
            .chain(frac.bytes())
            .all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let time = whole
        .parse::<i64>()
        .ok()?
        .checked_mul(1_000_000)?
        .checked_add(frac.parse().ok()?)?;
    Some(if s.starts_with('-') { -time } else { time })
}

fn read_times(mut input: impl BufRead) -> Option<Vec<i64>> {
    let mut times = Vec::new();
    let mut line = String::with_capacity(64);
    for n in 0.. {
        line.clear();
        let bytes = input.by_ref().take(1024).read_line(&mut line).ok()?;
        if bytes == 0 {
            break;
        }
        if bytes == 1024 || n >= MAX_PACKETS {
            return None;
        }
        let row = line.trim_end();
        if row.is_empty() {
            continue;
        }
        let mut columns = row.strip_prefix("packet|")?.split('|');
        let pts = columns.next()?.strip_prefix("pts_time=")?;
        let flags = columns.next()?.strip_prefix("flags=")?;
        if flags.contains('D') {
            continue;
        }
        times.push(pts_us(pts)?);
    }
    // Packets arrive in decode order. Reorder B-frames by presentation
    // timestamp and retain one addressable frame at each seek position.
    times.sort_unstable();
    times.dedup();
    let start = *times.first()?;
    for t in &mut times {
        *t = t.checked_sub(start)?;
    }
    Some(times)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wait(index: &FrameIndex) {
        let start = Instant::now();
        while !index.ready() && !index.failed() {
            assert!(start.elapsed() < Duration::from_secs(10), "index timeout");
            thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn vfr_fixture_steps_in_presentation_order() {
        let path = test_data::level("shuttle.mp4");
        let index = FrameIndex::open(&path);
        wait(&index);
        assert_eq!(index.position(0), Some((0, 971)));
        assert_eq!(index.neighbor(0, false), None);
        assert_eq!(index.neighbor(0, true), Some(11_000));
        assert_eq!(index.neighbor(33_000, true), Some(45_000));
        assert_eq!(index.neighbor(45_000, false), Some(33_000));
        assert_eq!(index.position(39_000), Some((3, 971)));
        assert_eq!(index.position(u64::MAX), Some((970, 971)));
        assert_eq!(index.neighbor(10_789_000, true), None);
        assert_eq!(index.neighbor(10_789_000, false), Some(10_777_000));
    }

    #[test]
    fn b_frames_skip_preroll_and_merge_duplicate_seek_points() {
        let rows = b"packet|pts_time=-0.050000|flags=KD_\n\
                     packet|pts_time=-0.010000|flags=K__\n\
                     packet|pts_time=0.023000|flags=___\n\
                     packet|pts_time=0.001000|flags=___\n\
                     packet|pts_time=0.001000|flags=___\n";
        assert_eq!(read_times(&rows[..]).unwrap(), [0, 11_000, 33_000]);
    }

    #[test]
    fn dropping_index_joins_producer_without_polling() {
        let path = test_data::level("shuttle.mp4");
        let index = FrameIndex::open(&path);
        let state = index.frames.clone();
        drop(index);
        assert!(state.get().is_some());
        assert_eq!(Arc::strong_count(&state), 1);
    }

    #[test]
    fn missing_timestamps_and_missing_files_disable_exact_steps() {
        assert!(read_times(&b"packet|pts_time=N/A|flags=___\n"[..]).is_none());
        let index = FrameIndex::open(Path::new(env!("CARGO_MANIFEST_DIR")));
        wait(&index);
        assert!(index.failed() && !index.ready());
        assert!(index.position(0).is_none() && index.neighbor(0, true).is_none());
    }
}
