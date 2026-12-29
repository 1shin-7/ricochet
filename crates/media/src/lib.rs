//! Timestamped analysis decoder with bounded rewind for selected local files.
pub mod index;
use image::RgbaImage;
use runtime::Stamp;
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::{
    collections::VecDeque,
    io::{BufRead, BufReader},
    sync::mpsc,
};
use std::{
    io::{self, Read},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
};
pub struct Packet {
    pub pic: RgbaImage,
    pub stamp: Stamp,
}
pub struct Video {
    child: Child,
    file: PathBuf,
    duration: Option<u64>,
    revision: u64,
    w: u32,
    h: u32,
    index: u64,
    stamps: mpsc::Receiver<u64>,
    cache: VecDeque<Packet>,
    cursor: usize,
}
fn command(exe: &str) -> Command {
    let mut c = Command::new(exe);
    #[cfg(windows)]
    c.creation_flags(0x08000000);
    c.stdin(Stdio::null());
    c
}
impl Video {
    pub fn open(file: &Path) -> io::Result<Self> {
        let meta = command("ffprobe")
            .args([
                "-loglevel",
                "error",
                "-select_streams",
                "v:0",
                "-show_entries",
                "stream=width,height,duration:format=duration",
                "-of",
                "default=noprint_wrappers=1",
            ])
            .arg(file)
            .output()?;
        let data = String::from_utf8_lossy(&meta.stdout);
        let dimension = |key: &str| {
            data.lines()
                .find_map(|line| line.strip_prefix(key)?.parse::<u32>().ok())
                .ok_or(io::ErrorKind::InvalidData)
        };
        let (w, h) = (dimension("width=")?, dimension("height=")?);
        let duration = data
            .lines()
            .filter_map(|line| line.strip_prefix("duration=")?.parse::<f64>().ok())
            .find(|sec| sec.is_finite() && *sec > 0.)
            .map(|sec| (sec * 1e6).round() as u64);
        if !(1..=8192).contains(&w) || !(1..=8192).contains(&h) || w * h > 34000000 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Self::start(file, w, h, duration, 0, 1)
    }
    fn start(
        file: &Path,
        w: u32,
        h: u32,
        duration: Option<u64>,
        start_us: u64,
        revision: u64,
    ) -> io::Result<Self> {
        let mut cmd = command("ffmpeg");
        cmd.args(["-copyts", "-start_at_zero"]);
        if start_us > 0 {
            cmd.arg("-ss").arg(format!("{start_us}us"));
        }
        let mut child = cmd
            .args([
                "-hide_banner",
                "-nostats",
                "-loglevel",
                "info",
                "-nostdin",
                "-noautorotate",
                "-i",
            ])
            .arg(file)
            .args([
                "-map",
                "0:v:0",
                "-an",
                "-vf",
                "showinfo=checksum=0",
                "-fps_mode",
                "passthrough",
                "-pix_fmt",
                "rgba",
                "-f",
                "rawvideo",
                "-",
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        // Keep decoder timestamps paired with raw frames, including variable-rate recordings.
        let stderr = child.stderr.take().ok_or(io::ErrorKind::BrokenPipe)?;
        let (tx, stamps) = mpsc::channel();
        std::thread::spawn(move || {
            let mut reader = BufReader::new(stderr);
            let mut buf = vec![];
            let mut tick = None;
            while let Ok(1..) = reader.read_until(b'\n', &mut buf) {
                let msg = String::from_utf8_lossy(&buf);
                if msg.starts_with("[Parsed_showinfo_") {
                    if let Some((_, rest)) = msg.split_once("config in time_base: ") {
                        tick = rest
                            .split(',')
                            .next()
                            .and_then(|t| t.split_once('/'))
                            .and_then(|(x, y)| {
                                Some(x.parse::<f64>().ok()? / y.parse::<f64>().ok()?)
                            });
                    }
                    if let Some((_, rest)) = msg.split_once(" pts_time:") {
                        let seconds = msg
                            .split_once(" pts:")
                            .and_then(|(_, t)| t.split_whitespace().next()?.parse::<i64>().ok())
                            .zip(tick)
                            .map(|(v, scale)| v as f64 * scale)
                            .or_else(|| rest.split_whitespace().next()?.parse::<f64>().ok());
                        if let Some(s) = seconds.filter(|s| s.is_finite()) {
                            let us = (s * 1e6).round() as u64;
                            if tx.send(us).is_err() {
                                break;
                            }
                        } else {
                            break;
                        }
                    }
                }
                buf.clear()
            }
        });
        Ok(Self {
            child,
            file: file.to_path_buf(),
            duration,
            revision,
            w,
            h,
            index: 0,
            stamps,
            cache: VecDeque::new(),
            cursor: 0,
        })
    }
    fn next(&mut self) -> io::Result<Option<Packet>> {
        let mut pic = RgbaImage::new(self.w, self.h);
        let reader = self
            .child
            .stdout
            .as_mut()
            .ok_or(io::ErrorKind::BrokenPipe)?;
        if reader.read(&mut pic.as_mut()[..1])? == 0 {
            return if self.child.wait()?.success() {
                Ok(None)
            } else {
                Err(io::ErrorKind::InvalidData.into())
            };
        }
        reader.read_exact(&mut pic.as_mut()[1..])?;
        let stamp = Stamp {
            id: self.index + 1,
            us: self
                .stamps
                .recv_timeout(std::time::Duration::from_secs(2))
                .map_err(|_| io::ErrorKind::InvalidData)?,
            revision: self.revision,
        };
        self.index += 1;
        Ok(Some(Packet { pic, stamp }))
    }
    pub fn recent(&self, stamp: Stamp) -> impl Iterator<Item = &Packet> {
        self.cache
            .iter()
            .take(self.cursor)
            .filter(move |q| stamp.us.saturating_sub(q.stamp.us) < 350000)
    }
    pub fn select(&mut self, delta: i32) -> io::Result<Option<&Packet>> {
        let desired = self.cursor.saturating_add_signed(delta.signum() as isize);
        if self.cache.is_empty() || desired >= self.cache.len() {
            let Some(packet) = self.next()? else {
                return Ok(None);
            };
            let max_frames = (64 * 1024 * 1024 / packet.pic.len()).clamp(1, 60);
            if self.cache.len() >= max_frames {
                self.cache.pop_front();
            }
            self.cache.push_back(packet);
            self.cursor = self.cache.len() - 1;
        } else {
            self.cursor = desired
        }
        Ok(self.cache.get(self.cursor))
    }
    pub fn current(&self) -> Option<&Packet> {
        self.cache.get(self.cursor)
    }
    pub fn duration_us(&self) -> Option<u64> {
        self.duration
    }

    fn select_nearest(&mut self, us: u64) -> bool {
        let Some((index, _)) = self
            .cache
            .iter()
            .enumerate()
            .min_by_key(|(_, p)| p.stamp.us.abs_diff(us))
        else {
            return false;
        };
        self.cursor = index;
        true
    }

    /// Position the next zero-delta read. Cached seeks keep the decoder alive.
    /// Cold seeks decode a short pre-roll for temporal scene confirmation.
    pub fn seek_us(&mut self, us: u64) -> io::Result<()> {
        let us = self.duration.map_or(us, |d| us.min(d));
        if let (Some(first), Some(last)) = (self.cache.front(), self.cache.back())
            && (first.stamp.us..=last.stamp.us).contains(&us)
        {
            self.select_nearest(us);
            return Ok(());
        }
        // Normal playback follows nearby presentation times. Continue the
        // existing stream instead of launching a decoder for every progress tick.
        if let Some(last) = self.cache.back()
            && us > last.stamp.us
            && us - last.stamp.us <= 240_000
        {
            self.cursor = self.cache.len() - 1;
            while let Some(packet) = self.select(1)? {
                if packet.stamp.us >= us {
                    break;
                }
            }
            self.select_nearest(us);
            return Ok(());
        }
        let mut start = us.saturating_sub(100_000);
        loop {
            let mut new = Self::start(
                &self.file,
                self.w,
                self.h,
                self.duration,
                start,
                self.revision + 1,
            )?;
            while let Some(q) = new.select(1)? {
                if q.stamp.us >= us {
                    break;
                }
            }
            if new.select_nearest(us) {
                *self = new;
                return Ok(());
            }
            if start == 0 {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    i18n::no_video_frames(),
                ));
            }
            // Seek past an unusually long final frame or an imprecise seek point.
            start = start.saturating_sub(us.saturating_sub(start).max(500_000));
        }
    }

    pub fn can_rewind(&self) -> bool {
        self.cursor > 0
    }
}
impl Drop for Video {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
