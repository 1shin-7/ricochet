//! A fixture-backed source exercises the live frame boundary without OS calls.
use image::RgbaImage;
use lastwar::session::Engine;
use ricochet::{Source, application::Options};
use ricochet_platform::{CapturedFrame, FrameSource, Placement};
use runtime::Stamp;
use std::{cell::Cell, time::Instant};

struct Recorded {
    frame: RgbaImage,
    at: Instant,
    placement: Placement,
    id: u64,
}
impl CapturedFrame for Recorded {
    fn stamp(&self) -> Stamp {
        Stamp {
            id: self.id,
            us: self.id * 11_111,
            revision: 1,
        }
    }
    fn captured(&self) -> Instant {
        self.at
    }
    fn placement(&self) -> Placement {
        self.placement
    }
    fn pic(&self) -> &RgbaImage {
        &self.frame
    }
    fn take_pixels(&mut self) -> RgbaImage {
        std::mem::take(&mut self.frame)
    }
}

struct Fixture {
    image: RgbaImage,
    bounds: Placement,
    counter: Cell<u64>,
}
impl FrameSource for Fixture {
    fn latest(&self) -> Option<Box<dyn CapturedFrame>> {
        let id = self.counter.get() + 1;
        self.counter.set(id);
        Some(Box::new(Recorded {
            frame: self.image.clone(),
            at: Instant::now(),
            placement: self.bounds,
            id,
        }))
    }
    fn pause(&self) {}
    fn closed(&self) -> bool {
        false
    }
}

#[test]
fn capture_publishes_marks_without_owning_a_surface_or_copying_preview_pixels() {
    let img = image::open(test_data::game().join("event_ricochet/windows/standard.png"))
        .unwrap()
        .into_rgba8();
    let image =
        image::imageops::crop_imm(&img, 1, 38, img.width() - 2, img.height() - 39).to_image();
    let bounds = Placement {
        left: -512,
        top: 200,
        width: image.width(),
        height: image.height(),
        dpi: 144,
    };
    let sample = |bounds| {
        Source::Window(Box::new(Fixture {
            bounds,
            image: image.clone(),
            counter: Cell::new(0),
        }))
    };
    let mut src = sample(bounds);
    let mut engine = Engine::default();
    let mut draws = 0;
    // Six frames at 90 Hz straddle the 32 ms scene confirmation interval.
    for i in 1..=6 {
        let frame = src
            .analyze(&mut engine, 0, Options::default())
            .unwrap()
            .unwrap();
        assert!(frame.pic.is_empty());
        let layer = frame.layer.unwrap();
        assert_eq!(layer.placement, bounds);
        if layer.validate(layer.captured, Ok(bounds)).is_ok() {
            assert!(frame.bounces > 0 && !layer.marks.is_empty());
            draws += 1;
        }
        assert_eq!(engine.stamp().unwrap().id, i);
    }
    assert_eq!(draws, 3);
    let frame = src
        .analyze(
            &mut engine,
            0,
            Options {
                preview: true,
                ..Default::default()
            },
        )
        .unwrap()
        .unwrap();
    assert!(frame.pic == image);
    assert!(!frame.layer.unwrap().marks.is_empty());
    let mut displaced = sample(Placement {
        width: bounds.width + 1,
        ..bounds
    });
    assert!(
        displaced
            .analyze(&mut engine, 0, Options::default())
            .unwrap()
            .is_none()
    );
}
