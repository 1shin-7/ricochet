//! Diagnostic snapshots use the same 706-unit coordinate space and tick format
//! as the mobile replay solver. No video frames are synthesized.
use super::physics::termination;
use super::{session::Engine, *};
use diagnostics::{archive, invalid};
use std::{
    io::{self, Cursor},
    time::SystemTime,
};
#[derive(Default)]
struct Record(Vec<u8>);
mod packet;
pub use packet::{Packet, View};
impl Record {
    fn byte(&mut self, v: u8) {
        self.0.push(v)
    }
    fn delta(&mut self, n: i64) {
        let mut z = ((n << 1) ^ (n >> 63)) as u64;
        while z >= 128 {
            self.byte(z as u8 | 128);
            z >>= 7
        }
        self.byte(z as u8)
    }
    fn text(&mut self, s: &str) {
        self.0.extend((s.len() as u16).to_be_bytes());
        self.0.extend(s.as_bytes())
    }
    fn f(&mut self, v: f64) {
        self.0.extend(v.to_be_bytes())
    }
    fn point(&mut self, p: V) {
        self.f(p.0);
        self.f(p.1)
    }
    fn path(&mut self, trace: Option<&Trace>, transform: impl Fn(V) -> V) {
        self.byte(trace.is_some() as u8);
        if let Some(t) = trace {
            self.byte(t.points.len() as u8);
            for &p in &t.points {
                self.point(transform(p));
            }
            self.byte(t.normals.len() as u8);
            for &n in &t.normals {
                self.point(n);
            }
            self.text(&termination(t));
        }
    }
    fn ray(&mut self, r: Ray) {
        self.byte(1);
        self.point(r.origin);
        self.point(r.direction)
    }
    fn head(&mut self, kind: u8, id: i64, model: i64, has: bool) {
        self.byte(kind);
        for n in [id, 0, 0, 0, 0, 0, model, 0] {
            self.delta(n)
        }
        self.text("");
        self.byte(has as u8)
    }
    fn body(&mut self, body: Option<Body>) {
        self.byte(body.is_some() as u8);
        if let Some(b) = body {
            self.delta(1);
            self.point(b.center);
            self.point(b.size);
            self.f(b.velocity.0);
            self.f(1.);
            self.f(b.low);
            self.f(b.high);
            self.delta(if b.high > b.low && b.velocity.0.abs() > 1e-6 {
                ((b.high - b.low) * 2000. / b.velocity.0.abs()).round() as i64
            } else {
                -1
            });
            self.byte(0);
            self.f(b.velocity.1);
            self.f(f64::NAN);
            self.f(f64::NAN);
            self.delta(-1);
        }
    }
    fn advice(&mut self, r: Ray, t: V, span: f64, faces: &[usize], normals: &[V], policy: bool) {
        self.ray(r);
        self.point(t);
        self.f(span);
        self.byte(faces.len() as u8);
        self.byte(policy as u8);
        self.byte(faces.len() as u8);
        for (&i, &n) in faces.iter().zip(normals) {
            self.delta(i as i64);
            self.point(n)
        }
    }
}
pub fn snapshot(engine: &Engine) -> io::Result<Vec<u8>> {
    snapshot_with_trace(engine, &[])
}

/// Optional diagnostics are independent of the geometry and tick streams.
pub fn snapshot_with_trace(
    engine: &Engine,
    events: &[diagnostics::Envelope],
) -> io::Result<Vec<u8>> {
    snapshot_with_layers(engine, events, SnapshotLayers::from(engine))
}

/// Presentation and release are independent of the raw trajectory used for
/// solver regression. All points here are in logical board coordinates.
pub struct SnapshotLayers<'a> {
    pub touch: Option<V>,
    pub presented: Option<&'a Trace>,
    pub shot: Option<(u64, &'a Trace)>,
}
impl<'a> From<&'a Engine> for SnapshotLayers<'a> {
    fn from(engine: &'a Engine) -> Self {
        Self {
            touch: engine.touch_point(),
            presented: None,
            shot: engine.shot_snapshot().map(|s| (s.stamp.id, &s.trace)),
        }
    }
}
pub fn snapshot_with_layers(
    engine: &Engine,
    events: &[diagnostics::Envelope],
    layers: SnapshotLayers<'_>,
) -> io::Result<Vec<u8>> {
    let b = engine.last.as_ref().ok_or_else(invalid)?;
    let pitch = asset::BOARDWIDTH / 20.;
    let point = |p: V| {
        V(
            asset::LEFT + p.0 * pitch,
            asset::BOTTOM + (p.1 - 42.) * pitch,
        )
    };
    let input = b.aim.ok_or_else(invalid)?;
    let ray = Ray {
        origin: point(input.origin),
        direction: input.direction,
    };
    let mut model = Record::default();
    model.head(8, 1, 1, false);
    for n in [
        asset::WIDTH as u32,
        asset::HEIGHT as u32,
        b.scene.edges.len() as u32,
    ] {
        model.0.extend(n.to_be_bytes())
    }
    for edge in &b.scene.edges {
        let (a, b) = (point(edge.a), point(edge.a + edge.d));
        model.point(a);
        model.point(b);
    }
    model.byte(1);
    model.point(V(asset::LEFT, asset::BOTTOM));
    model.f(pitch);
    let map_body = |p: Body| Body {
        center: point(p.center),
        size: p.size * pitch,
        velocity: p.velocity * pitch,
        low: p.low * pitch + asset::LEFT,
        high: p.high * pitch + asset::LEFT,
    };
    let player = b.body.map(map_body);
    let other = engine.other().map(map_body);
    let targets: Vec<_> = b
        .targets
        .iter()
        .map(|t| Target {
            center: point(t.center),
            radius: t.radius * pitch,
            velocity: t.velocity * pitch,
        })
        .collect();
    let trace =
        targeting::moving_field(b, b.body, engine.other()).solve(input, engine.policy.limit);
    let mut e = Record::default();
    e.head(11, 1, 1, true);
    e.ray(ray);
    e.ray(ray);
    e.body(player);
    e.path(Some(&trace), point);
    e.byte(engine.policy.limit as u8);
    e.byte(b.ammo.unwrap_or(255));
    e.0.extend([0; 6]);
    e.body(other);
    e.byte(1);
    e.delta(targets.len() as i64);
    for t in &targets {
        e.point(t.center);
        e.f(t.radius);
        e.point(t.velocity)
    }
    if let (Some(a), Some(p)) = (&engine.advice, engine.pivot)
        && let Some(target) = targets.get(a.target)
    {
        e.advice(
            Ray {
                origin: point(p),
                direction: a.dir,
            },
            target.center,
            a.span,
            &a.faces,
            &a.normals,
            engine.policy.nearest,
        )
    } else {
        e.byte(0)
    }
    if let (Some(w), Some(body)) = (&engine.window, player)
        && let Some(target) = targets.get(w.route.target)
    {
        let now = engine.stamp().ok_or_else(invalid)?.us;
        e.byte(1);
        e.point(point((w.a + w.b) * 0.5));
        e.point(point(w.a));
        e.point(point(w.b));
        e.point(body.size);
        e.delta(w.start.saturating_sub(now) as i64);
        e.delta(w.stop.saturating_sub(now) as i64);
        let r = &w.route;
        e.advice(
            Ray {
                origin: point(w.ray.origin),
                direction: r.dir,
            },
            target.center,
            r.span,
            &r.faces,
            &r.normals,
            engine.policy.nearest,
        );
        e.byte(layers.presented.map_or(w.ready, |p| w.ready_for(Some(p))) as u8);
    } else {
        e.byte(0)
    }
    e.delta(engine.plan_id().unwrap_or(0) as i64);
    e.byte(layers.touch.is_some() as u8);
    if let Some(t) = layers.touch {
        e.point(point(t));
    }
    e.path(layers.presented, point);
    e.delta(layers.shot.map_or(0, |(id, _)| id as i64));
    e.path(layers.shot.map(|(_, path)| path), point);
    e.head(19, 0, 0, false);
    let ms = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let manifest = format!(
        r#"{{"schema":4,"game":"lastwar","feature":"event_ricochet","algorithm":"rust-session-1","version":"{}","device":"Desktop","format":"snapshot","title":"Ricochet","created":{ms},"durationUs":0,"lastFrame":1,"status":"complete","audio":false}}"#,
        env!("CARGO_PKG_VERSION")
    );
    let mut result = Cursor::new(Vec::new());
    let ticks = RECORDING.encode(&e.0, 2)?;
    let scenes = RECORDING.encode(&model.0, 1)?;
    let mut entries = vec![
        ("manifest.json", manifest.as_bytes()),
        ("events.bin", ticks.as_slice()),
        ("scenes.bin", scenes.as_slice()),
        ("timeline.idx", &[0; 24]),
    ];
    let encoded;
    if !events.is_empty() {
        encoded = diagnostics::encode_events(events)?;
        entries.push(("trace.evt", encoded.as_slice()));
    }
    archive(&mut result, &entries)?;
    Ok(result.into_inner())
}
