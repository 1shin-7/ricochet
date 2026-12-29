pub mod assets;
pub mod provider;
use layout::Rect;
#[derive(Clone, Copy, Debug)]
pub enum Format {
    Rgba,
    Bgra,
    Rgb,
}
#[derive(Clone, Copy)]
pub struct Frame<'a> {
    data: &'a [u8],
    pub width: usize,
    pub height: usize,
    stride: usize,
    step: usize,
    format: Format,
}
pub type Pixel = [u8; 3];
/// Byte offsets for a sparse horizontal scan, bound to a validated plane.
pub struct Columns<'a, const N: usize> {
    frame: Frame<'a>,
    offsets: [usize; N],
}

impl<const N: usize> Columns<'_, N> {
    #[inline]
    pub fn row(&self, y: usize) -> impl Fn(usize) -> Pixel + '_ {
        let data = &self.frame.data[y * self.frame.stride..];
        let bgra = matches!(self.frame.format, Format::Bgra);
        move |x| {
            let i = self.offsets[x];
            let [a, b, c] = *data[i..].first_chunk::<3>().unwrap();
            if bgra { [c, b, a] } else { [a, b, c] }
        }
    }
}

impl<'a> Frame<'a> {
    pub fn columns<const N: usize>(self, x: impl Fn(usize) -> f64) -> Columns<'a, N> {
        Columns {
            frame: self,
            offsets: std::array::from_fn(|i| {
                (x(i).round() as usize).min(self.width - 1) * self.step
            }),
        }
    }
    pub fn new(
        data: &'a [u8],
        width: usize,
        height: usize,
        stride: usize,
        step: usize,
        format: Format,
    ) -> Option<Self> {
        if width == 0 || height == 0 || step < 3 || width > 32768 || height > 32768 {
            return None;
        }
        let row = (width - 1).checked_mul(step)?.checked_add(3)?;
        if row > stride || (height - 1).checked_mul(stride)?.checked_add(row)? > data.len() {
            return None;
        }
        Some(Self {
            data,
            width,
            height,
            stride,
            step,
            format,
        })
    }
    pub fn rect(self) -> Rect {
        Rect::new(0., 0., self.width as _, self.height as _)
    }
    #[inline]
    pub fn at(self, x: usize, y: usize) -> Pixel {
        let i = y * self.stride + x * self.step;
        let d = self.data;
        if matches!(self.format, Format::Bgra) {
            [d[i + 2], d[i + 1], d[i]]
        } else {
            [d[i], d[i + 1], d[i + 2]]
        }
    }
    pub fn sample(self, x: f64, y: f64) -> Pixel {
        self.at(
            (x.round() as usize).min(self.width - 1),
            (y.round() as usize).min(self.height - 1),
        )
    }
    pub fn density(self, area: Rect, n: usize, rule: impl Fn(Pixel) -> bool) -> f64 {
        // Precompute the common 16x16 grid. Preserve clipping before rounding,
        // including at the last column of a partially padded image.
        if n == 16 {
            let xs: [f64; 16] = std::array::from_fn(|i| area.uv((i as f64 + 0.5) / 16., 0.).0);
            let columns = self.columns::<16>(|i| xs[i]);
            let mut count = 0;
            for j in 0..16 {
                let y = area.uv(0., (j as f64 + 0.5) / 16.).1;
                if !(0.0..self.height as f64).contains(&y) {
                    continue;
                }
                let sample = columns.row((y.round() as usize).min(self.height - 1));
                for (i, x) in xs.iter().enumerate() {
                    if (0.0..self.width as f64).contains(x) && rule(sample(i)) {
                        count += 1;
                    }
                }
            }
            return count as f64 / 256.;
        }
        let mut count = 0;
        for j in 0..n {
            for i in 0..n {
                let (x, y) = area.uv((i as f64 + 0.5) / n as f64, (j as f64 + 0.5) / n as f64);
                if self.rect().contains(x, y) && rule(self.sample(x, y)) {
                    count += 1
                }
            }
        }
        count as f64 / (n * n) as f64
    }
}
pub struct Pattern(Vec<(usize, usize, Pixel)>);
impl Pattern {
    pub fn bind(rect: Rect, points: &[(f64, f64, Pixel)]) -> Self {
        Self(
            points
                .iter()
                .map(|&(u, v, c)| {
                    let (x, y) = rect.uv(u, v);
                    (x.round() as _, y.round() as _, c)
                })
                .collect(),
        )
    }
    pub fn similarity(&self, f: Frame<'_>) -> f64 {
        if self.0.is_empty() {
            return 0.;
        }
        let mut sum = 0u64;
        for &(x, y, c) in &self.0 {
            if x >= f.width || y >= f.height {
                return 0.;
            }
            for (a, b) in f.at(x, y).into_iter().zip(c) {
                sum += a.abs_diff(b) as u64
            }
        }
        1. - sum as f64 / (765. * self.0.len() as f64)
    }
}
#[test]
fn padded_bgra() {
    let row = [0, 0, 255, 0, 0, 0, 0, 0, 255, 0, 0];
    let f = Frame::new(&row, 1, 2, 8, 4, Format::Bgra).unwrap();
    assert_eq!(f.at(0, 1), [0, 0, 255]);
    assert_eq!(f.at(0, 0), [255, 0, 0]);
    assert!(Frame::new(&row[..10], 1, 2, 8, 4, Format::Bgra).is_none());
    assert!(Frame::new(&row, 1, 3, usize::MAX, 4, Format::Bgra).is_none());
}

#[test]
fn sparse_grid_uses_the_same_pixels_at_clipped_and_padded_edges() {
    let bytes = std::array::from_fn::<_, 35, _>(|i| (i * 7) as u8);
    for format in [Format::Rgba, Format::Bgra, Format::Rgb] {
        let f = Frame::new(&bytes, 3, 3, 12, 4, format).unwrap();
        let columns = f.columns::<4>(|i| [-1., 0.5, 1.5, 3.][i]);
        let row = columns.row(2);
        assert_eq!(row(0), f.at(0, 2));
        assert_eq!(row(1), f.at(1, 2));
        assert_eq!(row(2), f.at(2, 2));
        assert_eq!(row(3), f.at(2, 2));
        let region = Rect::new(-0.75, -1., 4., 5.);
        let mut count = 0;
        for y in 0..16 {
            for x in 0..16 {
                let (u, v) = region.uv((x as f64 + 0.5) / 16., (y as f64 + 0.5) / 16.);
                if f.rect().contains(u, v) && f.sample(u, v)[0] > 120 {
                    count += 1;
                }
            }
        }
        assert_eq!(f.density(region, 16, |p| p[0] > 120), count as f64 / 256.);
    }
}
