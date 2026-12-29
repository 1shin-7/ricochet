//! Offline data regression. Does not start the desktop process or enumerate windows.
use lastwar::{Kind, session::Engine};
use ricochet::Source;
use std::path::Path;

fn verify(path: &Path) -> Kind {
    let mut source = Source::open(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut engine = Engine::default();
    let first = source
        .frame(&mut engine, 0, Default::default(), true)
        .unwrap_or_else(|e| panic!("{}: {e}", path.display()))
        .unwrap_or_else(|| panic!("no frame in {}", path.display()));
    assert!(
        first.pic.dimensions() == first.dimensions && !first.pic.is_empty(),
        "{}",
        path.display()
    );
    if let Source::Dump(list, ..) = source {
        assert_eq!(first.us, list[0].us.max(0) as u64);
        assert_eq!(first.bounces, list[0].trace.normals.len());
    }
    engine.kind
}

#[test]
fn still_image_opens_in_preview_and_unsupported_data_is_rejected() {
    let fixtures = test_data::game();
    assert_eq!(
        verify(&fixtures.join("event_ricochet/windows/standard.png")),
        Kind::Ricochet
    );
    assert!(Source::open(&fixtures.join("annotations.csv")).is_err());
}

#[test]
#[ignore = "decodes local media using FFmpeg"]
fn imported_recordings_decode_without_a_desktop() {
    if let Some(inputs) = std::env::var_os("RICOCHET_TEST_MEDIA") {
        let paths: Vec<_> = std::env::split_paths(&inputs).collect();
        assert!(!paths.is_empty());
        for path in paths {
            verify(&path);
        }
    } else {
        for sample in ["duo.mp4", "shelf.mp4", "slopes.mp4"] {
            verify(&test_data::level(sample));
        }
    }
}
