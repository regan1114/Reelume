use reelume_native::{editing, project::Project, selection};
use serde_json::json;
use uuid::Uuid;
fn pair() -> Project {
    let mut p = Project::default();
    for (kind, track) in [("video", "main"), ("audio", "music")] {
        let mut c = editing::new_clip(kind, track, 30, 120, kind);
        c.media_id = Some(Uuid::new_v4());
        c.source_in = 2.0;
        c.extra.insert("linkId".into(), json!("linked"));
        p.clips.push(c);
    }
    p
}
#[test]
fn connected_selection_moves_splits_and_duplicates_without_linking_originals() {
    let mut p = pair();
    let id = p.clips[0].id;
    selection::move_by(&mut p, &[id], -100).unwrap();
    assert!(p.clips.iter().all(|c| c.start == 0));
    let right = selection::split(&mut p, &[id], 60).unwrap();
    assert_eq!(right.len(), 2);
    assert_eq!(selection::expand(&p, &[id]).len(), 2);
    assert_eq!(selection::expand(&p, &[right[0]]).len(), 2);
    assert!(
        p.clips
            .iter()
            .filter(|c| right.contains(&c.id))
            .all(|c| c.source_in == 4.0)
    );
    let copies = selection::duplicate(&mut p, &right).unwrap();
    assert_eq!(copies.len(), 2);
    assert_eq!(selection::expand(&p, &[copies[0]]).len(), 2);
    selection::remove(&mut p, &right).unwrap();
    assert_eq!(p.clips.len(), 4);
}
#[test]
fn relation_graph_is_transitive_and_locked_members_cancel_the_whole_edit() {
    let mut p = pair();
    let id = p.clips[0].id;
    let mut text = editing::new_clip("text", "text", 0, 60, "caption");
    text.extra.insert("groupId".into(), json!("group"));
    p.clips[1].extra.insert("groupId".into(), json!("group"));
    p.clips.push(text);
    assert_eq!(selection::expand(&p, &[id]).len(), 3);
    p.tracks[0].locked = true;
    let before = serde_json::to_value(&p).unwrap();
    assert!(selection::move_by(&mut p, &[id], 30).is_err());
    assert!(selection::split(&mut p, &[id], 50).is_err());
    assert!(selection::remove(&mut p, &[id]).is_err());
    assert_eq!(before, serde_json::to_value(&p).unwrap());
}
#[test]
fn trim_uses_one_delta_and_keeps_relationships() {
    let mut p = pair();
    p.clips[1].duration = 40;
    let id = p.clips[0].id;
    selection::trim(&mut p, &[id], true, 80, &[]).unwrap();
    assert_eq!(p.clips[0].start, 69);
    assert_eq!(p.clips[1].start, 69);
    assert_eq!(p.clips[0].duration, 81);
    assert_eq!(p.clips[1].duration, 1);
    assert_eq!(selection::expand(&p, &[id]).len(), 2);
}

#[test]
fn inspector_speed_keeps_linked_audio_synced_and_text_style_stays_on_its_track() {
    let mut p = pair();
    let mut value = p.clips[0].clone();
    value.speed = 2.0;
    editing::patch_clip(&mut p, value, &[], 30).unwrap();
    assert!(p.clips.iter().all(|c| c.speed == 2.0 && c.duration == 60));
    let a = editing::new_clip("text", "text", 0, 30, "A");
    let mut b = a.clone();
    b.id = Uuid::new_v4();
    b.start = 30;
    p.clips.extend([a.clone(), b]);
    let mut value = a.clone();
    value.extra.insert("fontSize".into(), json!(90));
    value.extra.insert("text".into(), json!("只改這句"));
    editing::patch_clip(&mut p, value, &[], 0).unwrap();
    let texts: Vec<_> = p.clips.iter().filter(|c| c.kind == "text").collect();
    assert!(texts.iter().all(|c| c.extra["fontSize"] == 90));
    assert_eq!(texts[0].extra["text"], "只改這句");
    assert!(!texts[1].extra.contains_key("text"));
}

#[test]
fn every_track_type_can_be_recreated_without_changing_existing_clips() {
    let mut p = reelume_native::project::Project::default();
    let original = p.clips.clone();
    for kind in ["video", "audio", "text", "effect"] {
        let id = reelume_native::editing::add_track(&mut p, kind, "新軌道").unwrap();
        assert_eq!(p.tracks.iter().find(|t| t.id == id).unwrap().kind, kind);
        p.validate().unwrap();
    }
    assert_eq!(
        serde_json::to_value(&p.clips).unwrap(),
        serde_json::to_value(original).unwrap()
    );
    let before = serde_json::to_value(&p).unwrap();
    assert!(reelume_native::editing::add_track(&mut p, "bad", "不支援").is_err());
    assert_eq!(serde_json::to_value(&p).unwrap(), before);
    while p.tracks.len() < 32 {
        reelume_native::editing::add_track(&mut p, "audio", "音訊").unwrap();
    }
    assert!(reelume_native::editing::add_track(&mut p, "audio", "額外").is_err());
}
