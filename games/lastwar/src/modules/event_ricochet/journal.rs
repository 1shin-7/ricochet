//! Read the Android v1-v4 stream in place. Models and analysis events share a clock.
use super::physics::termination;
use diagnostics::{Reader, invalid};
use geometry::*;
use std::{collections::HashMap, io, path::Path, sync::Arc};
#[derive(Default, Debug)]
pub struct Report {
    pub paths: usize,
    pub mismatches: usize,
    pub max_error: f64,
    pub snapshots: Vec<Snapshot>,
    pub encoded: usize,
}
#[derive(Debug)]
pub struct Snapshot {
    pub id: i64,
    pub us: i64,
    pub scene: Arc<Scene>,
    pub player: Option<Body>,
    pub other: Option<Body>,
    pub layers: RecordedLayers,
    pub targets: Vec<Target>,
    pub ray: Ray,
    pub trace: Trace,
    pub limit: usize,
    pub advice: Option<Ray>,
    pub release: Option<(V, V, Ray, bool)>,
}
#[derive(Default, Debug)]
pub struct RecordedLayers {
    pub plan_id: i64,
    pub touch_point: Option<V>,
    pub presented: Option<Trace>,
    pub shot_id: i64,
    pub shot: Option<Trace>,
}
fn layer(r: &mut Reader) -> io::Result<Option<Trace>> {
    if !r.flag()? {
        return Ok(None);
    }
    let mut t = Trace::default();
    for _ in 0..r.byte()? {
        t.points.push(v(r)?)
    }
    for _ in 0..r.byte()? {
        t.normals.push(v(r)?)
    }
    let reason = r.short_bytes()?;
    if let Some(i) = reason.strip_prefix(b"target ") {
        t.target = std::str::from_utf8(i).ok().and_then(|s| s.parse().ok())
    }
    Ok(Some(t))
}
fn v(r: &mut Reader) -> io::Result<V> {
    let p = V(r.double()?, r.double()?);
    if p.0.is_finite() && p.1.is_finite() {
        Ok(p)
    } else {
        Err(invalid())
    }
}
fn ray(r: &mut Reader) -> io::Result<Option<Ray>> {
    Ok(if r.flag()? {
        Some(Ray {
            origin: v(r)?,
            direction: v(r)?,
        })
    } else {
        None
    })
}
fn body(r: &mut Reader, vers: u8) -> io::Result<Option<Body>> {
    if !r.flag()? {
        return Ok(None);
    }
    r.delta()?;
    let center = v(r)?;
    let size = v(r)?;
    let vx = r.double()?;
    r.double()?;
    let low = r.double()?;
    let high = r.double()?;
    r.delta()?;
    r.flag()?;
    let vy = if vers >= 2 {
        let y = r.double()?;
        r.bytes(16)?;
        r.delta()?;
        y
    } else {
        0.
    };
    Ok(Some(Body {
        center,
        size,
        velocity: V(vx, vy),
        low,
        high,
    }))
}
fn suggestion(r: &mut Reader, vers: u8) -> io::Result<Option<Ray>> {
    let value = ray(r)?;
    if value.is_some() {
        r.bytes(26)?;
        if vers >= 3 {
            for _ in 0..r.byte()? {
                r.delta()?;
                v(r)?;
            }
        }
    }
    Ok(value)
}
pub fn replay(path: &Path, keep: bool) -> io::Result<Report> {
    let mut models = HashMap::<i64, (Arc<Scene>, Option<super::Transform>)>::new();
    let mut result = Report::default();
    super::RECORDING.read_recording(
        path,
        &["scenes.bin", "events.bin"],
        |version, count, data| {
            let mut r = Reader(data);
            let (mut id, mut us) = (0i64, 0i64);
            for _ in 0..count {
                let kind = r.byte()?;
                id = id.checked_add(r.delta()?).ok_or_else(invalid)?;
                us = us.checked_add(r.delta()?).ok_or_else(invalid)?;
                for _ in 0..4 {
                    r.delta()?;
                }
                let model = r.delta()?;
                r.delta()?;
                r.short_bytes()?;
                if kind == 1 {
                    result.encoded += 1
                }
                if r.flag()? {
                    ray(&mut r)?;
                    let aim = ray(&mut r)?;
                    let player = body(&mut r, version)?;
                    let recorded = if r.flag()? {
                        let pts = (0..r.byte()?)
                            .map(|_| v(&mut r))
                            .collect::<io::Result<Vec<_>>>()?;
                        let normals = (0..r.byte()?)
                            .map(|_| v(&mut r))
                            .collect::<io::Result<Vec<_>>>()?;
                        Some((pts, normals, r.short_bytes()?))
                    } else {
                        None
                    };
                    let limit = r.byte()? as usize;
                    r.byte()?;
                    if r.flag()? {
                        v(&mut r)?;
                    }
                    ray(&mut r)?;
                    r.delta()?;
                    r.delta()?;
                    r.short_bytes()?;
                    let mut targets = vec![];
                    let mut advice = None;
                    let mut release = None;
                    let (other, timed) = if version >= 2 {
                        let other = body(&mut r, version)?;
                        let timed = r.flag()?;
                        let n = r.delta()?;
                        if !(0..=256).contains(&n) {
                            return Err(invalid());
                        }
                        for _ in 0..n {
                            targets.push(Target {
                                center: v(&mut r)?,
                                radius: r.double()?,
                                velocity: v(&mut r)?,
                            })
                        }
                        advice = suggestion(&mut r, version)?;
                        if version >= 3 && r.flag()? {
                            v(&mut r)?;
                            let a = v(&mut r)?;
                            let b = v(&mut r)?;
                            v(&mut r)?;
                            r.delta()?;
                            r.delta()?;
                            let aim = suggestion(&mut r, version)?.ok_or_else(invalid)?;
                            release = Some((a, b, aim, r.flag()?))
                        }
                        (other, timed)
                    } else {
                        (None, false)
                    };
                    let mut layers = if version >= 4 {
                        RecordedLayers {
                            plan_id: r.delta()?,
                            touch_point: if r.flag()? { Some(v(&mut r)?) } else { None },
                            presented: layer(&mut r)?,
                            shot_id: r.delta()?,
                            shot: layer(&mut r)?,
                        }
                    } else {
                        RecordedLayers::default()
                    };
                    if let Some((points, normals, end)) = recorded {
                        let (scene, transform) = models.get(&model).ok_or_else(invalid)?;
                        let input = aim.ok_or_else(invalid)?;
                        use super::kernel::Request;
                        let request = Request {
                            scene,
                            player,
                            other,
                            targets: &targets,
                            ray: input,
                            limit,
                        };
                        let path = request.replay(*transform, timed);
                        let err = points
                            .iter()
                            .zip(&path.points)
                            .chain(normals.iter().zip(&path.normals))
                            .map(|(&a, &b)| (a - b).len())
                            .fold(0., f64::max);
                        result.paths += 1;
                        result.max_error = result.max_error.max(err);
                        if err > 1e-6
                            || points.len() != path.points.len()
                            || normals.len() != path.normals.len()
                            || termination(&path).as_bytes() != end
                        {
                            result.mismatches += 1;
                            if result.mismatches <= 3 {
                                eprintln!(
                                    "frame {id}: expected {:?}, observed {}, error {err}",
                                    String::from_utf8_lossy(end),
                                    termination(&path)
                                )
                            }
                        }
                        if keep {
                            if kind == 12 {
                                layers.shot_id = id;
                                layers.shot = Some(path.clone());
                            }
                            result.snapshots.push(Snapshot {
                                layers,
                                id,
                                us,
                                scene: scene.clone(),
                                player,
                                other,
                                targets,
                                ray: input,
                                trace: path,
                                limit,
                                advice,
                                release,
                            })
                        }
                    } else if keep && let Some(frozen) = &layers.shot {
                        // A shot can stay on screen for several frames with no
                        // new aim. Keep those frames without solving a stale ray.
                        let (scene, _) = models.get(&model).ok_or_else(invalid)?;
                        let [first, next, ..] = frozen.points.as_slice() else {
                            return Err(invalid());
                        };
                        let ray = Ray {
                            origin: *first,
                            direction: (*next - *first).unit(),
                        };
                        result.snapshots.push(Snapshot {
                            layers,
                            id,
                            us,
                            scene: scene.clone(),
                            player,
                            other,
                            targets,
                            ray,
                            trace: Trace::default(),
                            limit,
                            advice,
                            release,
                        });
                    }
                }
                if kind == 8 {
                    let size = V(r.u32()? as f64, r.u32()? as f64);
                    let n = r.u32()?;
                    if n > 32768 {
                        return Err(invalid());
                    }
                    let mut edges = Vec::with_capacity(n as usize);
                    for _ in 0..n {
                        edges.push(Edge::new(v(&mut r)?, v(&mut r)?))
                    }
                    let transform = if version >= 4 && r.flag()? {
                        let V(left, floor) = v(&mut r)?;
                        let pitch = r.double()?;
                        if !pitch.is_finite() || pitch <= 0. {
                            return Err(invalid());
                        }
                        Some(super::Transform { left, floor, pitch })
                    } else {
                        None
                    };
                    models.insert(model, (Arc::new(Scene { size, edges }), transform));
                }
            }
            if !r.0.is_empty() {
                return Err(invalid());
            }
            Ok(())
        },
    )?;
    Ok(result)
}
