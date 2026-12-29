//! Route app-owned media, lab and capture sources to the same analysis session.
use crate::{
    application::Options,
    presentation::{LiveFrame, Timing},
    render::{Preview, preview, recorded},
};
use geometry::Trace;
use image::RgbaImage;
use lastwar::{
    event_ricochet::laboratory::Trial,
    journal::{self, Snapshot},
    session::Engine,
    targeting::Policy,
};
use offline_media::Video;
use runtime::{Format, Frame, Session, Stamp};
use std::{path::Path, sync::Arc};

fn frame(pic: &RgbaImage) -> Frame<'_> {
    let (w, h) = pic.dimensions();
    Frame::new(pic, w as _, h as _, w as usize * 4, 4, Format::Rgba)
        .expect("a decoded frame must have positive dimensions")
}

fn run(
    pic: &RgbaImage,
    time: Option<Stamp>,
    engine: &mut Engine,
    live: bool,
) -> (Option<Trace>, u128) {
    let start = std::time::Instant::now();
    let f = frame(pic);
    let trace = match time {
        Some(s) if engine.stamp() == Some(s) => engine.refresh(),
        Some(s) => engine.process(
            f,
            s,
            if live {
                f.rect()
            } else {
                lastwar::client_area(f)
            },
        ),
        None => {
            let sample = lastwar::detect(f);
            engine.reset();
            engine.kind = sample.kind;
            sample
                .board
                .and_then(|b| engine.update(b, Stamp::default()))
        }
    };
    (trace, start.elapsed().as_micros())
}

pub enum Source {
    Image(Arc<RgbaImage>),
    Video(Video),
    Dump(Vec<Snapshot>, usize),
    Lab(Trial),
    Window(Box<dyn ricochet_platform::FrameSource>),
}
impl Source {
    pub fn is_video(path: &Path) -> bool {
        path.extension()
            .and_then(|s| s.to_str())
            .is_some_and(|ext| {
                ["mp4", "mkv", "webm", "mov"]
                    .iter()
                    .any(|e| ext.eq_ignore_ascii_case(e))
            })
    }
    pub fn open(path: &Path) -> Result<Self, String> {
        let ext = path
            .extension()
            .unwrap_or_default()
            .to_string_lossy()
            .to_ascii_lowercase();
        if ext == "zip" || path.is_dir() {
            let r = journal::replay(path, true).map_err(|e| format!("转储读取失败 · {e}"))?;
            if r.paths == 0 || r.snapshots.is_empty() || r.mismatches != 0 {
                return Err(format!("{} 条轨迹，{} 条不一致", r.paths, r.mismatches));
            }
            Ok(Self::Dump(r.snapshots, 0))
        } else if Self::is_video(path) {
            Video::open(path)
                .map(Self::Video)
                .map_err(|e| format!("FFmpeg · {e}"))
        } else {
            image::open(path)
                .map(|i| Self::Image(Arc::new(i.into_rgba8())))
                .map_err(|e| e.to_string())
        }
    }
    pub fn frame(
        &mut self,
        engine: &mut lastwar::session::Engine,
        delta: i32,
        policy: Policy,
        lines: bool,
    ) -> Result<Option<Preview>, String> {
        let options = Options {
            policy,
            lines,
            shots: lines,
            hide_when_firing: false,
            advice: lines,
            positions: lines && engine.positions,
            preview: true,
            targets: lines,
            walls: false,
        };
        self.analyze(engine, delta, options)
    }
    pub fn analyze(
        &mut self,
        engine: &mut Engine,
        delta: i32,
        options: Options,
    ) -> Result<Option<Preview>, String> {
        self.analyze_mode(engine, delta, options, false)
    }
    /// A native video already displays its decoded frame. Keep only logical marks
    /// in that case, never send a second decoded image through the view tree.
    pub fn analyze_mode(
        &mut self,
        engine: &mut Engine,
        delta: i32,
        options: Options,
        annotations: bool,
    ) -> Result<Option<Preview>, String> {
        self.analyze_timed(engine, delta, options, annotations, None)
    }

    pub(crate) fn analyze_timed(
        &mut self,
        engine: &mut Engine,
        delta: i32,
        options: Options,
        annotations: bool,
        timing: Option<&mut Timing>,
    ) -> Result<Option<Preview>, String> {
        engine.configure(options.policy, options.advice, options.positions);
        let mut out = match self {
            Self::Image(pic) => {
                let (trace, micros) = run(pic, None, engine, false);
                preview(
                    pic.as_ref().clone(),
                    pic.dimensions(),
                    engine,
                    trace.as_ref(),
                    options,
                    micros,
                    false,
                )
            }
            Self::Dump(list, index) => {
                *index = index
                    .saturating_add_signed(delta as isize)
                    .min(list.len() - 1);
                let mut out = recorded(&list[*index], options);
                out.label = format!(
                    "转储   {} / {}   ·   {:.3} s",
                    *index + 1,
                    list.len(),
                    list[*index].us as f64 / 1e6
                );
                out
            }
            Self::Lab(trial) => crate::lab::preview(trial, engine, delta, options),
            Self::Video(v) => {
                let Some(p) = v.select(delta).map_err(|e| e.to_string())? else {
                    return Ok(None);
                };
                let stamp = p.stamp;
                if engine
                    .stamp()
                    .is_none_or(|prev| prev.id > stamp.id || prev.revision != stamp.revision)
                {
                    engine.reset();

                    for old in v.recent(stamp) {
                        let f = frame(&old.pic);
                        engine.process(f, old.stamp, lastwar::client_area(f));
                    }
                }
                let pic = &v.current().ok_or("找不到当前画面")?.pic;
                let (trace, micros) = run(pic, Some(stamp), engine, false);
                preview(
                    if annotations {
                        RgbaImage::default()
                    } else {
                        pic.clone()
                    },
                    pic.dimensions(),
                    engine,
                    trace.as_ref(),
                    options,
                    micros,
                    annotations,
                )
            }
            Self::Window(w) => {
                let Some(mut p) = w.latest() else {
                    if w.closed() {
                        return Err(w
                            .failure()
                            .unwrap_or_else(|| "窗口已关闭或采集已停止".into()));
                    }
                    return Ok(None);
                };
                let dimensions = p.pic().dimensions();
                let bounds = p.placement();
                if dimensions != (bounds.width, bounds.height)
                    || dimensions.0 == 0
                    || dimensions.1 == 0
                {
                    return Ok(None);
                }
                let (trace, micros) = run(p.pic(), Some(p.stamp()), engine, true);
                let input = LiveFrame {
                    captured: p.captured(),
                    stamp: p.stamp(),
                    placement: bounds,
                    readback: p.readback(),
                    source: trace.as_ref(),
                    analysis_us: micros,
                };
                let mut detached;
                let timing = match timing {
                    Some(t) => t,
                    None => {
                        detached = Timing::default();
                        &mut detached
                    }
                };
                let mut result = timing.render(input, engine, options);
                if options.preview {
                    result.pic = p.take_pixels();
                }
                result
            }
        };
        if let Some(p) = self.position() {
            out.position = p
        }
        Ok(Some(out))
    }
    pub fn pause(&self) {
        if let Self::Window(w) = self {
            w.pause()
        }
    }
    pub fn position(&self) -> Option<(usize, usize)> {
        match self {
            Self::Dump(s, i) => Some((*i, s.len())),
            _ => None,
        }
    }
}
