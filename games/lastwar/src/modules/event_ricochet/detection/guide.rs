use super::*;

pub(super) fn hint(previous: &Board, body: Option<Body>) -> Option<Ray> {
    let mut ray = previous.aim?;
    match (previous.body, body) {
        (Some(old), Some(new)) => {
            let delta = new.center - old.center;
            if delta.len() > 2. {
                return None;
            }
            ray.origin = ray.origin + delta;
        }
        (None, None) => {}
        _ => return None,
    }
    Some(ray)
}

/// Refit actual dashes near the previous line. If they are missing, too
/// short, or imply a large turn, search the whole client in this same frame.
pub(super) fn guide(
    f: Frame,
    view: Viewport,
    t: Transform,
    body: Option<Body>,
    scene: &Scene,
    work: &mut Scratch,
    hint: Option<Ray>,
) -> Option<Ray> {
    work.guide_samples = 0;
    work.shooter = None;
    let pivot = body.map(|b| b.center - V(0., 2.5));
    if let Some(ray) = hint
        && collect(f, view, t, work, Some(ray))
        && let Some(aim) = fit(f, t, pivot, scene, work, Some(ray))
        && aim.direction.dot(ray.direction) > 0.999
        && (aim.origin - ray.origin).len() < 1.1
    {
        return Some(aim);
    }
    if !collect(f, view, t, work, None) {
        return None;
    }
    fit(f, t, pivot, scene, work, None)
}

fn collect(f: Frame, view: Viewport, t: Transform, work: &mut Scratch, hint: Option<Ray>) -> bool {
    let client = view.client;
    let pts = &mut work.points;
    pts.clear();
    let step = (t.pitch / 15.).round().max(1.) as usize;
    let top = (client.y + client.h * 0.05) as usize;
    let left = client.x as usize;
    let right = (client.x + client.w) as usize;
    let band = hint.map(|r| (t.screen(r.origin), r.direction, 0.85 * t.pitch));
    for y in (top..(client.y + client.h) as usize).step_by(step) {
        let (mut start, mut end) = (left, right);
        if let Some((origin, d, radius)) = band {
            let dy = (y as f64 - origin.1) * d.0;
            if d.1.abs() < 0.01 {
                let mid = (left + right) as f64 * 0.5;
                if ((mid - origin.0) * d.1 - dy).abs() > radius + client.w * 0.5 * d.1.abs() {
                    continue;
                }
            } else {
                let center = origin.0 + dy / d.1;
                let width = radius / d.1.abs();
                let lo = (center - width) as usize;
                end = end.min((center + width).ceil() as usize);
                if end <= left || lo >= end {
                    continue;
                }
                // Preserve the full scan's sampling phase so small movements
                // cannot change the fitted line just by shifting the band.
                start += lo.saturating_sub(left).div_ceil(step) * step;
            }
        }
        work.guide_samples += end.saturating_sub(start).div_ceil(step);
        for x in (start..end).step_by(step) {
            let pixel = f.at(x, y);
            let guide = if view.mobile {
                mobile_dash(pixel)
            } else {
                dash(pixel)
            };
            if guide && !view.tray.contains(x as f64, y as f64) {
                pts.push(t.logical(V(x as f64, y as f64)));
                if pts.len() > 15000 {
                    return false;
                }
            }
        }
    }
    pts.len() >= 20
}

fn dominant(pts: &[V], pivot: Option<V>) -> (V, f64) {
    static AXES: std::sync::LazyLock<[V; 180]> = std::sync::LazyLock::new(|| {
        std::array::from_fn(|a| V(1., 0.).rotated((a as f64).to_radians()))
    });
    let mut bins = [0u16; 2400];
    let mut peak = 0;
    let mut best = (V::default(), 0.);
    for &d in AXES.iter() {
        bins.fill(0);
        let anchor = pivot.map(|q| q.cross(d));
        for p in pts.iter() {
            let offset = p.cross(d);
            if anchor.is_some_and(|q| (offset - q).abs() > 2.7) {
                continue;
            }
            let i = (offset * 6. + 1200.).round() as usize;
            if !(1..2399).contains(&i) {
                continue;
            }
            bins[i] += 1;
            let n = bins[i] + bins[i - 1] + bins[i + 1];
            if n > peak {
                peak = n;
                best = (d, (i as f64 - 1200.) / 6.)
            }
        }
    }
    best
}

fn fit(
    f: Frame,
    t: Transform,
    pivot: Option<V>,
    scene: &Scene,
    work: &mut Scratch,
    hint: Option<Ray>,
) -> Option<Ray> {
    let pts = &work.points;
    let (mut d, mut c) = hint.map_or_else(
        || dominant(pts, pivot),
        |r| (r.direction, r.origin.cross(r.direction)),
    );
    let mut center = V::default();
    for tol in [0.36, 0.18, 0.15] {
        let mut sum = V::default();
        let mut n = 0.;
        let (mut xx, mut xy, mut yy) = (0., 0., 0.);
        for &p in pts.iter() {
            if (p.cross(d) - c).abs() > tol {
                continue;
            }
            sum = sum + p;
            n += 1.;
            xx += p.0 * p.0;
            xy += p.0 * p.1;
            yy += p.1 * p.1
        }
        if n < 20. {
            return None;
        }
        center = sum * (1. / n);
        d = V(1., 0.).rotated(
            0.5 * (2. * (xy - sum.0 * center.1))
                .atan2(xx - sum.0 * center.0 - yy + sum.1 * center.1),
        );
        c = center.cross(d);
    }
    let ts = &mut work.offsets;
    ts.clear();
    ts.extend(
        pts.iter()
            .filter(|p| (p.cross(d) - c).abs() < 0.16)
            .map(|p| (*p - center).dot(d)),
    );
    ts.sort_by(f64::total_cmp);
    let (mut lo, mut hi, mut count) = (None, 0., 0);
    let mut record = |a, b| {
        lo.get_or_insert(a);
        hi = b;
        count += 1;
    };
    let mut start = *ts.first()?;
    let mut end = start;
    for &x in ts.iter() {
        if x - end > 0.16 {
            if (0.25..0.87).contains(&(end - start)) {
                record(start, end)
            }
            start = x
        }
        end = x
    }
    if (0.25..0.87).contains(&(end - start)) {
        record(start, end)
    }
    if count < 3 {
        return None;
    }
    let lo = lo?;
    if hint.is_some() && (count < 5 || hi - lo < 5.) {
        return None;
    }
    let forward = Ray {
        origin: center + d * (lo - 0.1),
        direction: d,
    };
    let backward = Ray {
        origin: center + d * (hi + 0.1),
        direction: d * (-1.),
    };
    if let Some(pivot) = pivot {
        let ray = if (pivot - center).dot(d) > (lo + hi) / 2. {
            backward
        } else {
            forward
        };
        return physics::visible_launch(scene, ray, Some(pivot));
    }
    // The arm and muzzle can put the first dash several tiles away from
    // the coat. Only pixels behind each candidate muzzle identify its owner.
    let behind = |ray: Ray| {
        let d = ray.direction;
        let mut sum = V::default();
        let mut count = 0;
        for i in 0..36 {
            for j in -18..=18 {
                let q = ray.origin - d * (i as f64 / 6.) + V(-d.1, d.0) * (j as f64 / 6.);
                let p = t.screen(q);
                if player(f.sample(p.0, p.1)) {
                    sum = sum + q;
                    count += 1;
                }
            }
        }
        (count, (count >= 8).then(|| sum * (1. / count as f64)))
    };
    let a = behind(forward);
    let b = behind(backward);
    let (ray, anchor) = if b.0 > a.0 {
        (backward, b.1)
    } else {
        (forward, a.1)
    };
    work.shooter = anchor;
    physics::visible_launch(scene, ray, anchor)
}

#[test]
fn first_visible_dash_beyond_a_thin_wall_still_hits_the_near_face() {
    let mut cells = vec![0; 840];
    cells[31 * 20 + 10] = 15;
    let scene = build_scene(&cells);
    let t = Transform {
        left: 0.,
        floor: 840.,
        pitch: 20.,
    };
    let mut pixels = vec![0; 400 * 840 * 3];
    for y in 628..633 {
        for x in 230..350 {
            if x % 18 < 11 {
                let i = (y * 400 + x) * 3;
                pixels[i..i + 3].copy_from_slice(&[250, 222, 5]);
            }
        }
    }
    for y in 620..640 {
        for x in 159..176 {
            let i = (y * 400 + x) * 3;
            pixels[i..i + 3].copy_from_slice(&[56, 100, 8]);
        }
    }
    let frame = Frame::new(&pixels, 400, 840, 1200, 3, runtime::Format::Rgb).unwrap();
    let platform = Body {
        center: V(8., 34.),
        size: V(4., 1.),
        velocity: V::default(),
        low: f64::NAN,
        high: f64::NAN,
    };
    for body in [Some(platform), None] {
        let aim = guide(
            frame,
            Viewport::new(frame.rect()),
            t,
            body,
            &scene,
            &mut Scratch::default(),
            None,
        )
        .unwrap();
        let tr = physics::Field::new(&scene, body, None, &[], 100.).solve(aim, 1);
        assert!(
            (tr.points[1].0 - 10.).abs() < 1e-6,
            "missed first wall at {aim:?}"
        );
    }
}
