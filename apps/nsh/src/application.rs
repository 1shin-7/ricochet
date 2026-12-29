//! Session coordinator for desktop clients.
pub mod capture;
use crate::Preview;
use crate::lab::{self, Input};
use crate::presentation::Layer;
use lastwar::event_ricochet::laboratory::{COURSES, Trial};
use lastwar::targeting::Policy;
pub use ricochet_platform::{Target, WindowBackend};
use std::path::PathBuf;
pub type Id = u64;
pub const REPLAY: Id = 1;
pub const LAB: Id = 2;
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Options {
    pub policy: Policy,
    pub lines: bool,
    pub shots: bool,
    pub hide_when_firing: bool,
    pub advice: bool,
    pub positions: bool,
    pub preview: bool,
    pub targets: bool,
    pub walls: bool,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            policy: Policy::default(),
            lines: true,
            shots: true,
            hide_when_firing: false,
            advice: true,
            positions: true,
            preview: false,
            targets: true,
            walls: false,
        }
    }
}
pub enum Command {
    Scan(u64),
    Start(Target),
    Play(Id, bool),
    Stop(Id),
    Open(PathBuf),
    Inspect(PathBuf),
    Course(usize),
    Trial(Input),
    Step(Id, i32),
    Seek(Id, usize),
    SeekTime(Id, u64),
    Settings(Id, Options),
    Defaults(Options),
    Save(Id, PathBuf),
    SaveAt(Id, PathBuf, u64),
}
#[derive(Clone, Debug, PartialEq)]
pub struct Status {
    pub duration_us: Option<u64>,
    pub name: String,
    pub playing: bool,
    pub can_step: bool,
    pub can_rewind: bool,
    pub can_export: bool,
    pub can_seek: bool,
    pub live: bool,
    pub closed: bool,
    pub options: Options,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Cue {
    pub index: usize,
    pub us: u64,
    pub label: String,
}
pub enum Event {
    Timeline(Id, Vec<Cue>),
    Processes(Result<Vec<u32>, String>),
    Scanned(u64, Result<capture::Catalog, String>),
    Status(Id, Status),
    Frame(Id, Preview),
    Layer(Id, Arc<Layer>),
    Notice(Id, String),
    AnalysisError(String),
    Error(Id, String),
}

use crate::Source;
use lastwar::{journal::Snapshot, session::Engine};
use runtime::host::Host;
use std::{
    sync::{
        Arc, Mutex,
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    thread,
    time::{Duration, Instant},
};

use lastwar::instance::{GAME_ID, Instance};
/// Consecutive slider updates supersede one another. A step, play or export
/// command remains an ordering boundary and cannot be swallowed by a drag.
#[derive(Default)]
struct Mailbox {
    frame_pending: std::sync::atomic::AtomicBool,
    queue: Mutex<Option<std::collections::VecDeque<Command>>>,
    wake: std::sync::Condvar,
}
impl Mailbox {
    fn open() -> Self {
        Self {
            queue: Mutex::new(Some(Default::default())),
            frame_pending: Default::default(),
            wake: Default::default(),
        }
    }
    fn try_send(&self, c: Command) -> Result<(), ()> {
        let mut guard = self.queue.lock().unwrap();
        let queue = guard.as_mut().ok_or(())?;
        if let Some(last) = queue.back_mut()
            && matches!(
                (&*last, &c),
                (Command::Seek(..), Command::Seek(..))
                    | (
                        Command::Trial(Input::Aim(_) | Input::Degrees(_)),
                        Command::Trial(Input::Aim(_) | Input::Degrees(_))
                    )
                    | (Command::SeekTime(..), Command::SeekTime(..))
                    | (Command::Settings(..), Command::Settings(..))
            )
        {
            *last = c;
            return Ok(());
        }
        if queue.len() >= 64 {
            return Err(());
        }
        queue.push_back(c);
        self.wake.notify_one();
        Ok(())
    }
    fn frame_ready(&self) {
        let _guard = self.queue.lock().unwrap();
        self.frame_pending
            .store(true, std::sync::atomic::Ordering::Release);
        self.wake.notify_one();
    }
    fn recv_timeout(&self, timeout: Duration) -> Result<Command, RecvTimeoutError> {
        let guard = self.queue.lock().unwrap();
        let (mut guard, _) = self
            .wake
            .wait_timeout_while(guard, timeout, |q| {
                q.as_ref().is_some_and(|items| items.is_empty())
                    && !self
                        .frame_pending
                        .load(std::sync::atomic::Ordering::Acquire)
            })
            .unwrap();
        if let Some(cmd) = guard
            .as_mut()
            .ok_or(RecvTimeoutError::Disconnected)?
            .pop_front()
        {
            return Ok(cmd);
        }
        self.frame_pending
            .store(false, std::sync::atomic::Ordering::Release);
        Err(RecvTimeoutError::Timeout)
    }
    fn closed(&self) -> bool {
        self.queue.lock().unwrap().is_none()
    }
}
struct Commands(Arc<Mailbox>);
impl Drop for Commands {
    fn drop(&mut self) {
        self.0.queue.lock().unwrap().take();
        self.0.wake.notify_one();
    }
}
#[derive(Default)]
struct Publications {
    signal: Arc<FrameSignal>,
    preview: Option<Preview>,
    layer: Option<Arc<Layer>>,
}
struct Session {
    commands: Commands,
    changes: Receiver<Event>,
    frame: Arc<Mutex<Publications>>,
    closed: Status,
}
struct State {
    sessions: Host<Session>,
    defaults: Options,
    pending: Vec<Event>,
}
impl State {
    fn route(&mut self, key: Id, command: Command) {
        if let Some(handle) = self.sessions.current(key) {
            let session = self.sessions.get(handle).unwrap();
            if session.commands.0.try_send(command).is_err() {
                self.pending
                    .push(Event::Error(key, i18n::session_busy_try_again().into()))
            }
        } else if matches!(command, Command::Save(..) | Command::SaveAt(..)) {
            self.pending
                .push(Event::Error(key, i18n::open_trajectory_first().into()))
        }
    }
    fn discard(&mut self, id: Id) {
        self.pending.retain(|e| !matches!(e,Event::Status(k,_)|Event::Notice(k,_)|Event::Error(k,_)|Event::Timeline(k,_)|Event::Frame(k,_) if *k==id));
    }
}
struct Discovery {
    backend: Arc<dyn WindowBackend>,
    requests: Sender<u64>,
    events: Receiver<Event>,
}
impl Discovery {
    fn start(backend: Arc<dyn WindowBackend>, interval: Duration) -> Self {
        let (requests, rx) = mpsc::channel();
        let (tx, events) = mpsc::channel();
        let service = backend.clone();
        let interval = interval.max(Duration::from_millis(10));
        thread::spawn(move || {
            let processes = || {
                service.processes().map(|mut ids| {
                    ids.sort_unstable();
                    ids.dedup();
                    ids
                })
            };
            let mut previous = None;
            loop {
                let request = if previous.is_none() {
                    None
                } else {
                    match rx.recv_timeout(interval) {
                        Ok(serial) => Some(serial),
                        Err(RecvTimeoutError::Timeout) => None,
                        Err(RecvTimeoutError::Disconnected) => break,
                    }
                };
                let snapshot = processes();
                if previous.as_ref() != Some(&snapshot) {
                    previous = Some(snapshot.clone());
                    if tx.send(Event::Processes(snapshot.clone())).is_err() {
                        break;
                    }
                }
                if let Some(serial) = request {
                    let result = snapshot.and_then(|processes| {
                        let windows = service.scan(&processes)?;
                        Ok(capture::Catalog { processes, windows })
                    });
                    if tx.send(Event::Scanned(serial, result)).is_err() {
                        break;
                    }
                }
            }
        });
        Self {
            backend,
            requests,
            events,
        }
    }
}

/// A single outstanding wake covers every layer published before the next UI drain.
#[derive(Default)]
pub struct FrameSignal(Mutex<(bool, Option<std::task::Waker>)>);
impl FrameSignal {
    fn publish(&self) {
        let wake = {
            let mut state = self.0.lock().unwrap();
            state.0 = true;
            state.1.take()
        };
        if let Some(wake) = wake {
            wake.wake()
        }
    }
    pub async fn next(&self) {
        std::future::poll_fn(|cx| {
            let mut state = self.0.lock().unwrap();
            if std::mem::take(&mut state.0) {
                return std::task::Poll::Ready(());
            }
            state.1 = Some(cx.waker().clone());
            std::task::Poll::Pending
        })
        .await
    }
}
pub struct Client {
    pub frames: Arc<FrameSignal>,
    state: Mutex<State>,
    discovery: Option<Discovery>,
}
impl Client {
    /// Only media and laboratory sources are available offline.
    pub fn offline() -> Self {
        Self {
            frames: Default::default(),
            state: Mutex::new(State {
                sessions: Host::default(),
                defaults: Options::default(),
                pending: vec![],
            }),
            discovery: None,
        }
    }
    pub fn with_backend(backend: impl WindowBackend, process_interval: Duration) -> Self {
        Self::online(Arc::new(backend), process_interval)
    }
    pub fn online(backend: Arc<dyn WindowBackend>, process_interval: Duration) -> Self {
        Self {
            discovery: Some(Discovery::start(backend, process_interval)),
            ..Self::offline()
        }
    }
    pub fn send(&self, c: Command) {
        let mut state = self.state.lock().unwrap();
        let (id, name, live, playing) = match &c {
            Command::Scan(request) => {
                if self
                    .discovery
                    .as_ref()
                    .is_none_or(|d| d.requests.send(*request).is_err())
                {
                    state.pending.push(Event::Scanned(
                        *request,
                        Err(i18n::window_scan_unavailable().into()),
                    ));
                }
                return;
            }
            Command::Defaults(o) => {
                state.defaults = *o;
                return;
            }
            Command::Course(i) => (
                LAB,
                COURSES
                    .get(*i)
                    .map_or(i18n::unknown_level(), |c| i18n::course(c.0, c.1))
                    .to_owned(),
                false,
                Trial::new(*i).is_some_and(|trial| trial.period_us() > 0),
            ),
            Command::Open(p) | Command::Inspect(p) => (
                REPLAY,
                p.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
                false,
                false,
            ),
            Command::Start(t) if self.discovery.is_none() => {
                state.pending.push(Event::Error(
                    t.id,
                    i18n::offline_capture_unavailable().into(),
                ));
                return;
            }
            Command::Start(t) => (t.id, format!("{}  ·  PID {}", t.title, t.pid), true, true),
            Command::Stop(id) => {
                if let Some(handle) = state.sessions.current(*id)
                    && let Ok(s) = state.sessions.detach(handle)
                {
                    state.discard(*id);
                    state.pending.push(Event::Status(*id, s.closed));
                }
                return;
            }
            Command::Trial(_) => return state.route(LAB, c),
            Command::Step(id, _)
            | Command::Seek(id, _)
            | Command::SeekTime(id, _)
            | Command::Play(id, _)
            | Command::Settings(id, _)
            | Command::Save(id, _)
            | Command::SaveAt(id, _, _) => return state.route(*id, c),
        };
        if let Some(old) = state.sessions.current(id) {
            if live {
                state
                    .pending
                    .push(Event::Notice(id, i18n::window_already_added().into()));
                return;
            }
            let _ = state.sessions.detach(old);
        }
        state.discard(id);
        let options = state.defaults;
        let status = Status {
            name,
            playing,
            live,
            closed: false,
            options,
            can_export: false,
            can_step: false,
            can_seek: false,
            can_rewind: false,
            duration_us: None,
        };
        let closed = Status {
            playing: false,
            closed: true,
            ..status.clone()
        };
        state.pending.push(Event::Status(id, status.clone()));
        let backend = self.discovery.as_ref().map(|d| d.backend.clone());
        let signal = self.frames.clone();
        if let Err(e) = state.sessions.mount(Some(id), GAME_ID, move |handle| {
            let rx = Arc::new(Mailbox::open());
            let commands = Commands(rx.clone());
            let (tx, changes) = mpsc::channel();
            let frame = Arc::new(Mutex::new(Publications {
                signal,
                ..Default::default()
            }));
            let slot = frame.clone();
            thread::spawn(move || {
                if rx.closed() {
                    return;
                }
                let annotations = matches!(&c, Command::Inspect(_));
                if let Err(e) = open(c, backend.as_deref())
                    .and_then(|source| serve(handle, source, annotations, status, rx, &tx, slot))
                {
                    let _ = tx.send(if annotations {
                        Event::AnalysisError(e)
                    } else {
                        Event::Error(id, e)
                    });
                }
            });
            Some(Session {
                commands,
                changes,
                frame,
                closed,
            })
        }) {
            state
                .pending
                .push(Event::Error(id, i18n::session_start_failed(e)))
        }
    }
    pub fn poll(&self) -> Vec<Event> {
        let mut state = self.state.lock().unwrap();
        let mut events = std::mem::take(&mut state.pending);
        if let Some(discovery) = &self.discovery {
            events.extend(discovery.events.try_iter())
        }
        let mut remove = vec![];
        for e in state.sessions.entries() {
            let s = &e.session;
            loop {
                match s.changes.try_recv() {
                    Ok(ev) => events.push(ev),
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        remove.push(e.id);
                        break;
                    }
                }
            }
            let (layer, preview) = {
                let mut f = s.frame.lock().unwrap();
                (f.layer.take(), f.preview.take())
            };
            if let Some(layer) = layer {
                events.push(Event::Layer(e.id.slot, layer));
            }
            if let Some(frame) = preview {
                events.push(Event::Frame(e.id.slot, frame))
            }
        }
        for handle in remove {
            if let Ok(s) = state.sessions.detach(handle) {
                events.push(Event::Status(handle.slot, s.closed))
            }
        }
        events
    }
}

fn open(cmd: Command, backend: Option<&dyn WindowBackend>) -> Result<Source, String> {
    match cmd {
        Command::Open(p) | Command::Inspect(p) => Source::open(&p),
        Command::Course(i) => Trial::new(i)
            .map(Source::Lab)
            .ok_or_else(|| i18n::unknown_level().into()),
        Command::Start(t) => backend
            .ok_or(i18n::window_capture_unavailable())?
            .open_target(&t)
            .map(Source::Window),
        _ => Err(i18n::unsupported_source_on_this_platform().into()),
    }
}
fn timeline(list: &[Snapshot]) -> Vec<Cue> {
    let mut cues = vec![];
    for (index, s) in list.iter().enumerate() {
        let label = if s.layers.shot_id != 0
            && (index == 0 || list[index - 1].layers.shot_id != s.layers.shot_id)
        {
            i18n::fire()
        } else if index == 0 {
            i18n::first_frame()
        } else if index + 1 == list.len() {
            i18n::last_frame()
        } else {
            let prev = &list[index - 1];
            if !Arc::ptr_eq(&s.scene, &prev.scene) {
                i18n::scene_changed()
            } else if s.targets.len() != prev.targets.len() {
                i18n::targets_changed()
            } else if s.release.is_some_and(|w| w.3) && !prev.release.is_some_and(|w| w.3) {
                i18n::release_now()
            } else if s.trace.target != prev.trace.target {
                i18n::first_target_changed()
            } else if s.trace.faces.first() != prev.trace.faces.first() {
                i18n::first_impact_changed()
            } else {
                continue;
            }
        };
        cues.push(Cue {
            index,
            us: s.us.max(0) as u64,
            label: label.to_owned(),
        })
    }
    cues
}
fn export(
    engine: &Engine,
    history: &crate::history::History,
    source: &Source,
    projection: Option<(runtime::Stamp, u64)>,
    path: PathBuf,
) -> Result<(), String> {
    use lastwar::export::{SnapshotLayers, snapshot_with_layers};
    use std::io::Write;
    let mut layers = SnapshotLayers::from(engine);
    // Reproduce the displayed projection only on export. No additional path
    // allocation, pixel retention or solver pass on the live capture thread.
    let presented = projection
        .filter(|(stamp, _)| engine.stamp() == Some(*stamp))
        .and_then(|(_, us)| engine.projected_trace(us));
    layers.presented = presented.as_ref();
    if let Source::Lab(t) = source {
        layers.touch = t.contact();
        layers.shot = t
            .shot()
            .filter(|shot| t.us < shot.end())
            .map(|shot| (lab::frame_of(shot.start()) as u64 + 1, &shot.prediction));
    }
    let bytes = snapshot_with_layers(engine, &history.events(), layers)
        .map_err(|_| i18n::no_exportable_prediction())?;
    let mut f = std::fs::File::create_new(path).map_err(|e| i18n::archive_create_failed(e))?;
    f.write_all(&bytes)
        .and_then(|_| f.flush())
        .map_err(|e| i18n::archive_write_failed(e))
}
fn serve(
    handle: runtime::host::Lease,
    mut src: Source,
    annotations: bool,
    mut status: Status,
    rx: Arc<Mailbox>,
    tx: &Sender<Event>,
    slot: Arc<Mutex<Publications>>,
) -> Result<(), String> {
    let id = handle.id().slot;
    if rx.closed() {
        return Ok(());
    }
    let mut history = crate::history::History::new(handle.id());
    let mut presentation = crate::presentation::Timing::default();
    let mut projection = None;
    let notified = if let Source::Window(w) = &mut src {
        let mailbox = Arc::downgrade(&rx);
        w.set_waker(Arc::new(move || {
            if let Some(rx) = mailbox.upgrade() {
                rx.frame_ready()
            }
        }))
    } else {
        false
    };
    let problem = |e| i18n::invalid_session_state(e);
    let mut instance = Instance::new(handle, status.live).map_err(problem)?;
    let mut published = None;
    if let Source::Dump(list, _) = &src {
        let _ = tx.send(Event::Timeline(id, timeline(list)));
    }
    let mut refresh = true;
    let mut next = Instant::now();
    let mut lab_clock = None;
    let mut step = 0;
    let mut last_us = 0;
    let mut last_ui = Instant::now() - Duration::from_secs(1);
    let mut eof = false;
    while instance.active() && !rx.closed() {
        if let Source::Window(w) = &src
            && w.closed()
        {
            return Err(w.failure().unwrap_or_else(|| i18n::window_closed().into()));
        }
        if status.live && status.playing && Instant::now() >= next {
            refresh = true
        }
        if refresh {
            let started = Instant::now();
            if let Source::Lab(trial) = &mut src {
                // Pointer moves can arrive faster than a timeout. Every render
                // advances the course from its last observed pose.
                lab::tick(trial, &mut status.playing, &mut lab_clock, started);
            }
            let deliver = !status.live
                || last_ui.elapsed()
                    >= Duration::from_millis(if status.options.preview { 33 } else { 150 });
            let previous = instance.published();
            let output = instance
                .evaluate(
                    |engine| {
                        src.analyze_timed(
                            engine,
                            step,
                            Options {
                                preview: deliver && status.options.preview,
                                ..status.options
                            },
                            annotations,
                            Some(&mut presentation),
                        )
                    },
                    |stamp, module, handler| history.selected(stamp, module, handler),
                )
                .map_err(problem)??;
            let engine = instance.snapshot();
            let mut interval = Duration::from_millis(if notified { 250 } else { 3 });
            if let Some(mut frame) = output {
                projection = frame
                    .layer
                    .as_ref()
                    .and_then(|layer| layer.timing.as_ref())
                    .filter(|m| m.compensation_us > 0)
                    .and_then(|m| engine.stamp().map(|stamp| (stamp, m.compensation_us)));
                if let Some(stamp) = engine.stamp() {
                    history.record(stamp, engine, &frame, Some(stamp) != previous);
                }
                status.can_export = engine
                    .last
                    .as_ref()
                    .is_some_and(|b| b.aim.is_some() && b.ammo != Some(0));
                if !status.live {
                    let gap = match &src {
                        Source::Dump(list, index) => list
                            .get(index + 1)
                            .map(|s| (s.us - list[*index].us).max(0) as u64)
                            .unwrap_or(0),
                        Source::Video(_) => {
                            if last_us == 0 {
                                16_667
                            } else {
                                frame.us.saturating_sub(last_us)
                            }
                        }
                        _ => 16_667,
                    };
                    last_us = frame.us;
                    interval = Duration::from_micros(gap.clamp(1000, 1_000_000));
                }
                let mut publications = slot.lock().unwrap();
                let signal = publications.signal.clone();
                if let Some(layer) = frame.layer.as_ref() {
                    if let Some(old) = publications.layer.take() {
                        old.superseded();
                    }
                    layer.published();
                    publications.layer = if frame.pic.is_empty() {
                        frame.layer.take()
                    } else {
                        frame.layer.clone()
                    };
                }
                if deliver {
                    publications.preview = Some(frame);
                    last_ui = Instant::now()
                }
                drop(publications);
                signal.publish();
                eof = false;
            } else if matches!(src, Source::Video(_)) {
                eof = true;
                status.playing = false;
                let _ = tx.send(Event::Notice(id, i18n::end_of_video().into()));
            }
            if src.position().is_some_and(|(i, n)| i + 1 == n) {
                status.playing = false
            }
            next = started + interval;
            refresh = false;
            step = 0;
        }
        status.can_step = !matches!(src, Source::Image(_))
            && !status.live
            && !eof
            && src.position().is_none_or(|(i, n)| i + 1 < n);
        status.can_rewind = match &src {
            Source::Lab(t) => t.us > 0,
            Source::Dump(_, i) => *i > 0,
            Source::Video(v) => v.can_rewind(),
            _ => false,
        };
        status.duration_us = match &src {
            Source::Lab(t) => Some(t.duration_us()),
            Source::Video(v) => v.duration_us(),
            _ => None,
        };
        status.can_seek =
            status.duration_us.is_some() || matches!(src, Source::Lab(_) | Source::Dump(..));
        if published.as_ref() != Some(&status) {
            if tx.send(Event::Status(id, status.clone())).is_err() {
                break;
            }
            published = Some(status.clone());
        }
        let wait = if status.playing {
            next.saturating_duration_since(Instant::now())
        } else {
            Duration::from_millis(250)
        };
        match rx.recv_timeout(wait) {
            Err(RecvTimeoutError::Disconnected) | Ok(Command::Stop(_)) => break,
            Err(RecvTimeoutError::Timeout) => {
                if status.playing {
                    if !matches!(src, Source::Lab(_)) {
                        step = 1;
                    }
                    refresh = true;
                }
            }
            Ok(Command::Trial(input)) => {
                if let Source::Lab(t) = &mut src {
                    if matches!(input, Input::Reset | Input::Release(_)) {
                        lab_clock = None;
                    }
                    instance
                        .evaluate(
                            |engine| lab::input(t, engine, input, &mut status.playing),
                            |stamp, module, handler| history.selected(stamp, module, handler),
                        )
                        .map_err(problem)?;
                    refresh = true;
                }
            }
            Ok(Command::Settings(_, mut o)) => {
                o.policy.limit = o.policy.limit.min(lastwar::targeting::MAX_REFLECTIONS);
                status.options = o;
                refresh = !status.live || status.playing;
                if !o.preview && status.live {
                    slot.lock().unwrap().preview = None
                }
            }
            Ok(Command::Play(_, play)) => {
                lab_clock = None;
                if let Source::Lab(t) = &mut src
                    && play
                    && (t.us >= t.duration_us() || t.complete())
                {
                    t.seek(0);
                    refresh = true;
                }
                status.playing = !annotations && play && (status.live || status.can_step);
                if status.live {
                    if status.playing {
                        instance.resume().map_err(problem)?;
                    } else {
                        instance.pause();
                    }
                }
                if !status.playing {
                    slot.lock().unwrap().layer = None;
                    src.pause()
                } else {
                    next = Instant::now()
                }
            }
            Ok(Command::Step(_, delta)) if !status.live => {
                status.playing = false;
                step = delta.signum();
                refresh = true;
            }
            Ok(Command::SeekTime(_, us)) => {
                if let Source::Video(v) = &mut src {
                    status.playing = false;
                    match v.seek_us(us) {
                        Ok(()) => {
                            last_us = 0;
                            refresh = true;
                        }
                        Err(e) if annotations => return Err(i18n::seek_failed(e)),
                        Err(e) => {
                            let _ = tx.send(Event::Error(id, i18n::seek_failed(e)));
                        }
                    }
                }
            }
            Ok(Command::Seek(_, index)) => {
                status.playing = false;
                match &mut src {
                    Source::Dump(list, i) => *i = index.min(list.len() - 1),
                    Source::Lab(t) => t.seek(lab::time_of(index)),
                    _ => continue,
                }
                refresh = true;
            }
            Ok(Command::SaveAt(_, _, us))
                if instance.snapshot().stamp().is_none_or(|s| s.us != us) =>
            {
                let _ = tx.send(Event::Error(id, i18n::frame_changed_export_again().into()));
            }
            Ok(Command::Save(_, path) | Command::SaveAt(_, path, _)) => {
                status.playing = false;
                src.pause();
                if status.live {
                    instance.pause();
                }
                let result = match export(instance.snapshot(), &history, &src, projection, path) {
                    Ok(()) => Event::Notice(id, i18n::analysis_frame_exported().into()),
                    Err(e) => Event::Error(id, e),
                };
                let _ = tx.send(result);
            }
            _ => {}
        }
    }
    src.pause();
    Ok(())
}

#[cfg(test)]
mod wake_tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::task::{Context, Wake, Waker};

    #[derive(Default)]
    struct Count(AtomicUsize);
    impl Wake for Count {
        fn wake(self: Arc<Self>) {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
    }

    #[test]
    fn frame_burst_wakes_once_and_commands_keep_priority() {
        let signal = FrameSignal::default();
        let count = Arc::new(Count::default());
        let waker = Waker::from(count.clone());
        let mut cx = Context::from_waker(&waker);
        let mut poll = std::pin::pin!(signal.next());
        assert!(poll.as_mut().poll(&mut cx).is_pending());
        for _ in 0..100 {
            signal.publish()
        }
        assert_eq!(count.0.load(Ordering::Relaxed), 1);
        assert!(poll.as_mut().poll(&mut cx).is_ready());
        let mut next = std::pin::pin!(signal.next());
        assert!(next.as_mut().poll(&mut cx).is_pending());
        signal.publish();
        assert!(next.as_mut().poll(&mut cx).is_ready());
        assert_eq!(count.0.load(Ordering::Relaxed), 2);

        let mailbox = Mailbox::open();
        mailbox.frame_ready();
        mailbox.try_send(Command::Stop(7)).unwrap();
        assert!(matches!(
            mailbox.recv_timeout(Duration::ZERO),
            Ok(Command::Stop(7))
        ));
        assert!(mailbox.frame_pending.load(Ordering::Acquire));
        assert!(matches!(
            mailbox.recv_timeout(Duration::ZERO),
            Err(RecvTimeoutError::Timeout)
        ));
        assert!(!mailbox.frame_pending.load(Ordering::Acquire));
    }
}
