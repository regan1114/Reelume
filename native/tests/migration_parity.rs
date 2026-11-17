use reelume_native::{
    editing, karaoke, lyrics_timeline::Timeline, project::Project, workspace::Workspace,
};
use serde_json::json;
#[test]
fn snapshots_recover_corrupt_primary_and_backup_without_hiding_other_projects() {
    let dir = tempfile::tempdir().unwrap();
    let w = Workspace::open(dir.path().into()).unwrap();
    let mut p = Project::default();
    w.save(&p).unwrap();
    p.name = "修改後".into();
    w.save(&p).unwrap();
    assert_eq!(w.snapshots(p.id).unwrap().len(), 1);
    let path = dir.path().join("projects").join(format!("{}.json", p.id));
    std::fs::write(&path, "broken").unwrap();
    assert_ne!(w.load(p.id).unwrap().name, "修改後");
    std::fs::write(path.with_extension("json.bak"), "broken").unwrap();
    assert!(w.load(p.id).is_ok());
    let other = Project::default();
    w.save(&other).unwrap();
    std::fs::write(
        dir.path()
            .join("projects")
            .join(format!("{}.json", uuid::Uuid::new_v4())),
        "bad",
    )
    .unwrap();
    assert_eq!(w.list(false).unwrap().len(), 2);
    for _ in 0..12 {
        w.snapshot(&p).unwrap();
    }
    assert_eq!(w.snapshots(p.id).unwrap().len(), 10);
    w.move_to_trash(p.id, false).unwrap();
    assert_eq!(w.list(false).unwrap().len(), 1);
    assert_eq!(w.list(true).unwrap().len(), 1);
}
#[test]
fn text_style_updates_track_keys_without_copying_words_and_new_clip_inherits() {
    let mut p = Project::default();
    let mut a = editing::new_clip("text", "text", 0, 60, "甲乙");
    a.extra.insert("text".into(), json!("甲乙"));
    karaoke::manual(&mut a).unwrap();
    let mut b = editing::new_clip("text", "text", 60, 60, "丙丁");
    b.extra.insert("text".into(), json!("丙丁"));
    karaoke::manual(&mut b).unwrap();
    b.extra.insert(
        "keyframes".into(),
        json!([{"frame":0,"x":0.0,"y":0.0,"scale":1.0,"opacity":1.0}]),
    );
    p.clips = vec![a.clone(), b];
    a.extra.insert("rotation".into(), json!(30));
    a.extra.insert("x".into(), json!(0.2));
    a.extra.insert("textOutline".into(), json!(4));
    a.extra.get_mut("karaoke").unwrap()["color"] = json!("#00ff00");
    editing::patch_clip(&mut p, a, &[], 0).unwrap();
    let b = &p.clips[1];
    assert_eq!(b.extra["rotation"], 30);
    assert_eq!(b.extra["keyframes"][0]["x"], 0.2);
    assert_eq!(b.extra["karaoke"]["words"][0]["text"], "丙");
    assert_eq!(b.extra["karaoke"]["color"], "#00ff00");
    let c = editing::new_clip("text", "text", 120, 60, "新");
    editing::insert_clip(&mut p, c).unwrap();
    assert_eq!(p.clips[2].extra["textOutline"], 4);
}
#[test]
fn timeline_roundtrip_retains_pending_and_words_rejects_invalid_time() {
    let mut p = Project::default();
    let mut c = editing::new_clip("text", "text", 30, 60, "甲乙");
    c.extra.insert("text".into(), json!("甲乙"));
    karaoke::manual(&mut c).unwrap();
    let mut timeline =
        Timeline::from_clips(&[c], p.fps, &[json!({"text":"未對齊","reason":"沒有找到"})]);
    timeline.validate().unwrap();
    let imported = timeline.clips(&p).unwrap();
    assert_eq!(imported[0].extra["karaoke"]["words"][1]["end"], 60);
    assert_eq!(timeline.unmatched[0]["id"], 2);
    p.clips = imported;
    timeline.segments[0].words.as_mut().unwrap()[1].start = 0.0;
    assert!(timeline.validate().is_err());
}
#[test]
fn sequential_karaoke_taps_preserve_valid_future_words() {
    let mut c = editing::new_clip("text", "text", 100, 90, "甲乙丙");
    c.extra.insert("text".into(), json!("甲乙丙"));
    karaoke::manual(&mut c).unwrap();
    karaoke::tap(&mut c, 0, 110).unwrap();
    karaoke::tap(&mut c, 1, 135).unwrap();
    assert!(karaoke::valid(&c.extra["karaoke"]["words"], "甲乙丙"));
    assert_eq!(c.extra["karaoke"]["words"][0]["end"], 35);
    assert!(karaoke::tap(&mut c, 2, 120).is_err());
}
#[test]
fn logo_intrinsic_margin_top_track_and_duration() {
    let dir = tempfile::tempdir().unwrap();
    let mut w = Workspace::open(dir.path().into()).unwrap();
    let mut p = w.demo().unwrap();
    p.clips.retain(|c| c.kind == "image");
    p.clips[0].duration = 30;
    let mut m = w.media[0].clone();
    m.width = 500;
    m.height = 1000;
    let style = reelume_native::logos::placement(&p, &m, "bottom-left", 0.2);
    let id = reelume_native::logos::insert(&mut p, &m, &style).unwrap();
    let c = p.clips.iter().find(|c| c.id == id).unwrap();
    assert_eq!(c.track_id, p.tracks[0].id);
    assert_eq!(c.duration, 30);
    let fit = (p.width as f64 / m.width as f64).min(p.height as f64 / m.height as f64);
    let x = c.extra["x"].as_f64().unwrap();
    let left = 0.5 + x - m.width as f64 * fit * 0.2 / p.width as f64 / 2.0;
    assert!((left - 0.03).abs() < 1e-8);
}
#[test]
fn recent_settings_are_bounded_and_do_not_copy_caption_content() {
    let mut prefs = reelume_native::workspace::Preferences::default();
    for i in 0..55 {
        let mut p = Project::default();
        let mut c = editing::new_clip("text", "text", 0, 60, &format!("{i}"));
        c.extra.insert("text".into(), json!(format!("{i}")));
        p.clips.push(c.clone());
        let before = p.clone();
        p.clips[0].extra.insert("fontSize".into(), json!(88));
        reelume_native::presets::remember(&before, &p, &[], &mut prefs);
    }
    assert_eq!(prefs.extra["clipPresets"].as_array().unwrap().len(), 50);
    let c = editing::new_clip("text", "text", 0, 60, "自己的文字");
    let restored = reelume_native::presets::apply(&prefs.extra["clipPresets"][0], &c, 30).unwrap();
    assert_eq!(restored.name, "自己的文字");
    assert_eq!(restored.extra["fontSize"], 88);
    assert!(!restored.extra.contains_key("text"));
    assert_eq!(prefs.text_style["fontSize"], 88);
}

#[test]
fn overlapping_captions_reuse_lanes_then_consolidate_without_moving_times() {
    let mut p = Project::default();
    let a = editing::new_clip("text", "text", 0, 60, "A");
    let b = editing::new_clip("text", "text", 30, 60, "B");
    let c = editing::new_clip("text", "text", 120, 60, "C");
    let id = b.id;
    editing::insert_clip(&mut p, a).unwrap();
    editing::insert_clip(&mut p, b).unwrap();
    editing::insert_clip(&mut p, c).unwrap();
    assert_eq!(p.tracks.iter().filter(|t| t.kind == "text").count(), 2);
    reelume_native::selection::move_by(&mut p, &[id], 60).unwrap();
    assert_eq!(p.clips.iter().find(|c| c.id == id).unwrap().start, 90);
    assert_eq!(p.tracks.iter().filter(|t| t.kind == "text").count(), 2);
    reelume_native::selection::move_by(&mut p, &[id], 90).unwrap();
    assert_eq!(p.tracks.iter().filter(|t| t.kind == "text").count(), 1);
    assert_eq!(p.clips.iter().find(|c| c.id == id).unwrap().start, 180);
}
#[test]
fn inspector_track_choice_applies_destination_style_and_locked_destination_rejects() {
    let mut p = Project::default();
    let track = editing::add_track(&mut p, "text", "自訂字幕").unwrap();
    p.tracks
        .iter_mut()
        .find(|t| t.id == track)
        .unwrap()
        .extra
        .insert("textStyle".into(), json!({"fontSize":99}));
    let c = editing::new_clip("text", "text", 0, 60, "字");
    p.clips.push(c.clone());
    let mut moved = c.clone();
    moved.track_id = track.clone();
    editing::patch_clip(&mut p, moved, &[], 0).unwrap();
    assert_eq!(p.clips[0].extra["fontSize"], 99);
    assert_eq!(p.clips[0].track_id, track);
    p.tracks.iter_mut().find(|t| t.id == "text").unwrap().locked = true;
    assert!(editing::patch_clip(&mut p, c, &[], 0).is_err());
    assert_eq!(p.clips[0].track_id, track);
}

#[test]
fn source_markers_follow_trim_and_speed_when_nudged() {
    let mut p = Project::default();
    let mut c = editing::new_clip("audio", "music", 30, 90, "音訊");
    c.media_id = Some(uuid::Uuid::new_v4());
    c.source_in = 2.0;
    c.speed = 2.0;
    p.clips.push(c.clone());
    p.extra.insert(
        "markers".into(),
        json!([{"id":"beat","frame":30,"sourceClipId":c.id,"sourceTime":3.0}]),
    );
    editing::move_marker(&mut p, "beat", 1).unwrap();
    assert_eq!(p.extra["markers"][0]["frame"], 46);
    assert!(
        (p.extra["markers"][0]["sourceTime"].as_f64().unwrap() - (2.0 + 16.0 / 30.0 * 2.0)).abs()
            < 1e-9
    );
    editing::move_marker(&mut p, "beat", -100).unwrap();
    assert_eq!(p.extra["markers"][0]["frame"], 30);
}
#[test]
fn unknown_font_uses_bundled_fallback_instead_of_breaking_preview() {
    let mut c = editing::new_clip("text", "text", 0, 60, "字幕");
    c.extra.insert("fontId".into(), json!("custom-missing"));
    c.extra.insert("text".into(), json!("字幕"));
    assert!(
        reelume_native::raster::Rasterizer::new()
            .unwrap()
            .prepare(&c, 320, 180, 1920)
            .is_ok()
    );
}
#[cfg(unix)]
#[test]
fn connection_test_parses_cli_response_without_media_or_account() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mock-cli");
    std::fs::write(
        &path,
        "#!/bin/sh\nprintf '%s' '{\"segments\":[{\"start\":0,\"end\":1}]}'\n",
    )
    .unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
    let config = reelume_native::ai_edit::Config {
        executable: path.to_string_lossy().into_owned(),
        args: vec!["{prompt}".into()],
        ..Default::default()
    };
    reelume_native::ai_edit::test_connection(
        &config,
        dir.path(),
        std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
    )
    .unwrap();
    assert!(
        std::fs::read_dir(dir.path().join("cache"))
            .unwrap()
            .next()
            .is_none()
    );
}

#[test]
fn moving_on_styled_track_preserves_existing_animation() {
    let mut p = Project::default();
    p.tracks[0]
        .extra
        .insert("textStyle".into(), json!({"x":0.2,"fontSize":80}));
    let mut c = editing::new_clip("text", "text", 0, 60, "動畫");
    c.extra.insert("keyframes".into(),json!([{"frame":0,"x":0.0,"y":0.0,"scale":1.0,"opacity":1.0},{"frame":59,"x":0.8,"y":0.0,"scale":1.0,"opacity":1.0}]));
    let id = c.id;
    let keys = c.extra["keyframes"].clone();
    p.clips.push(c);
    reelume_native::selection::move_by(&mut p, &[id], 30).unwrap();
    assert_eq!(p.clips[0].extra["keyframes"], keys);
}
