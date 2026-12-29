//! Native-endian direct-buffer codec for Bridge.trace.
use geometry::*;
use lastwar::event_ricochet::kernel::Request;
struct Input<'a>(std::slice::Iter<'a, f64>);
impl Input<'_> {
    fn d(&mut self) -> Option<f64> {
        self.0.next().copied()
    }
    fn point(&mut self) -> Option<V> {
        let p = V(self.d()?, self.d()?);
        (p.0.is_finite() && p.1.is_finite()).then_some(p)
    }
    fn size(&mut self) -> Option<V> {
        let p = self.point()?;
        (p.0 > 0. && p.1 > 0.).then_some(p)
    }
    fn count(&mut self, max: usize) -> Option<usize> {
        let n = self.d()?;
        (n.fract() == 0. && (0.0..=max as f64).contains(&n)).then_some(n as usize)
    }
    fn body(&mut self) -> Option<Option<Body>> {
        if self.count(1)? == 0 {
            return Some(None);
        }
        Some(Some(Body {
            center: self.point()?,
            size: self.size()?,
            velocity: self.point()?,
            low: self.d().filter(|x| !x.is_infinite())?,
            high: self.d().filter(|x| !x.is_infinite())?,
        }))
    }
}
pub(super) fn process(data: &mut [f64], used: usize) -> Option<i32> {
    let mut input = Input(data.get(..used)?.iter());
    if input.d()? != 2. {
        return None;
    }
    let transform = if input.count(1)? == 1 {
        let V(left, floor) = input.point()?;
        let pitch = input.d().filter(|s| s.is_finite() && *s > 0.)?;
        Some(lastwar::Transform { left, floor, pitch })
    } else {
        None
    };
    let timed = input.count(1)? == 1;
    let size = input.size()?;
    let ray = Ray {
        origin: input.point()?,
        direction: input.point()?,
    };
    let limit = input.count(64)?;
    let player = input.body()?;
    let other = input.body()?;
    let n = input.count(256)?;
    let mut targets = Vec::with_capacity(n);
    for _ in 0..n {
        targets.push(Target {
            center: input.point()?,
            radius: input.d().filter(|x| x.is_finite() && *x > 0.)?,
            velocity: input.point()?,
        })
    }
    let count = input.count(32768)?;
    if input.0.len() != count * 4 {
        return None;
    }
    let mut scene = Scene {
        size,
        edges: Vec::with_capacity(count),
    };
    for _ in 0..count {
        scene.edges.push(Edge::new(input.point()?, input.point()?))
    }
    let request = Request {
        scene: &scene,
        player,
        other,
        targets: &targets,
        ray,
        limit,
    };
    let tr = request.replay(transform, timed);
    let mut i = 0;
    let mut write = |s: &[f64]| -> Option<()> {
        data.get_mut(i..i + s.len())?.copy_from_slice(s);
        i += s.len();
        Some(())
    };
    let status = match tr.end {
        "reflection limit" => 0,
        "range" => 1,
        "escaped" => 2,
        "invalid direction" => 3,
        "ambiguous corner" => 4,
        "target" => 5 + tr.target?,
        _ => return None,
    };
    write(&[
        status as f64,
        tr.points.len() as f64,
        tr.normals.len() as f64,
    ])?;
    for p in tr.points.into_iter().chain(tr.normals) {
        write(&[p.0, p.1])?
    }
    Some(i as i32)
}
#[cfg(test)]
mod tests {
    use super::process;
    fn request() -> [f64; 64] {
        let mut data = [0.; 64];
        data[..19].copy_from_slice(&[
            2., 0., 1., 40., 40., 10., 20., 1., 0., 0., 0., 0., 1., 20., 20., 1., 0., 0., 0.,
        ]);
        data
    }
    #[test]
    fn rejects_invalid_geometry_and_protocol() {
        for (i, x) in [
            (0, 1.),
            (1, 2.),
            (2, 2.),
            (3, -1.),
            (5, f64::NAN),
            (9, 0.5),
            (10, 2.),
            (12, -1.),
            (15, 0.),
            (18, 1.),
        ] {
            let mut data = request();
            data[i] = x;
            assert!(process(&mut data, 19).is_none(), "index {i}");
        }
        assert!(process(&mut request(), 20).is_none());
    }
    #[test]
    fn encodes_first_target_contact_in_screen_coordinates() {
        let mut data = request();
        assert_eq!(process(&mut data, 19), Some(7));
        assert_eq!(&data[..7], &[5., 2., 0., 10., 20., 19., 20.]);
    }
}
