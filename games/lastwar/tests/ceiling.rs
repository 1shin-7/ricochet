//! Collision checks use board geometry after recognition. UI pixels above the
//! playfield are not evidence for a brick face.
use geometry::{Ray, V};
use lastwar::{Board, detect, event_ricochet::physics::Field, observe, targeting::logical_speed};
use layout::Rect;
use std::process::Command;
use vision::{Format, Frame};

fn frame(pic: &image::RgbImage) -> Frame<'_> {
    let (w, h) = (pic.width() as usize, pic.height() as usize);
    Frame::new(pic, w, h, w * 3, 3, Format::Rgb).unwrap()
}

fn fixture(path: &str) -> Board {
    let root = test_data::data();
    let pic = image::open(root.join(path)).unwrap().into_rgb8();
    detect(frame(&pic)).board.unwrap()
}

fn expect_corners(board: &Board, ceiling: f64) {
    let field = Field::new(&board.scene, None, None, &[], logical_speed());
    let up = |x: f64| Ray {
        origin: V(x, ceiling + 4.5),
        direction: V(0., -1.),
    };
    let center = field.solve(up(10.), 1);
    assert!(
        (center.points[1].1 - ceiling).abs() < 1e-8,
        "center {:?}",
        center.points
    );
    assert_eq!(center.normals[0], V(0., 1.));
    // The two contacts nearest the ceiling are both behind the title on desktop.
    // A single missing triangle produces a vertical step or reverses the ray.
    for x in [0.5, 1.5, 2.5, 3.5, 16.5, 17.5, 18.5, 19.5] {
        let trace = field.solve(up(x), 2);
        let y = ceiling + 4. - x.min(20. - x);
        for (actual, expected) in trace.points[1..=2].iter().zip([V(x, y), V(20. - x, y)]) {
            assert!(
                (*actual - expected).len() < 1e-8,
                "from {x}, path {:?}",
                trace.points
            );
        }
    }
}

#[test]
fn desktop_hidden_row_continues_both_slopes_at_all_aspects() {
    for name in ["standard", "narrow", "wide"] {
        let b = fixture(&format!("lastwar/event_ricochet/windows/{name}.png"));
        expect_corners(&b, 4.);
    }
}

#[test]
fn portrait_visible_masonry_above_the_smile_stays_solid() {
    let b = fixture("levels/level1.jpg");
    expect_corners(&b, 10.);
}

fn recorded(name: &str, y: f64, height: f64, cases: [(&str, V, V, f64); 2]) {
    let path = std::env::var_os(name).expect("set the local wide recording path");
    let mut worst = 0.0_f64;
    for (time, muzzle, dash, measured) in cases {
        let image = Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-ss", time, "-i"])
            .arg(&path)
            .args([
                "-frames:v",
                "1",
                "-c:v",
                "png",
                "-f",
                "image2pipe",
                "pipe:1",
            ])
            .output()
            .unwrap();
        assert!(
            image.status.success(),
            "{}",
            String::from_utf8_lossy(&image.stderr)
        );
        let pic = image::load_from_memory(&image.stdout).unwrap().into_rgb8();
        let f = frame(&pic);
        let client = Rect::new(0., y, f.width as f64, height);
        let b = observe(f, client).board.unwrap();
        let field = Field::new(&b.scene, None, None, &[], logical_speed());
        // The old displayed line covers part of the native guide. Probe the
        // reconstructed terrain using independently annotated incident rays.
        let ray = Ray {
            origin: b.transform.logical(muzzle),
            direction: (dash - muzzle).unit(),
        };
        let trace = field.solve(ray, 1);
        let hit = b.transform.screen(trace.points[1]);
        println!(
            "{name} {time}s: first bounce {hit:?} versus {measured}, next {:?}",
            b.transform.screen(trace.points[2])
        );
        worst = worst.max((hit.1 - measured).abs());
        assert_eq!(trace.normals[0], V(0., 1.));
        assert!((trace.points[2].0 - 20.).abs() < 1e-8);
    }
    assert!(worst <= 5., "maximum ceiling displacement {worst:.2}px");
}

#[test]
#[ignore = "requires RICOCHET_WIDE_CLIP and ffmpeg"]
fn first_wide_recording_reflects_inside_the_title() {
    recorded(
        "RICOCHET_WIDE_CLIP",
        50.,
        1224.,
        [
            ("36.20", V(1083., 245.), V(1118., 191.), 88.4),
            ("40.34", V(1082., 244.), V(1115., 191.), 91.2),
        ],
    );
}

#[test]
#[ignore = "requires RICOCHET_WIDE_CLIP_2 and ffmpeg"]
fn second_wide_recording_reflects_inside_the_title() {
    recorded(
        "RICOCHET_WIDE_CLIP_2",
        46.,
        1222.,
        [
            ("7.10", V(1078., 241.), V(1108., 191.), 87.8),
            ("18.37", V(1085., 236.), V(1104., 211.), 87.6),
        ],
    );
}
