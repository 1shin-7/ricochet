//! Shared drawing model for the workbench and the interactive lab.
use crate::{Preview, application::Options, render};
use geometry::V;
use lastwar::{
    event_ricochet::laboratory::{COURSES, PITCH, Trial},
    session::Engine,
};
use ricochet_platform::Mark;
use runtime::Session;
use std::{sync::Arc, time::Instant};

pub use lastwar::event_ricochet::laboratory::{SIZE, TRANSFORM};

#[derive(Debug, Clone, Copy)]
pub enum Input {
    Aim(V),
    Degrees(f64),
    Release(Option<V>),
    Adopt,
    Reset,
}

#[derive(Debug, PartialEq)]
pub struct LabFrame {
    pub index: usize,
    pub origin: V,
    pub heading: V,
    pub contact: Option<V>,
    pub platforms: Vec<(V, V)>,
    pub targets: Vec<V>,
    pub marks: Vec<Mark>,
    pub trail: Vec<V>,
    pub impact: Option<(V, bool)>,
    pub complete: bool,
    pub has_advice: bool,
    pub error: Option<f64>,
}

pub fn frame_of(us: u64) -> usize {
    ((us * 60 + 500_000) / 1_000_000) as usize
}
pub fn time_of(index: usize) -> u64 {
    (index as u64).saturating_mul(1_000_000) / 60
}

pub(crate) fn tick(
    trial: &mut Trial,
    playing: &mut bool,
    last: &mut Option<Instant>,
    now: Instant,
) {
    if !*playing {
        *last = None;
        return;
    }
    let Some(previous) = last.replace(now) else {
        return;
    };
    let flying = trial.flying();
    trial.advance((now - previous).as_micros().min(100_000) as u64);
    if trial.complete()
        || trial.us >= trial.duration_us()
        || (trial.period_us() == 0 && flying && !trial.flying())
    {
        *playing = false;
        *last = None;
    }
}

pub(crate) fn input(trial: &mut Trial, engine: &mut Engine, action: Input, playing: &mut bool) {
    if matches!(action, Input::Reset) {
        trial.reset();
        engine.reset();
        *playing = trial.period_us() > 0;
        return;
    }
    if trial.flying() || trial.complete() {
        return;
    }
    match action {
        Input::Reset => unreachable!(),
        Input::Aim(p) => trial.aim_at(p),
        Input::Degrees(d) => trial.set_degrees(d),
        Input::Adopt => {
            trial.adopt(engine);
        }
        Input::Release(p) => {
            if let Some(p) = p {
                trial.aim_at(p)
            }
            if trial.release(engine.policy.limit) {
                *playing = true
            }
        }
    }
}

pub(crate) fn preview(
    trial: &mut Trial,
    engine: &mut Engine,
    delta: i32,
    options: Options,
) -> Preview {
    let begin = Instant::now();
    if delta != 0 {
        let index = frame_of(trial.us).saturating_add_signed(delta as isize);
        trial.seek(time_of(index));
    }
    let s = trial.observe_in(engine, TRANSFORM);
    let firing = trial.flying();
    let complete = trial.complete();
    let mut out = render::preview(
        Default::default(),
        SIZE,
        engine,
        Some(&s.trace),
        Options {
            lines: options.lines && !complete && !(firing && options.hide_when_firing),
            advice: options.advice && !complete && !firing,
            ..options
        },
        0,
        true,
    );
    let mut trail = vec![];
    let mut impact = None;
    if let Some(shot) = trial.shot() {
        if let Some(point) = trial.projectile() {
            if options.shots {
                render::frozen(&mut out.marks, TRANSFORM, &shot.prediction)
            }
            trail.extend(
                shot.path
                    .iter()
                    .take_while(|(us, _)| *us <= trial.us)
                    .map(|(_, p)| *p),
            );
            trail.push(point);
        } else if complete || trial.us.saturating_sub(shot.end()) < 550_000 {
            impact = shot.path.last().map(|(_, p)| (*p, shot.victim.is_some()));
        }
    }
    out.lab = Some(Arc::new(LabFrame {
        index: trial.index(),
        origin: s.ray.origin,
        heading: s.ray.direction,
        contact: trial.contact(),
        platforms: [s.player, s.other]
            .into_iter()
            .flatten()
            .map(|p| (p.center, p.size))
            .collect(),
        targets: s.targets.iter().map(|t| t.center).collect(),
        marks: std::mem::take(&mut out.marks),
        trail,
        impact,
        complete,
        has_advice: options.advice && (s.release.is_some() || s.advice.is_some()),
        error: trial.error().map(|e| e * PITCH),
    }));
    let (key, name) = COURSES[trial.index()];
    out.label = i18n::course(key, name).into();
    out.us = trial.us;
    out.position = (frame_of(trial.us), frame_of(trial.duration_us()) + 1);
    out.micros = begin.elapsed().as_micros();
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    #[test]
    fn frequent_contact_updates_advance_playback_but_pause_holds_pose() {
        let mut t = Trial::new(8).unwrap();
        let mut e = Engine::default();
        let mut active = true;
        let mut previous = None;
        let start = Instant::now();
        let origin = t.origin();
        for delta in 0..=25 {
            input(
                &mut t,
                &mut e,
                Input::Aim(V(5., 2. + delta as f64)),
                &mut active,
            );
            tick(
                &mut t,
                &mut active,
                &mut previous,
                start + Duration::from_millis(delta * 4),
            );
        }
        let after = t.origin();
        assert!((origin - after).len() > 0.5);
        assert_eq!(t.us, 100_000);
        active = false;
        tick(
            &mut t,
            &mut active,
            &mut previous,
            start + Duration::from_secs(10),
        );
        active = true;
        tick(
            &mut t,
            &mut active,
            &mut previous,
            start + Duration::from_secs(20),
        );
        assert_eq!(after, t.origin());
    }
}
