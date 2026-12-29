use lastwar::{Kind, detect};
use vision::{Format, Frame};
#[test]
fn annotated_windows() {
    let root = test_data::game();
    let mut previous = None;
    let mut failed = vec![];
    let mut coverage = [0; 4];
    for row in test_data::ANNOTATIONS.lines().skip(1) {
        let a: Vec<_> = row.split(',').collect();
        let pic = image::open(root.join(a[0])).unwrap().into_rgb8();
        let w = pic.width() as usize;
        let h = pic.height() as usize;
        let f = Frame::new(&pic, w, h, w * 3, 3, Format::Rgb).unwrap();
        let s = detect(f);
        println!("{} {:?} {:?}", a[0], s.kind, s.panel);
        let n = |i: usize| a[i].parse::<f64>().unwrap();
        assert_eq!(lastwar::client_area(f).y, n(1));
        let (index, expected) = match a[2] {
            "ricochet" => (0, Kind::Ricochet),
            "search" => (1, Kind::Search),
            "formation" => (2, Kind::Formation),
            "overlay" => (3, Kind::Overlay),
            other => panic!("unknown scene {other}"),
        };
        coverage[index] += 1;
        let mut ok = s.kind == expected;
        if !a[3].is_empty() {
            ok &= (s.panel.x - n(3)).abs() <= 2. && (s.panel.w - n(4)).abs() <= 2.;
        }
        if a[2] == "ricochet" {
            if let Some(b) = s.board {
                let center = b.body.map(|p| b.transform.screen(p.center).0).unwrap();
                let deg = b
                    .aim
                    .map(|r| r.direction.1.atan2(r.direction.0).to_degrees())
                    .unwrap();
                println!(
                    "ammo {:?}, targets {:?}, center {center}, aim {deg}, edges {}",
                    b.ammo,
                    b.targets,
                    b.scene.edges.len()
                );

                let mut engine = lastwar::session::Engine::default();
                let path = engine.update(b.clone(), runtime::Stamp::default()).unwrap();
                assert_eq!(path.normals.len(), 6);
                let advice = engine.advice.unwrap();
                let trace = lastwar::targeting::board_field(&b, b.body).solve(
                    geometry::Ray {
                        origin: engine.pivot.unwrap(),
                        direction: advice.dir,
                    },
                    6,
                );
                assert_eq!(trace.target, Some(advice.target));
                ok &= b.targets.len() == 2
                    && b.ammo == Some(6)
                    && (deg - n(6)).abs() < 0.3
                    && (center - n(5)).abs() <= 3.;
                ok &= b
                    .scene
                    .edges
                    .iter()
                    .filter(|e| e.d.0.abs() >= 4.9 && e.d.0.abs() == e.d.1.abs())
                    .count()
                    >= 4;
                if let Some(old) = previous.as_ref() {
                    ok &= old == &b.cells
                }
                previous = Some(b.cells);
            } else {
                ok = false
            }
        } else {
            ok &= s.board.is_none()
        }
        if !ok {
            failed.push(a[0])
        }
    }
    assert!(
        coverage[0] >= 2 && !coverage.contains(&0),
        "insufficient scene or resize coverage {coverage:?}"
    );
    assert!(failed.is_empty(), "mismatch: {failed:?}")
}

#[test]
fn resize_reuses_model_and_scene_exit_invalidates_advice() {
    use lastwar::{client_area, session::Engine};
    use runtime::{Session, Stamp};
    let root = test_data::game();
    let load = |path: &str| image::open(root.join(path)).unwrap().into_rgb8();
    let standard = load("event_ricochet/windows/standard.png");
    let narrow = load("event_ricochet/windows/narrow.png");
    let wide = load("event_ricochet/windows/wide.png");
    let search = load("world/search-medium.png");
    let mut e = Engine::default();
    let step = |e: &mut Engine, pic: &image::RgbImage, revision, id, us| {
        let (w, h) = (pic.width() as usize, pic.height() as usize);
        let frame = Frame::new(pic, w, h, w * 3, 3, Format::Rgb).unwrap();
        e.process(frame, Stamp { revision, id, us }, client_area(frame))
    };
    assert!(step(&mut e, &standard, 1, 1, 0).is_none());
    let mut model = None;
    for (i, pic) in [&standard, &narrow, &wide].into_iter().enumerate() {
        let seq = i as u64 + 1;
        let path = step(&mut e, pic, seq, seq + 1, seq * 40_000).unwrap();
        let board = e.last.as_ref().unwrap();
        let x = board.transform.screen(board.body.unwrap().center).0;
        assert!((x - [726., 139., 1037.][i]).abs() < 3.);
        assert!(e.advice.is_some() && path.normals.len() == 6);
        assert_eq!(e.models, 1);
        let old = model.get_or_insert_with(|| board.scene.clone());
        assert!(std::sync::Arc::ptr_eq(old, &board.scene));
    }
    // A stale capture delivered by a later callback must not roll back the resolver.
    assert!(step(&mut e, &search, 3, 5, 116_000).is_none());
    assert!(e.advice.is_some());
    assert_eq!(e.stamp().unwrap().us, 120_000);
    assert!(step(&mut e, &search, 4, 5, 131_000).is_none());
    assert!(e.last.is_none() && e.advice.is_none() && e.pivot.is_none());
    assert!(step(&mut e, &wide, 3, 6, 143_000).is_none());
    assert!(step(&mut e, &search, 4, 7, 175_000).is_none());
    assert_eq!(e.kind, Kind::Search);
    assert!(step(&mut e, &wide, 5, 8, 189_000).is_none());
    assert!(step(&mut e, &wide, 5, 9, 225_000).is_some());
    assert_eq!(e.models, 2);
}

#[test]
fn independent_layers_and_occlusion() {
    use lastwar::layers::{LayerId::*, Layers, SearchTab};
    use runtime::scene::{Interaction::*, Presence, SceneEvent, Visibility};
    let root = test_data::game();
    let mut layers = Layers::default();
    let mut time = 0;
    let mut show = |layers: &mut Layers, file: &str| {
        let pic = image::open(root.join(file)).unwrap().into_rgb8();
        let w = pic.width() as usize;
        let frame = Frame::new(&pic, w, pic.height() as usize, w * 3, 3, Format::Rgb).unwrap();
        let sample = detect(frame).layers;
        for _ in 0..2 {
            time += 40_000;
            layers.update(time, sample.clone());
        }
    };
    for (size, notice) in [("wide", false), ("medium", true), ("narrow", true)] {
        show(&mut layers, &format!("world/search-{size}.png"));
        assert_eq!(layers.get(World).presence, Presence::Present);
        assert_eq!(layers.get(World).interaction, Blocked);
        assert_eq!(layers.get(Search).interaction, Available);
        assert_eq!(
            layers.get(Announcement).presence == Presence::Present,
            notice
        );
        assert_eq!(
            layers.get(Toolbar).interaction,
            if notice { Blocked } else { Available }
        );
        let content = layers.observation.search.unwrap();
        assert_eq!(content.tab, Some(SearchTab::Hunt));
        assert_eq!(content.selected_card, Some(0));
        assert!(
            content
                .level_percent
                .is_some_and(|v| (55..=63).contains(&v))
        );
    }
    show(&mut layers, "formation/battle.png");
    assert!(layers.events.contains(&SceneEvent::Enter(Formation)));
    assert_eq!(layers.get(Roster).interaction, Available);
    assert_eq!(layers.get(Battlefield).interaction, Available);
    assert_ne!(layers.get(World).presence, Presence::Present);
    show(&mut layers, "events/wide.png");
    assert_eq!(layers.get(EventPanel).interaction, Available);
    assert_eq!(layers.get(Base).visibility, Visibility::Partial);
    show(&mut layers, "events/narrow.png");
    assert_eq!(layers.get(Base).interaction, Blocked);
    assert_eq!(layers.get(Base).visibility, Visibility::Hidden);
    assert_eq!(layers.get(Base).presence, Presence::Present);
    layers.reset();
    show(&mut layers, "events/narrow.png");
    assert_eq!(layers.get(Base).presence, Presence::Unknown);
}
