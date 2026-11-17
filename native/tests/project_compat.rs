use reelume_native::{
    project::{Clip, Extra, Project},
    storage,
};
use serde_json::{Value, json};
use uuid::Uuid;

fn fixture() -> Project {
    let mut p = Project::default();
    p.extra
        .insert("futureField".into(), json!({"keep":[1,2,3]}));
    p.clips.push(Clip {
        id: Uuid::new_v4(),
        track_id: "main".into(),
        kind: "video".into(),
        name: "原始影片".into(),
        start: 15,
        duration: 120,
        media_id: Some(Uuid::new_v4()),
        source_in: 2.0,
        speed: 1.5,
        volume: 0.7,
        extra: Extra::from([
            ("audioFadeIn".into(), json!(10)),
            ("audioFadeOut".into(), json!(20)),
            ("futureClipSetting".into(), json!({"enabled":true})),
        ]),
    });
    p
}
#[test]
fn json_round_trip_preserves_unknown_data() {
    let p = fixture();
    let value = serde_json::to_value(&p).unwrap();
    let decoded: Project = serde_json::from_value(value.clone()).unwrap();
    assert_eq!(serde_json::to_value(decoded).unwrap(), value);
}
#[test]
fn file_save_reopen_preserves_data_and_rejects_invalid_without_overwrite() {
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join("專案.json");
    let mut p = fixture();
    storage::save(&file, &p).unwrap();
    let before = std::fs::read(&file).unwrap();
    assert_eq!(storage::load(&file).unwrap().clips[0].source_in, 2.0);
    p.clips[0].duration = 0;
    assert!(storage::save(&file, &p).is_err());
    assert_eq!(std::fs::read(file).unwrap(), before);
}
#[test]
fn split_uses_frame_rate_and_speed_and_preserves_original_fades() {
    let mut p = fixture();
    let id = p.clips[0].id;
    p.split(id, 55).unwrap();
    let a = &p.clips[0];
    let b = &p.clips[1];
    assert_eq!((a.start, a.duration, b.start, b.duration), (15, 40, 55, 80));
    assert_eq!(b.source_in, 4.0);
    assert_eq!(a.extra["audioFadeIn"], 10);
    assert_eq!(a.extra["audioFadeOut"], 0);
    assert_eq!(b.extra["audioFadeIn"], 0);
    assert_eq!(b.extra["audioFadeOut"], 20);
    assert_ne!(a.id, b.id);
}
#[test]
fn failed_split_does_not_mutate_project() {
    let mut p = fixture();
    let id = p.clips[0].id;
    let before = serde_json::to_value(&p).unwrap();
    assert!(p.split(id, 15).is_err());
    assert_eq!(serde_json::to_value(&p).unwrap(), before);
    p.clips[0]
        .extra
        .insert("keyframes".into(), json!([{"frame":0}]));
    let before = serde_json::to_value(&p).unwrap();
    assert!(p.split(id, 50).is_err());
    assert_eq!(serde_json::to_value(&p).unwrap(), before);
}
#[test]
fn detach_preserves_source_trim_speed_and_does_not_shift_existing_audio() {
    let mut p = fixture();
    let id = p.clips[0].id;
    let mut occupied = p.clips[0].clone();
    occupied.id = Uuid::new_v4();
    occupied.track_id = "music".into();
    occupied.kind = "audio".into();
    p.clips.push(occupied.clone());
    let audio_id = p.detach_audio(id).unwrap();
    let a = p.clips.iter().find(|c| c.id == audio_id).unwrap();
    assert_eq!(
        (a.start, a.duration, a.source_in, a.speed, a.volume),
        (15, 120, 2.0, 1.5, 0.7)
    );
    assert_ne!(a.track_id, "music");
    assert_eq!(p.clips[0].volume, 0.0);
    assert_eq!(p.clips[1].start, occupied.start);
    assert_eq!(p.tracks.len(), 4);
}
#[test]
fn locked_track_blocks_editing() {
    let mut p = fixture();
    p.tracks[1].locked = true;
    let id = p.clips[0].id;
    assert!(p.split(id, 30).is_err());
    assert!(p.detach_audio(id).is_err());
    assert!(p.remove(id).is_err());
}
#[test]
fn unsupported_versions_overflow_and_invalid_tracks_are_rejected() {
    let mut p = fixture();
    p.version = 2;
    assert!(p.validate().is_err());
    p.version = 1;
    p.clips[0].start = u64::MAX;
    assert!(p.validate().is_err());
    p.clips[0].start = 0;
    p.clips[0].track_id = "missing".into();
    assert!(p.validate().is_err());
}
#[test]
fn real_typescript_fixture_survives_rust_roundtrip() {
    let value: Value = serde_json::from_str(include_str!("fixtures/legacy-project.json")).unwrap();
    let p: Project = serde_json::from_value(value.clone()).unwrap();
    p.validate().unwrap();
    let out = serde_json::to_value(p).unwrap();
    // JSON has a single number type; Rust serializes typed f64 fields as 1.0.
    fn numeric_form(v: &mut Value) {
        match v {
            Value::Number(n) => *v = json!(n.as_f64().unwrap()),
            Value::Array(items) => items.iter_mut().for_each(numeric_form),
            Value::Object(fields) => fields.values_mut().for_each(numeric_form),
            _ => {}
        }
    }
    let mut out = out;
    let mut value = value;
    numeric_form(&mut out);
    numeric_form(&mut value);
    assert_eq!(out, value);
}

#[test]
fn splitting_animated_text_preserves_the_original_curve_on_both_sides() {
    let mut p = fixture();
    let c = &mut p.clips[0];
    c.kind = "text".into();
    c.track_id = "text".into();
    c.extra.insert("text".into(), json!("原稿"));
    c.extra.insert("keyframes".into(),json!([{"frame":0,"x":0,"y":0,"scale":1,"opacity":1,"easing":"ease-in-out"},{"frame":120,"x":1,"y":0.5,"scale":2,"opacity":0.2}]));
    let original = c.clone();
    let at = 55;
    let offset = at - original.start;
    p.split(original.id, at).unwrap();
    for frame in 0..120 {
        let expected = reelume_native::editing::transform_at(&original, frame);
        let actual = if frame < offset {
            reelume_native::editing::transform_at(&p.clips[0], frame)
        } else {
            reelume_native::editing::transform_at(&p.clips[1], frame - offset)
        };
        for i in 0..4 {
            assert!(
                (expected[i] - actual[i]).abs() < 1e-9,
                "frame {frame}, component {i}"
            );
        }
    }
}
