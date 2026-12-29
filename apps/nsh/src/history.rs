//! Bounded snapshot context. Keep only values, never capture buffers, titles or paths.
//! JSON encoding and compression only run on explicit export.
use crate::{
    Preview,
    presentation::{Feedback, LostAt, Measurement},
};
use diagnostics::Envelope;
use geometry::V;
use lastwar::{
    Kind, Transform,
    layers::LayerId,
    session::{Engine, ShotSnapshot},
    targeting::Policy,
};
use runtime::{
    Stamp,
    host::InstanceId,
    scene::{Layer, SceneEvent},
};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, VecDeque},
    sync::Arc,
};

const CAPACITY: usize = 512;
enum Record {
    Frame {
        width: u32,
        height: u32,
        elapsed: u128,
        kind: Kind,
        models: usize,
        sampled_tiles: usize,
        guide_samples: usize,
        presentation: Option<Arc<Measurement>>,
    },
    Shot(Box<ShotSnapshot>),
    Layer(SceneEvent<LayerId>, Layer),
    Selected(&'static str, &'static str),
    Forecast {
        transform: Transform,
        policy: Policy,
        targets: usize,
        edges: usize,
        bounces: usize,
        heading: Option<f64>,
        advice: Option<(usize, f64, f64)>,
        ready: Option<bool>,
        plan_id: Option<u64>,
        touch: Option<V>,
        shot_id: Option<u64>,
    },
}
pub(crate) struct History {
    id: InstanceId,
    next: u64,
    last_shot: Option<Stamp>,
    items: VecDeque<(u64, Stamp, Record)>,
}
impl History {
    pub(crate) fn new(id: InstanceId) -> Self {
        Self {
            id,
            next: 0,
            last_shot: None,
            items: VecDeque::with_capacity(CAPACITY),
        }
    }
    fn push(&mut self, stamp: Stamp, entry: Record) {
        if self.items.len() == CAPACITY {
            self.items.pop_front();
        }
        self.next += 1;
        self.items.push_back((self.next, stamp, entry))
    }
    pub(crate) fn selected(&mut self, stamp: Stamp, module: &'static str, handler: &'static str) {
        self.push(stamp, Record::Selected(module, handler))
    }
    pub(crate) fn record(&mut self, stamp: Stamp, engine: &Engine, frame: &Preview, fresh: bool) {
        let (width, height) = frame.dimensions;
        self.push(
            stamp,
            Record::Frame {
                width,
                height,
                elapsed: frame.micros,
                kind: engine.kind,
                models: engine.models,
                sampled_tiles: engine.sampled_tiles(),
                guide_samples: engine.guide_samples(),
                presentation: frame.layer.as_ref().and_then(|l| l.timing.clone()),
            },
        );
        if fresh {
            for &event in &engine.layers.events {
                let (SceneEvent::Enter(id) | SceneEvent::Exit(id) | SceneEvent::Changed(id)) =
                    event;
                self.push(stamp, Record::Layer(event, *engine.layers.get(id)))
            }
        }
        let shot = engine.shot_snapshot();
        if let Some(snapshot) = shot
            && self.last_shot != Some(snapshot.stamp)
        {
            self.push(snapshot.stamp, Record::Shot(Box::new(snapshot.clone())));
        }
        self.last_shot = shot.map(|s| s.stamp);
        if let Some(board) = &engine.last {
            self.push(
                stamp,
                Record::Forecast {
                    transform: board.transform,
                    policy: engine.policy,
                    targets: board.targets.len(),
                    edges: board.scene.edges.len(),
                    bounces: frame.bounces,
                    heading: frame.heading,
                    advice: engine.advice.as_ref().map(|a| (a.target, a.dir.0, a.dir.1)),
                    ready: engine.window.as_ref().map(|w| w.ready),
                    plan_id: engine.plan_id(),
                    touch: engine.touch_point(),
                    shot_id: self.last_shot.map(|s| s.id),
                },
            );
        }
    }
    pub(crate) fn events(&self) -> Vec<Envelope> {
        let mut latency = Latency::default();
        let mut events: Vec<_> = self
            .items
            .iter()
            .map(|(sequence, s, item)| {
                let (module, kind, payload) = item.encode(s.revision, &mut latency);
                Envelope {
                    instance: self.id.slot,
                    generation: self.id.generation,
                    sequence: *sequence,
                    frame: Some(s.id),
                    us: s.us,
                    request: None,
                    module: module.into(),
                    kind: kind.into(),
                    schema: 1,
                    payload: payload.to_string().into_bytes(),
                }
            })
            .collect();
        if latency.frames != 0
            && let Some(last) = events.last()
        {
            events.push(Envelope {
                instance: last.instance,
                generation: last.generation,
                sequence: last.sequence + 1,
                frame: last.frame,
                us: last.us,
                request: None,
                module: "desktop".into(),
                kind: "latency".into(),
                schema: 1,
                payload: latency.summary().to_string().into_bytes(),
            });
        }
        events
    }
}

impl Record {
    fn encode(&self, revision: u64, latency: &mut Latency) -> (&'static str, &'static str, Value) {
        match self {
            Self::Frame {
                width,
                height,
                elapsed,
                kind,
                models,
                sampled_tiles,
                guide_samples,
                presentation,
            } => (
                "lastwar",
                "frame",
                json!({
                    "width": width, "height": height, "analysisUs": elapsed,
                    "sampledTiles": sampled_tiles, "guideSamples": guide_samples,
                    "presentation": presentation.as_deref().map(|m|latency.observe(m,*elapsed as u64)),
                    "revision": revision, "scene": format!("{kind:?}"), "models": models
                }),
            ),
            Self::Shot(snapshot) => ("event_ricochet", "shot_snapshot", shot_json(snapshot)),
            Self::Layer(event, l) => (
                "lastwar",
                "layer",
                json!({
                    "event": format!("{event:?}"), "revision": l.revision,
                    "presence": format!("{:?}", l.presence), "visibility": format!("{:?}", l.visibility),
                    "interaction": format!("{:?}", l.interaction), "score": l.confidence, "content": l.content
                }),
            ),
            Self::Selected(module, handler) => (*module, "handler", json!({"name": handler})),
            Self::Forecast {
                transform,
                policy,
                targets,
                edges,
                bounces,
                heading,
                advice,
                ready,
                plan_id,
                touch,
                shot_id,
            } => (
                "event_ricochet",
                "forecast",
                json!({
                    "layout": [transform.left, transform.floor, transform.pitch], "targets": targets, "edges": edges,
                    "bounces": bounces, "degrees": heading, "advice": advice, "ready": ready,
                    "planId": plan_id, "touchPoint": touch.map(xy), "shotId": shot_id,
                    "priority": format!("{:?}", policy.priority), "limit": policy.limit, "nearest": policy.nearest
                }),
            ),
        }
    }
}

// Distributions are built from the same immutable observations as the exported
// frame rows. No percentile sort or histogram update runs on a capture callback.
#[derive(Default)]
struct Latency {
    frames: u64,
    painted: u64,
    reused: u64,
    hidden: u64,
    gaps: u64,
    discarded: u64,
    losses: BTreeMap<&'static str, u64>,
    samples: BTreeMap<&'static str, Vec<u64>>,
}

impl Latency {
    fn observe(&mut self, m: &Measurement, analysis: u64) -> Value {
        self.frames += 1;
        self.gaps += m.missed;
        self.discarded += m.discarded.unwrap_or_default();
        let feedback = m.feedback.get();
        let published = m.published.get().copied();
        let received = m.received.get().copied();
        let submitted = m.submitted.get().copied();
        let since = |later: Option<u64>, earlier: Option<u64>| {
            later.zip(earlier).map(|(a, b)| a.saturating_sub(b))
        };
        let mut stage = |name: &'static str, us: Option<u64>| {
            if let Some(us) = us {
                self.samples.entry(name).or_default().push(us);
            }
            us
        };
        stage("analysis", Some(analysis));
        stage("ageAtAnalysisEnd", Some(m.age_us));
        stage("projection", Some(m.projection_us));
        stage("marks", Some(m.marks_us));
        let waiting = m.readback.map(|r| {
            stage("arrival", Some(r.arrival_us));
            stage("gpuQueue", Some(r.queued_us));
            stage("copy", Some(r.copy_us));
            m.age_us
                .saturating_sub(r.arrival_us)
                .saturating_sub(r.queued_us)
                .saturating_sub(r.copy_us)
                .saturating_sub(analysis)
        });
        let publication = stage(
            "publication",
            since(published, Some(m.projection_us + m.marks_us)),
        );
        let dispatch = stage("dispatch", since(received, published));
        let submit = stage("submission", since(submitted, received));
        stage("beforeAnalysis", waiting);
        let feedback = match feedback {
            Some(Feedback::Reused { age_us }) => {
                self.reused += 1;
                stage("ageAtReuse", Some(*age_us));
                json!({"state":"reused","ageUs":age_us})
            }
            Some(Feedback::Painted {
                age_us,
                delay_us,
                paint_us,
            }) => {
                self.painted += 1;
                stage("paint", Some(*paint_us));
                stage("ageAtPaint", Some(*age_us));
                let wait = stage(
                    "canvasWait",
                    since(Some(delay_us.saturating_sub(*paint_us)), submitted),
                );
                json!({"state":"painted","ageUs":age_us,"delayUs":delay_us,"paintUs":paint_us,"canvasWaitUs":wait})
            }
            Some(Feedback::Hidden {
                age_us,
                reason,
                lost,
            }) => {
                let discarded = lost.map(|loss| match loss {
                    LostAt::Publication => "beforeUi",
                    LostAt::BeforeSubmit => "beforeSubmit",
                    LostAt::BeforePaint => "beforePaint",
                    LostAt::Expired => "expired",
                });
                if let Some(name) = discarded {
                    *self.losses.entry(name).or_default() += 1;
                } else {
                    self.hidden += 1;
                }
                json!({"state":"hidden","ageUs":age_us,"reason":reason,"lostAt":discarded})
            }
            None => json!({"state":"pending"}),
        };
        json!({
            "readback":m.readback.map(|r|json!({
                "arrivalUs":r.arrival_us,"queuedUs":r.queued_us,"copyUs":r.copy_us,"skipped":r.skipped,"pending":r.pending
            })),
            "missed":m.missed,"readbackDiscarded":m.discarded,"beforeAnalysisUs":waiting,
            "projectionUs":m.projection_us,"marksUs":m.marks_us,
            "publicationUs":publication,"dispatchUs":dispatch,"submissionUs":submit,
            "ageUs":m.age_us,"estimatedUs":m.estimated_us,
            "compensationUs":m.compensation_us,"feedback":feedback
        })
    }

    fn summary(self) -> Value {
        let stages: BTreeMap<_, _> = self
            .samples
            .into_iter()
            .map(|(name, mut values)| {
                values.sort_unstable();
                let n = values.len();
                let percentile = |p: usize| values[(n * p).div_ceil(100) - 1];
                let stats = json!({
                    "n": n, "p50": percentile(50), "p95": percentile(95),
                    "p99": percentile(99), "max": values[n-1]
                });
                (name, stats)
            })
            .collect();
        let pending = self.frames
            - self.painted
            - self.reused
            - self.hidden
            - self.losses.values().sum::<u64>();
        // Skips are reported by the GPU queue, gaps by the next observed
        // frame ID. These counters may overlap and must not be added.
        json!({"frames":self.frames,"painted":self.painted,"reused":self.reused,"hidden":self.hidden,"pending":pending,
            "sourceGaps":self.gaps,"readbackDiscarded":self.discarded,"dropped":self.losses,"stagesUs":stages})
    }
}

fn xy(p: V) -> [f64; 2] {
    [p.0, p.1]
}
fn shot_json(s: &ShotSnapshot) -> Value {
    let t = &s.trace;
    let targets = s
        .targets
        .iter()
        .map(|t| {
            json!({
                "center": xy(t.center), "radius": t.radius, "velocity": xy(t.velocity)
            })
        })
        .collect::<Vec<_>>();
    let plan = s.plan.as_ref().map(|w| {
        json!({
            "a": xy(w.a), "b": xy(w.b), "start": w.start, "stop": w.stop, "ready": w.ready,
            "origin": xy(w.ray.origin), "direction": xy(w.ray.direction), "target": w.route.target,
            "faces": w.route.faces, "span": w.route.span, "routeDirection": xy(w.route.dir),
            "normals": w.route.normals.iter().copied().map(xy).collect::<Vec<_>>()
        })
    });
    json!({
        "sourceFrame": s.source.id, "sourceUs": s.source.us, "revision": s.source.revision,
        "untilUs": s.until_us, "origin": xy(s.ray.origin), "direction": xy(s.ray.direction),
        "points": t.points.iter().copied().map(xy).collect::<Vec<_>>(),
        "normals": t.normals.iter().copied().map(xy).collect::<Vec<_>>(),
        "faces": t.faces, "target": t.target, "end": t.end, "plan": plan, "targets": targets,
        "body": s.body.map(|b|json!({
            "center": xy(b.center), "size": xy(b.size), "velocity": xy(b.velocity), "low": b.low, "high": b.high
        }))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        application::Options,
        presentation::{LiveFrame, Timing},
        render::preview,
    };
    use lastwar::event_ricochet::laboratory::synthetic;
    use ricochet_platform::{Placement, ReadbackStats};
    use std::time::{Duration, Instant};

    fn history() -> History {
        History::new(InstanceId {
            slot: 7,
            generation: 2,
        })
    }

    #[test]
    fn loss_accounting_keeps_held_frames_and_pause_out_of_drop_counts() {
        let mut history = history();
        let mut timing = Timing::default();
        let mut engine = Engine::default();
        engine.set_advice(false);
        let options = Options {
            preview: false,
            lines: false,
            shots: false,
            walls: true,
            advice: false,
            targets: false,
            ..Default::default()
        };
        let mut last = None;
        for i in [10, 12, 13, 15, 16, 17, 18, 19] {
            let pose = synthetic(i, &mut engine);
            let stamp = engine.stamp().unwrap();
            let frame = timing.render(
                LiveFrame {
                    captured: Instant::now(),
                    stamp,
                    placement: Placement {
                        left: 0,
                        top: 0,
                        width: 720,
                        height: 1280,
                        dpi: 96,
                    },
                    readback: Some(ReadbackStats {
                        skipped: u64::from(i >= 12),
                        ..Default::default()
                    }),
                    source: Some(&pose.trace),
                    analysis_us: i as u128,
                },
                &engine,
                options,
            );
            history.record(stamp, &engine, &frame, true);
            let layer = frame.layer.unwrap();
            layer.published();
            if i == 10 {
                layer.superseded();
                continue;
            }
            layer.received();
            if i == 12 {
                layer.superseded();
                continue;
            }
            if i == 13 {
                layer.hidden(i18n::paused());
                continue;
            }
            layer.submitted();
            match i {
                15 => layer.superseded(),
                16 => layer.hidden(i18n::frame_expired()),
                17 => {
                    layer.painted(Instant::now(), Instant::now());
                    last = Some(layer);
                }
                _ => {
                    assert!(layer.reuse(last.as_ref().unwrap()));
                    let previous = last.replace(layer).unwrap();
                    previous.superseded();
                }
            }
        }
        let records = history.events();
        let stats = records.iter().find(|e| e.kind == "latency").unwrap();
        let summary: Value = serde_json::from_slice(&stats.payload).unwrap();
        assert_eq!(summary["sourceGaps"], 2);
        assert_eq!(summary["readbackDiscarded"], 1);
        assert_eq!(summary["painted"], 1);
        assert_eq!(summary["hidden"], 1);
        assert_eq!(summary["stagesUs"]["analysis"]["p50"], 15);
        assert_eq!(summary["stagesUs"]["analysis"]["p95"], 19);
        assert_eq!(summary["reused"], 2);
        assert_eq!(summary["pending"], 0);
        for stage in ["beforeUi", "beforeSubmit", "beforePaint", "expired"] {
            assert_eq!(summary["dropped"][stage], 1);
        }
    }

    #[test]
    fn timing_export_observes_first_paint_after_recording() {
        let mut history = history();
        let mut timing = Timing::default();
        let mut engine = Engine::default();
        engine.set_advice(false);
        let pose = synthetic(1, &mut engine);
        let stamp = engine.stamp().unwrap();
        let opts = Options::default();
        let captured = Instant::now();
        let frame = timing.render(
            LiveFrame {
                captured,
                stamp,
                placement: Placement {
                    left: 0,
                    top: 0,
                    width: 720,
                    height: 1280,
                    dpi: 96,
                },
                readback: Some(ReadbackStats {
                    arrival_us: 340,
                    queued_us: 1200,
                    copy_us: 450,
                    skipped: 2,
                    pending: 1,
                }),
                source: Some(&pose.trace),
                analysis_us: 3,
            },
            &engine,
            opts,
        );
        history.record(stamp, &engine, &frame, true);
        let layer = frame.layer.as_ref().unwrap();
        let ms = Duration::from_millis;
        layer.painted(captured + ms(8), captured + ms(10));
        layer.painted(captured + ms(15), captured + ms(22));
        drop(frame);
        let events = history.events();
        let entry = events.iter().find(|e| e.kind == "frame").unwrap();
        let json: serde_json::Value = serde_json::from_slice(&entry.payload).unwrap();
        let timing = &json["presentation"];
        assert_eq!(timing["feedback"]["ageUs"], 10_000);
        assert_eq!(timing["feedback"]["paintUs"], 2_000);
        assert_eq!(timing["readback"]["skipped"], 2);
        assert_eq!(timing["readback"]["arrivalUs"], 340);
        assert_eq!(timing["readback"]["copyUs"], 450);
        let stats = events
            .iter()
            .find(|e| e.kind == "latency")
            .expect("export a latency distribution");
        let summary: Value = serde_json::from_slice(&stats.payload).unwrap();
        assert_eq!(summary["stagesUs"]["paint"]["p95"], 2000);
        assert_eq!(summary["stagesUs"]["ageAtPaint"]["p50"], 10000);
        assert_eq!(summary["painted"], 1);
    }

    #[test]
    fn ammo_transition_preserves_one_measured_shot_and_its_source_frame() {
        let mut history = history();
        let mut engine = Engine::default();
        engine.set_advice(false);
        synthetic(10, &mut engine);
        let mut board = engine.last.clone().unwrap();
        let mut expected = Vec::new();
        for id in 12..=14 {
            board.ammo = Some(if id == 12 { 3 } else { 2 });
            let stamp = Stamp {
                id,
                us: id * 16667,
                revision: 5,
            };
            let path = engine
                .update_with_other(board.clone(), None, stamp)
                .unwrap();
            if id == 12 {
                expected = path.points.clone();
            }
            let frame = preview(
                Default::default(),
                (640, 1080),
                &engine,
                Some(&path),
                Options::default(),
                0,
                true,
            );
            history.record(stamp, &engine, &frame, true);
        }
        let records = history.events();
        let shots: Vec<_> = records
            .iter()
            .filter(|e| e.kind == "shot_snapshot")
            .collect();
        assert_eq!(shots.len(), 1);
        let json: serde_json::Value = serde_json::from_slice(&shots[0].payload).unwrap();
        assert_eq!(json["sourceFrame"], 12);
        assert_eq!(shots[0].frame, Some(13));
        let linked: Vec<_> = records
            .iter()
            .filter(|e| e.kind == "forecast")
            .map(|e| {
                let json: Value = serde_json::from_slice(&e.payload).unwrap();
                json["shotId"].as_u64()
            })
            .collect();
        assert_eq!(linked, [None, shots[0].frame, shots[0].frame]);
        assert_eq!(json["points"].as_array().unwrap().len(), expected.len());
        assert!((json["points"][0][0].as_f64().unwrap() - expected[0].0).abs() < 1e-9);
    }
}
