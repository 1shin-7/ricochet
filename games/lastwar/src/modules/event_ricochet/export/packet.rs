//! Versioned, caller-owned output. Reuse the journal's decision wire format
//! so raw predictions have the same precision on Android and in offline replay.
use super::Record;
use crate::event_ricochet::{Transform, laboratory::Trial, session::Engine};
use geometry::{Body, Ray, Trace, V};
pub struct View<'a> {
    pub width: u32,
    pub height: u32,
    pub transform: Transform,
    pub trace: Option<&'a Trace>,
    pub presented: Option<&'a Trace>,
    pub trial: Option<&'a Trial>,
}
#[derive(Default)]
pub struct Packet {
    record: Record,
    previous: Option<(usize, u32, u32)>,
    revision: u64,
}
impl Packet {
    pub fn reset(&mut self) {
        self.previous = None
    }
    pub fn encode<'a>(&'a mut self, engine: &Engine, view: View<'_>) -> &'a [u8] {
        let e = &mut self.record;
        e.0.clear();
        e.0.extend(0x52435001u32.to_be_bytes());
        let Some(b) = engine.last.as_ref() else {
            e.byte(0);
            self.previous = None;
            return &e.0;
        };
        e.byte(1);
        let t = view.transform;
        let point = |v: V| t.screen(v);
        let ray = |r: Ray| Ray {
            origin: point(r.origin),
            direction: r.direction,
        };
        let body = |p: Body| Body {
            center: point(p.center),
            size: p.size * t.pitch,
            velocity: p.velocity * t.pitch,
            low: t.left + p.low * t.pitch,
            high: t.left + p.high * t.pitch,
        };
        let key = (engine.models, view.width, view.height);
        let changed = self.previous != Some(key);
        if changed {
            self.previous = Some(key);
            self.revision += 1
        }
        e.0.extend(self.revision.to_be_bytes());
        e.byte(changed as u8);
        if changed {
            for n in [view.width, view.height, b.scene.edges.len() as u32] {
                e.0.extend(n.to_be_bytes())
            }
            for edge in &b.scene.edges {
                e.point(point(edge.a));
                e.point(point(edge.a + edge.d))
            }
            e.byte(1);
            e.point(V(t.left, t.floor));
            e.f(t.pitch);
            if let Some(lab) = view.trial {
                e.0.extend_from_slice(lab.cells())
            }
        }
        let trace = |e: &mut Record, path: Option<&Trace>| e.path(path, point);
        let policy = engine.policy.nearest;
        for _ in 0..2 {
            if let Some(r) = b.aim {
                e.ray(ray(r))
            } else {
                e.byte(0)
            }
        }
        e.body(b.body.map(body));
        trace(e, view.trace);
        e.byte(engine.policy.limit as u8);
        e.byte(b.ammo.unwrap_or(255));
        e.byte(engine.pivot.is_some() as u8);
        if let Some(p) = engine.pivot {
            e.point(point(p))
        }
        e.0.extend([0; 5]);
        e.body(engine.other().map(body));
        e.byte(1);
        e.delta(b.targets.len() as i64);
        for target in &b.targets {
            e.point(point(target.center));
            e.f(target.radius * t.pitch);
            e.point(target.velocity * t.pitch);
        }
        if let (Some(a), Some(p)) = (&engine.advice, engine.pivot)
            && let Some(target) = b.targets.get(a.target)
        {
            e.advice(
                Ray {
                    origin: point(p),
                    direction: a.dir,
                },
                point(target.center),
                a.span,
                &a.faces,
                &a.normals,
                policy,
            )
        } else {
            e.byte(0)
        }
        if let Some(w) = &engine.window
            && let Some(target) = b.targets.get(w.route.target)
        {
            e.byte(1);
            for p in [(w.a + w.b) * 0.5, w.a, w.b] {
                e.point(point(p))
            }
            e.point(b.body.map_or(V(4., 1.), |p| p.size) * t.pitch);
            e.delta(w.start as i64);
            e.delta(w.stop as i64);
            let a = &w.route;
            e.advice(
                ray(w.ray),
                point(target.center),
                a.span,
                &a.faces,
                &a.normals,
                policy,
            );
            e.byte(w.ready_for(view.presented.or(view.trace)) as u8);
        } else {
            e.byte(0)
        }
        e.0.extend(engine.plan_id().unwrap_or(0).to_be_bytes());
        e.byte(engine.touch_point().is_some() as u8);
        if let Some(p) = engine.touch_point() {
            e.point(point(p))
        }
        trace(e, view.presented);
        if let Some(lab) = view.trial {
            for n in [lab.us, lab.duration_us(), lab.period_us()] {
                e.0.extend(n.to_be_bytes())
            }
            e.byte(lab.complete() as u8);
            e.byte(lab.flying() as u8);
            e.f(lab.error().unwrap_or(f64::NAN) * t.pitch);
            e.byte(lab.projectile().is_some() as u8);
            if let Some(p) = lab.projectile() {
                e.point(point(p))
            }
            trace(e, lab.shot().map(|s| &s.prediction));
            let path = lab.shot().map_or(&[][..], |s| s.path.as_slice());
            e.0.extend((path.len() as u32).to_be_bytes());
            for &(us, p) in path {
                e.0.extend(us.to_be_bytes());
                e.point(point(p))
            }
            e.0.extend((lab.shot().and_then(|s| s.victim).map_or(-1, |v| v as i32)).to_be_bytes());
        } else {
            let shot = engine.shot_snapshot();
            e.byte(engine.fired_this_frame() as u8);
            e.0.extend(shot.map_or(0, |s| s.stamp.id).to_be_bytes());
            e.0.extend(shot.map_or(0, |s| s.source.id).to_be_bytes());
            trace(e, engine.shot());
        }
        &e.0
    }
}
