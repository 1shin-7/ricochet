//! A plane is borrowed only for the synchronous call from ImageReader.
use vision::{Format, Frame};

pub struct Plane {
    pub width: usize,
    pub height: usize,
    pub row_stride: usize,
    pub pixel_stride: usize,
    pub format: Format,
}

impl Plane {
    fn borrow<'a>(&self, bytes: &'a [u8]) -> Option<Frame<'a>> {
        Frame::new(
            bytes,
            self.width,
            self.height,
            self.row_stride,
            self.pixel_stride,
            self.format,
        )
    }
}

#[derive(Default)]
pub struct PlaneStream {
    previous: Option<(u64, u64)>,
    dimensions: (usize, usize),
    revision: u64,
}

pub struct Sample<'a> {
    pub frame: Frame<'a>,
    pub revision: u64,
    pub resized: bool,
}

impl PlaneStream {
    pub fn reset(&mut self) {
        self.previous = None;
        self.dimensions = (0, 0);
    }

    pub fn acquire<'a>(
        &mut self,
        plane: Plane,
        bytes: &'a [u8],
        id: u64,
        us: u64,
    ) -> Option<Sample<'a>> {
        // Distinct pictures can share a presentation timestamp. Seeking starts
        // a new stream explicitly, before the first picture at the new cursor.
        if self.previous.is_some_and(|(i, t)| id <= i || us < t) {
            return None;
        }
        let frame = plane.borrow(bytes)?;
        let dimensions = (frame.width, frame.height);
        let resized = self.dimensions != dimensions;
        if resized {
            self.revision = self.revision.checked_add(1)?;
            self.dimensions = dimensions;
        }
        self.previous = Some((id, us));
        Some(Sample {
            frame,
            revision: self.revision,
            resized,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plane(width: usize, row_stride: usize) -> Plane {
        Plane {
            width,
            height: 2,
            row_stride,
            pixel_stride: 4,
            format: Format::Bgra,
        }
    }

    #[test]
    fn late_resize_and_truncation_cannot_change_the_live_layout() {
        let mut source = PlaneStream::default();
        let pixels = std::array::from_fn::<_, 32, _>(|i| i as u8);
        let first = source.acquire(plane(2, 8), &pixels, 4, 300).unwrap();
        assert!(source.acquire(plane(3, 12), &pixels, 3, 301).is_none());
        assert!(source.acquire(plane(3, 12), &pixels, 6, 299).is_none());
        assert!(
            source
                .acquire(plane(3, 12), &pixels[..22], 6, 300)
                .is_none()
        );
        let padded = source.acquire(plane(2, 12), &pixels[..19], 6, 300).unwrap();
        assert_eq!(padded.frame.at(1, 1), [18, 17, 16]);
        assert!(!padded.resized);
        assert_eq!(padded.revision, first.revision);
        let resized = source.acquire(plane(3, 12), &pixels, 7, 301).unwrap();
        assert!(resized.resized && resized.revision > padded.revision);
        source.reset();
        let seek = source.acquire(plane(3, 12), &pixels, 0, 0).unwrap();
        assert!(seek.resized && seek.revision > resized.revision);
    }
}
