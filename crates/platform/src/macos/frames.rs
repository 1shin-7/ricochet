use image::RgbaImage;
use runtime::Stamp;

#[derive(Default)]
pub(crate) struct Clock {
    stamp: Stamp,
    start: Option<u64>,
    dimensions: Option<(u32, u32, u32)>,
}

impl Clock {
    pub(crate) fn pause(&mut self) {
        self.dimensions = None;
    }

    pub(crate) fn next(&mut self, time: u64, size: (u32, u32, u32)) -> Stamp {
        if self.dimensions.replace(size) != Some(size) {
            self.stamp.revision += 1;
        }
        self.stamp.id += 1;
        self.stamp.us = time.saturating_sub(*self.start.get_or_insert(time));
        self.stamp
    }
}

pub(crate) fn convert(
    raw: &[u8],
    width: u32,
    height: u32,
    stride: usize,
    mut bytes: Vec<u8>,
) -> Option<RgbaImage> {
    let len = width.checked_mul(height)?;
    let row = width as usize * 4;
    if !(1..=34_000_000).contains(&len)
        || stride < row
        || raw.len() < stride.checked_mul(height as usize - 1)?.checked_add(row)?
    {
        return None;
    }
    bytes.clear();
    bytes.try_reserve_exact(len as usize * 4).ok()?;
    for source in raw.chunks(stride).take(height as usize) {
        let start = bytes.len();
        bytes.extend_from_slice(&source[..row]);
        for pixel in bytes[start..].as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
    }
    RgbaImage::from_raw(width, height, bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stride_padding_is_ignored_and_bgra_channels_are_converted() {
        let raw = [1, 2, 3, 4, 50, 40, 8, 9, 10, 11, 12, 13];
        let pic = convert(&raw, 1, 2, 6, vec![]).unwrap();
        assert_eq!(pic.as_raw(), &[3, 2, 1, 4, 10, 9, 8, 11]);
        assert!(convert(&raw[..9], 1, 2, 6, vec![]).is_none());
        assert!(convert(&raw, 2, 1, 6, vec![]).is_none());
    }

    #[test]
    fn moving_keeps_model_but_resume_and_dpi_changes_reset_it() {
        let mut clock = Clock::default();
        let a = clock.next(1_000, (640, 480, 96));
        let b = clock.next(1_015, (640, 480, 96));
        let c = clock.next(1_030, (640, 480, 192));
        clock.pause();
        let d = clock.next(1_040, (640, 480, 192));
        assert_eq!((a.us, b.us, c.us, d.us), (0, 15, 30, 40));
        assert_eq!(a.revision, b.revision);
        assert!(a.id < b.id && b.revision < c.revision && c.revision < d.revision);
    }
}
