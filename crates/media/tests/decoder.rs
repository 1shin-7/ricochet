use offline_media::Video;
#[test]
fn seeks_follow_pts_and_do_not_step_on_refresh() {
    let file = test_data::level("shuttle.mp4");
    let mut stream = Video::open(&file).unwrap();
    let duration = stream.duration_us().unwrap();
    let first = stream.select(0).unwrap().unwrap().pic.clone();
    stream.seek_us(1_234_000).unwrap();
    let after_seek = stream.select(0).unwrap().unwrap();
    let position = after_seek.stamp;
    let center = after_seek.pic.clone();
    assert!(position.us.abs_diff(1_234_000) < 6000);
    assert!(center != first);
    assert_eq!(stream.select(0).unwrap().unwrap().stamp, position);
    assert!(stream.select(-1).unwrap().unwrap().stamp.us < position.us);
    assert!(stream.select(1).unwrap().unwrap().pic == center);
    stream.seek_us(duration).unwrap();
    let end = stream.select(0).unwrap().unwrap().stamp.us;
    assert!(end <= duration && end + 100_000 > duration);
    stream.seek_us(0).unwrap();
    let reset = stream.select(0).unwrap().unwrap();
    assert!(reset.pic == first);
    assert!(reset.stamp.revision > position.revision);
}

#[test]
fn native_timeline_reuses_decode_for_nearby_positions() {
    let file = test_data::level("shuttle.mp4");
    let mut stream = Video::open(&file).unwrap();
    let start = stream.select(0).unwrap().unwrap().stamp;
    for us in [40_000, 78_000, 100_000, 144_000] {
        stream.seek_us(us).unwrap();
        let stamp = stream.select(0).unwrap().unwrap().stamp;
        assert_eq!(stamp.revision, start.revision);
        assert!(stamp.us.abs_diff(us) < 6000);
    }
    stream.seek_us(1_345_000).unwrap();
    assert!(stream.select(0).unwrap().unwrap().stamp.revision > start.revision);
}
