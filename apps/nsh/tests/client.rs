//! Exercise independent desktop workers without window discovery, UI or input.
mod support;
use lastwar::{journal, targeting::Policy};
use ricochet::{
    Preview,
    application::{Client, Command, Event, Id, LAB, Options, REPLAY},
};
use std::{
    collections::VecDeque,
    path::PathBuf,
    time::{Duration, Instant},
};
use support::TempDump;

struct Harness {
    client: Client,
    events: VecDeque<Event>,
}
impl Harness {
    fn offline() -> Self {
        Self {
            client: Client::offline(),
            events: VecDeque::new(),
        }
    }
    fn send(&self, c: Command) {
        self.client.send(c);
    }
    #[track_caller]
    fn wait(&mut self, matches: impl Fn(&Event) -> bool) -> Event {
        let until = Instant::now() + Duration::from_secs(45);
        loop {
            self.events.extend(self.client.poll());
            if let Some(i) = self.events.iter().position(&matches) {
                return self.events.remove(i).unwrap();
            }
            for event in &self.events {
                if let Event::Error(id, e) = event {
                    panic!("worker {id} failed: {e}");
                }
                if let Event::AnalysisError(e) = event {
                    panic!("video analysis failed: {e}");
                }
                assert!(!matches!(event, Event::Processes(_) | Event::Scanned(..)));
            }
            assert!(
                Instant::now() < until,
                "worker did not publish the expected event"
            );
            std::thread::sleep(Duration::from_millis(4));
        }
    }
    #[track_caller]
    fn frame(&mut self, id: Id, accept: impl Fn(&Preview) -> bool) -> Preview {
        let Event::Frame(_, p) =
            self.wait(|e| matches!(e,Event::Frame(k,p) if *k==id && accept(p)))
        else {
            unreachable!()
        };
        p
    }
}

#[test]
fn independent_lab_and_video_follow_their_own_clock_and_settings() {
    let mut h = Harness::offline();
    let path = test_data::level("shuttle.mp4");
    h.send(Command::Open(path));
    h.send(Command::Course(4));
    h.send(Command::Play(LAB, false));
    h.send(Command::Seek(LAB, 120));
    let lab = h.frame(LAB, |p| p.us == 2_000_000);
    assert!(lab.bounces > 0);
    h.wait(|e| matches!(e,Event::Status(LAB,s) if !s.playing && s.can_rewind && s.can_export));
    h.wait(|e| matches!(e,Event::Status(REPLAY,s) if s.can_seek && !s.playing));
    h.send(Command::Settings(
        LAB,
        Options {
            policy: Policy {
                limit: 0,
                ..Default::default()
            },
            ..Default::default()
        },
    ));
    h.send(Command::SeekTime(REPLAY, 88_000));
    let changed = h.frame(LAB, |p| p.us == lab.us && p.bounces == 0);
    assert!(changed.lab != lab.lab);
    let video = h.frame(REPLAY, |p| p.us.abs_diff(88_000) < 6000);
    assert!(video.bounces > 0);
    h.send(Command::Step(REPLAY, -1));
    let earlier = h.frame(REPLAY, |p| p.us > 0 && p.us < video.us);
    h.send(Command::Settings(
        REPLAY,
        Options {
            lines: false,
            ..Default::default()
        },
    ));
    let bare = h.frame(REPLAY, |p| p.us == earlier.us);
    assert!(earlier.pic != bare.pic);
    h.send(Command::Play(LAB, true));
    let resumed = h.frame(LAB, |p| p.us > changed.us);
    assert_eq!(resumed.bounces, 0);
    h.send(Command::Stop(LAB));
    h.wait(|e| matches!(e,Event::Status(LAB,s) if s.closed));
    h.send(Command::Step(REPLAY, 1));
    let back = h.frame(REPLAY, |p| p.us == video.us);
    assert!(back.pic != video.pic);
    h.send(Command::Stop(REPLAY));
}

#[test]
fn exported_lab_frame_replays_with_a_cue_and_never_overwrites() {
    let mut h = Harness::offline();
    let path = TempDump::new();
    h.send(Command::Save(REPLAY, path.0.clone()));
    h.wait(|e| matches!(e, Event::Error(REPLAY, _)));
    assert!(!path.0.exists());
    h.send(Command::Course(5));
    h.send(Command::Seek(LAB, 75));
    let chosen = h.frame(LAB, |p| p.us == 1_250_000);
    h.send(Command::Save(LAB, path.0.clone()));
    h.wait(|e| matches!(e, Event::Notice(LAB, _)));
    let mut recorded = Vec::new();
    diagnostics::visit_trace(&path.0, "trace.evt", |event| {
        recorded.push(event);
        Ok(())
    })
    .unwrap();
    assert!(recorded.iter().any(|e| {
        if e.kind != "forecast" {
            return false;
        }
        let payload: serde_json::Value = serde_json::from_slice(&e.payload).unwrap();
        e.instance == LAB
            && e.generation > 0
            && e.frame == Some(76)
            && e.us == chosen.us
            && payload["targets"] == chosen.enemies
            && payload["edges"] == chosen.edges
    }));
    let old = std::fs::read(&path.0).unwrap();
    let replay = journal::replay(&path.0, true).unwrap();
    assert_eq!((replay.paths, replay.mismatches), (1, 0));
    let bodies = chosen.lab.as_ref().unwrap().platforms.as_slice();
    let snapshot = &replay.snapshots[0];
    assert_eq!(bodies.len(), 2);
    let pitch = lastwar::event_ricochet::laboratory::PITCH;
    let origin = chosen.lab.as_ref().unwrap().origin;
    for (expected, body) in bodies
        .iter()
        .zip([snapshot.player.unwrap(), snapshot.other.unwrap()])
    {
        let offset = (expected.0 - origin) * pitch;
        assert!((snapshot.ray.origin + offset - body.center).len() < 0.001);
    }
    assert!((snapshot.targets[0].velocity - snapshot.other.unwrap().velocity).len() < 0.001);
    h.send(Command::Seek(LAB, 100));
    h.send(Command::Save(LAB, path.0.clone()));
    h.wait(|e| matches!(e, Event::Error(LAB, _)));
    assert!(std::fs::read(&path.0).unwrap() == old);
    h.send(Command::Open(path.0.clone()));
    let Event::Timeline(_, cues) = h.wait(|e| matches!(e, Event::Timeline(REPLAY, _))) else {
        unreachable!()
    };
    assert_eq!(cues.len(), 1);
    let decoded = h.frame(REPLAY, |_| true);
    assert_eq!(
        (decoded.us, decoded.position),
        (cues[0].us, (cues[0].index, replay.snapshots.len()))
    );
    assert_eq!(
        (decoded.bounces, decoded.enemies),
        (chosen.bounces, chosen.enemies)
    );
    h.send(Command::Seek(REPLAY, usize::MAX));
    let last = h.frame(REPLAY, |_| true);
    assert!(last.pic == decoded.pic);
}

#[test]
fn replacing_the_lab_discards_stale_publications() {
    let mut h = Harness::offline();
    h.send(Command::Course(4));
    h.send(Command::Course(0));
    h.send(Command::Course(1));
    let gates = h.frame(LAB, |_| true);
    assert!(gates.enemies > 0 && gates.edges > 0);
    assert!(
        !h.events
            .iter()
            .any(|e| matches!(e,Event::Status(LAB,s) if s.playing))
    );
    h.send(Command::Course(2));
    let slopes = h.frame(LAB, |_| true);
    assert!(slopes.edges > 0);
    assert_eq!((gates.enemies, slopes.enemies), (1, 2));
    assert_eq!(gates.dimensions, slopes.dimensions);
    assert!(gates.pic.is_empty() && slopes.pic.is_empty());
    assert_ne!(gates.lab.unwrap().targets, slopes.lab.unwrap().targets);
}

#[test]
fn displayed_compensation_survives_export_without_replacing_the_raw_path() {
    use lastwar::{
        event_ricochet::laboratory::{PITCH, Trial},
        export::{SnapshotLayers, snapshot_with_layers},
        session::Engine,
    };
    let mut engine = Engine::default();
    let mut trial = Trial::new(8).unwrap();
    trial.observe(&mut engine);
    trial.advance(16_667);
    let raw = trial.observe(&mut engine);
    let displayed = engine.projected_trace(30_000).unwrap();
    let bytes = snapshot_with_layers(
        &engine,
        &[],
        SnapshotLayers {
            presented: Some(&displayed),
            ..SnapshotLayers::from(&engine)
        },
    )
    .unwrap();
    let path = TempDump::new();
    std::fs::write(&path.0, bytes).unwrap();
    let replay = journal::replay(&path.0, true).unwrap();
    assert_eq!((replay.paths, replay.mismatches), (1, 0));
    let snapshot = &replay.snapshots[0];
    let projected = snapshot.layers.presented.as_ref().unwrap();
    let delta = projected.points[0] - snapshot.trace.points[0];
    assert!(delta.len() > 1.);
    assert!((delta - (displayed.points[0] - raw.trace.points[0]) * PITCH).len() < 1e-7);
    assert_eq!(projected.normals, displayed.normals);
}

#[test]
fn held_contact_shoots_on_release_and_frozen_path_is_independent() {
    use geometry::V;
    use ricochet::lab::Input;
    let mut h = Harness::offline();
    h.send(Command::Course(8));
    h.send(Command::Seek(LAB, 0));
    let touch = V(19., 24.);
    h.send(Command::Trial(Input::Aim(touch)));
    let a = h
        .frame(LAB, |p| {
            p.lab.as_ref().is_some_and(|l| l.contact == Some(touch))
        })
        .lab
        .unwrap();
    h.send(Command::Seek(LAB, 20));
    let b = h.frame(LAB, |p| p.position.0 == 20).lab.unwrap();
    assert!(a.heading.dot(b.heading) < 0.999);
    assert!((touch - b.origin).cross(b.heading).abs() < 1e-8);
    h.send(Command::Settings(
        LAB,
        Options {
            hide_when_firing: true,
            targets: false,
            ..Options::default()
        },
    ));
    h.send(Command::Trial(Input::Release(Some(touch))));
    h.send(Command::Seek(LAB, 21));
    let shot = h.frame(LAB, |p| p.position.0 == 21).lab.unwrap();
    assert!(!shot.trail.is_empty() && !shot.marks.is_empty());
    assert_eq!(shot.trail[0], b.origin);
    let path = TempDump::new();
    h.send(Command::Save(LAB, path.0.clone()));
    h.wait(|e| matches!(e, Event::Notice(LAB, _)));
    let replay = journal::replay(&path.0, true).unwrap();
    let recorded = &replay.snapshots[0];
    let frozen = recorded.layers.shot.as_ref().expect("frozen release path");
    let offset = (b.origin - shot.origin) * lastwar::event_ricochet::laboratory::PITCH;
    assert!((frozen.points[0] - recorded.ray.origin - offset).len() < 1e-7);
    assert!((frozen.points[1] - frozen.points[0]).unit().dot(b.heading) > 0.999_999);
    assert!(recorded.layers.shot_id > 0 && recorded.layers.presented.is_none());
    h.send(Command::Settings(
        LAB,
        Options {
            hide_when_firing: true,
            shots: false,
            targets: false,
            ..Options::default()
        },
    ));
    let no_marks = h
        .frame(LAB, |p| p.lab.as_ref().is_some_and(|f| f.marks.is_empty()))
        .lab
        .unwrap();
    assert_eq!(shot.trail, no_marks.trail);
    h.send(Command::Trial(Input::Reset));
    h.send(Command::Play(LAB, false));
    let reset = h.frame(LAB, |p| p.us == 0).lab.unwrap();
    assert!(reset.trail.is_empty() && reset.contact.is_none());
    assert_eq!(reset.origin, a.origin);
}

#[test]
fn native_video_export_rejects_a_stale_timestamp_without_stopping_analysis() {
    let file = test_data::level("shuttle.mp4");
    let mut h = Harness::offline();
    h.send(Command::Inspect(file));
    let first = h.frame(REPLAY, |_| true);
    let path = TempDump::new();
    h.send(Command::SeekTime(REPLAY, 88_000));
    h.send(Command::SaveAt(REPLAY, path.0.clone(), first.us));
    let result = h.wait(|e| matches!(e, Event::Error(REPLAY, _) | Event::Notice(REPLAY, _)));
    assert!(matches!(result, Event::Error(REPLAY, _)) && !path.0.exists());
    let chosen = h.frame(REPLAY, |p| p.us.abs_diff(88_000) < 6000);
    h.send(Command::SaveAt(REPLAY, path.0.clone(), chosen.us));
    h.wait(|e| matches!(e, Event::Notice(REPLAY, _)));
    let saved = journal::replay(&path.0, true).unwrap();
    assert_eq!(saved.mismatches, 0);
    assert_eq!(saved.snapshots[0].trace.normals.len(), chosen.bounces);
    // The one-frame model has its own zero origin. The source timestamps live in the trace.
    let mut source = None;
    diagnostics::visit_trace(&path.0, "trace.evt", |event| {
        if event.kind == "forecast" {
            source = Some(event.us);
        }
        Ok(())
    })
    .unwrap();
    assert_eq!(source, Some(chosen.us));
}

#[test]
fn failed_video_analysis_closes_only_the_annotation_session() {
    let mut h = Harness::offline();
    h.send(Command::Course(4));
    let lab = h.frame(LAB, |_| true);
    h.send(Command::Inspect(PathBuf::from(
        "missing-annotation-source.mp4",
    )));
    h.wait(|e| matches!(e, Event::AnalysisError(_)));
    h.wait(|e| matches!(e, Event::Status(REPLAY,s) if s.closed));
    h.send(Command::Step(LAB, 1));
    let after = h.frame(LAB, |p| p.us > lab.us);
    assert!(after.bounces > 0 && after.lab.is_some());
}

#[test]
fn native_video_requests_annotations_without_starting_a_second_player() {
    let file = test_data::level("shuttle.mp4");
    let mut h = Harness::offline();
    h.send(Command::Inspect(file));
    let first = h.frame(REPLAY, |_| true);
    assert!(first.pic.is_empty());
    h.send(Command::Play(REPLAY, true));
    h.send(Command::SeekTime(REPLAY, 88_000));
    let p = h.frame(REPLAY, |p| p.us.abs_diff(88_000) < 6000);
    assert!(p.pic.is_empty());
    assert!(!p.marks.is_empty() && p.bounces > 0);
    assert!(p.dimensions.0 > 0 && p.dimensions.1 > 0);
    h.send(Command::Settings(
        REPLAY,
        Options {
            lines: false,
            advice: false,
            targets: false,
            walls: false,
            ..Default::default()
        },
    ));
    let filtered = h.frame(REPLAY, |other| other.us == p.us && other.marks.is_empty());
    assert_eq!(filtered.bounces, p.bounces);
    assert!(
        h.events
            .iter()
            .all(|e| !matches!(e, Event::Status(REPLAY, s) if s.playing))
    );
    h.send(Command::Stop(REPLAY));
}

#[test]
fn rapid_drag_commits_final_frame_before_a_single_step() {
    let mut h = Harness::offline();
    h.send(Command::Course(5));
    for i in 0..250 {
        h.send(Command::Seek(LAB, i));
    }
    h.send(Command::Step(LAB, 1));
    let final_frame = h.frame(LAB, |p| p.us == 250 * 1_000_000 / 60);
    assert!(final_frame.bounces > 0);
    assert!(!h.events.iter().any(|e| matches!(e, Event::Error(..))));
}
