use reelume_native::{
    editing,
    project::{Extra, Project},
    storage::MediaRecord,
    workspace::Workspace,
};
use serde_json::json;
use uuid::Uuid;

#[test]
fn preferences_and_shared_logos_survive_restart_and_can_be_removed() {
    let dir = tempfile::tempdir().unwrap();
    let id = Uuid::new_v4();
    {
        let mut w = Workspace::open(dir.path().into()).unwrap();
        w.register_media(MediaRecord {
            id,
            name: "Logo.png".into(),
            kind: "image".into(),
            path: dir.path().join("logo.png"),
            has_audio: false,
            width: 100,
            height: 100,
            duration: 5.0,
            size: 1,
            owned: true,
            extra: Extra::new(),
        })
        .unwrap();
        let mut prefs = w.preferences.clone();
        prefs.shared_logo_ids.push(id);
        prefs.text_style.insert("fontSize".into(), json!(88));
        prefs.logo_style.insert("scale".into(), json!(0.15));
        w.save_preferences(prefs).unwrap();
        w.save(&Project::default()).unwrap();
    }
    {
        let mut w = Workspace::open(dir.path().into()).unwrap();
        assert_eq!(w.preferences.shared_logo_ids, [id]);
        assert_eq!(w.preferences.text_style["fontSize"], 88);
        assert_eq!(w.preferences.logo_style["scale"], 0.15);
        assert_eq!(w.media[0].id, id);
        w.remove_shared_logo(id).unwrap();
    }
    let w = Workspace::open(dir.path().into()).unwrap();
    assert!(w.preferences.shared_logo_ids.is_empty());
    assert!(w.preferences.removed_logo_ids.contains(&id));
    assert_eq!(w.preferences.text_style["fontSize"], 88);
    assert_eq!(
        w.media.len(),
        1,
        "removing a reusable logo must not destroy an old project's asset"
    );
}
#[test]
fn project_duplicate_trash_restore_and_snapshot_are_independent() {
    let dir = tempfile::tempdir().unwrap();
    let w = Workspace::open(dir.path().into()).unwrap();
    let p = Project::default();
    w.save(&p).unwrap();
    let copy = w.duplicate(p.id).unwrap();
    assert_ne!(p.id, copy.id);
    w.rename(copy.id, "改名").unwrap();
    assert_eq!(w.load(p.id).unwrap().name, p.name);
    w.snapshot(&p).unwrap();
    assert_eq!(
        std::fs::read_dir(dir.path().join("snapshots").join(p.id.to_string()))
            .unwrap()
            .count(),
        1
    );
    w.move_to_trash(p.id, false).unwrap();
    assert_eq!(w.list(false).unwrap().len(), 1);
    assert_eq!(w.list(true).unwrap()[0].id, p.id);
    w.move_to_trash(p.id, true).unwrap();
    assert_eq!(w.list(false).unwrap().len(), 2);
}
#[test]
fn exclusive_lock_and_corrupt_preferences_do_not_erase_data() {
    let dir = tempfile::tempdir().unwrap();
    let w = Workspace::open(dir.path().into()).unwrap();
    assert!(Workspace::open(dir.path().into()).is_err());
    drop(w);
    let file = dir.path().join("preferences.json");
    std::fs::write(&file, b"broken").unwrap();
    assert!(Workspace::open(dir.path().into()).is_err());
    assert_eq!(std::fs::read(file).unwrap(), b"broken");
}
#[test]
fn overlapping_insert_creates_a_lane_adjacent_to_original_not_above_text() {
    let mut p = Project::default();
    // Shape clips do not need a media source.
    let c = editing::new_clip("shape", "main", 0, 90, "背景");
    editing::insert_clip(&mut p, c).unwrap();
    let c = editing::new_clip("shape", "main", 10, 30, "圖形");
    let id = c.id;
    editing::insert_clip(&mut p, c).unwrap();
    assert_eq!(p.tracks[0].id, "text");
    assert_eq!(p.tracks[2].id, "main");
    assert_eq!(
        p.clips.iter().find(|c| c.id == id).unwrap().track_id,
        p.tracks[1].id
    );
}
#[test]
fn srt_bom_crlf_multiline_and_frame_times_round_trip() {
    let mut p = Project::default();
    let style = Extra::from([("fontSize".into(), json!(88))]);
    let clips = editing::srt_clips("\u{feff}1\r\n00:00:01,000 --> 00:00:02,500\r\n第一行\r\n第二行\r\n\r\n2\r\n00:00:03,000 --> 00:00:04,000\r\n下一句\r\n", &p, &style).unwrap();
    assert_eq!(clips[0].start, 30);
    assert_eq!(clips[0].duration, 45);
    assert_eq!(clips[0].extra["fontSize"], 88);
    for c in clips {
        editing::insert_clip(&mut p, c).unwrap();
    }
    let output = editing::to_srt(&p);
    assert!(output.contains("第一行\n第二行"));
    let again = editing::srt_clips(&output, &p, &style).unwrap();
    assert_eq!(again.len(), 2);
    assert_eq!(again[0].duration, 45);
    assert!(editing::srt_clips("1\n00:00:02,000 --> 00:00:01,000\n錯誤", &p, &style).is_err());
}

#[test]
fn native_preview_evaluates_legacy_keyframes_and_sliced_easing() {
    let mut c = editing::new_clip("shape", "main", 0, 100, "animated");
    c.extra.insert("keyframes".into(), json!([
        {"frame":0,"x":0.0,"y":0.0,"scale":1.0,"opacity":1.0,"easing":"ease-in","easingRange":[0.5,1.0]},
        {"frame":100,"x":1.0,"y":0.5,"scale":2.0,"opacity":0.0}
    ]));
    let at = editing::transform_at(&c, 50);
    // (0.75² - 0.5²) / (1² - 0.5²) = 5/12.
    assert!((at[0] - 5.0 / 12.0).abs() < 1e-10);
    assert!((at[2] - 17.0 / 12.0).abs() < 1e-10);
    assert_eq!(editing::transform_at(&c, 200), [1.0, 0.5, 2.0, 0.0]);
}

#[test]
fn trims_respect_source_speed_and_locked_tracks() {
    let mut p = Project::default();
    let id = Uuid::new_v4();
    let media = MediaRecord {
        id,
        name: "video".into(),
        kind: "video".into(),
        path: "/test.mp4".into(),
        has_audio: true,
        width: 320,
        height: 180,
        duration: 10.0,
        size: 1,
        owned: false,
        extra: Extra::new(),
    };
    let mut c = editing::new_clip("video", "main", 60, 120, "video");
    c.media_id = Some(id);
    c.source_in = 2.0;
    c.speed = 1.5;
    let clip = c.id;
    p.clips.push(c);
    editing::trim_clip(&mut p, clip, true, 30, &[media.clone()]).unwrap();
    assert_eq!(p.clips[0].start, 90);
    assert_eq!(p.clips[0].duration, 90);
    assert_eq!(p.clips[0].source_in, 3.5);
    editing::trim_clip(&mut p, clip, false, 1000, &[media.clone()]).unwrap();
    assert_eq!(p.clips[0].duration, 130);
    p.tracks[1].locked = true;
    let before = serde_json::to_value(&p).unwrap();
    assert!(editing::trim_clip(&mut p, clip, true, 10, &[media]).is_err());
    assert_eq!(serde_json::to_value(&p).unwrap(), before);
}
#[test]
fn dissolve_overlaps_on_separate_lanes_without_moving_previous_clip() {
    let mut p = Project::default();
    let a = editing::new_clip("shape", "main", 0, 90, "a");
    let b = editing::new_clip("shape", "main", 90, 90, "b");
    let id = b.id;
    p.clips.extend([a, b]);
    editing::dissolve(&mut p, id).unwrap();
    let b = p.clips.iter().find(|c| c.id == id).unwrap();
    assert_eq!(b.start, 75);
    assert_eq!(b.extra["fadeIn"], 15);
    assert_ne!(b.track_id, "main");
    assert_eq!(p.clips[0].duration, 90);
}

#[test]
fn snapshot_restore_preserves_current_version_and_rejects_other_project() {
    let dir = tempfile::tempdir().unwrap();
    let w = Workspace::open(dir.path().into()).unwrap();
    let mut p = Project::default();
    w.save(&p).unwrap();
    w.snapshot(&p).unwrap();
    let path = w.snapshots(p.id).unwrap()[0].0.clone();
    p.name = "新版".into();
    w.save(&p).unwrap();
    let restored = w.restore_snapshot(p.id, &path).unwrap();
    assert_eq!(restored.name, "新專案 · 快照還原");
    assert_ne!(restored.id, p.id);
    assert_eq!(w.load(p.id).unwrap().name, "新版");
    assert!(w.restore_snapshot(Uuid::new_v4(), &path).is_err());
}

#[test]
fn batch_relink_reviews_duplicates_and_applies_all_selected_files_atomically() {
    use reelume_native::{media::Runtime, relink};
    let temp = tempfile::tempdir().unwrap();
    let folder = temp.path().canonicalize().unwrap();
    let root = folder.join("workspace");
    let mut w = Workspace::open(root.clone()).unwrap();
    let rt = Runtime::discover();
    let moved = folder.join("moved");
    let sub = moved.join("sub");
    std::fs::create_dir_all(&sub).unwrap();
    let mut ids = vec![];
    for name in ["unique.png", "ambiguous.png", "absent.png"] {
        let old = folder.join(name);
        image::RgbImage::new(12, 8).save(&old).unwrap();
        let m = rt.probe(&old).unwrap();
        ids.push(m.id);
        w.register_media(m).unwrap();
        std::fs::rename(&old, moved.join(name)).unwrap();
    }
    std::fs::rename(moved.join("absent.png"), folder.join("elsewhere.png")).unwrap();
    std::fs::copy(moved.join("ambiguous.png"), sub.join("ambiguous.png")).unwrap();
    let mut scan = relink::scan(&rt, w.media.clone(), &moved).unwrap();
    assert_eq!(scan.items[0].selected, Some(0));
    assert_eq!(scan.items[1].candidates.len(), 2);
    assert_eq!(scan.items[1].selected, None);
    assert!(scan.items[2].candidates.is_empty());
    scan.items[1].selected = Some(1);
    let candidate = scan.items[1].candidates[1].path.clone();
    let held = folder.join("hold.png");
    std::fs::rename(&candidate, &held).unwrap();
    assert!(w.apply_relinks(&scan).is_err());
    assert_eq!(w.media[0].path, folder.join("unique.png"));
    std::fs::rename(&held, &candidate).unwrap();
    assert_eq!(w.apply_relinks(&scan).unwrap(), 2);
    drop(w);
    let w = Workspace::open(root).unwrap();
    assert_eq!(w.media.iter().map(|m| m.id).collect::<Vec<_>>(), ids);
    assert_eq!(w.media[0].path, moved.join("unique.png"));
    assert_eq!(w.media[1].path, candidate);
    assert!(!w.media[2].path.exists());
}
