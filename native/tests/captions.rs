use reelume_native::{
    caption_batch::{self, Options},
    editing, karaoke,
    project::Project,
    traditional,
};
use serde_json::json;
#[test]
fn native_traditional_conversion_matches_original_opencc() {
    let cases: Vec<(String, String)> =
        serde_json::from_slice(include_bytes!("../assets/opencc/cases.json")).unwrap();
    for (source, expected) in cases {
        assert_eq!(traditional::convert(&source), expected);
    }
}
#[test]
fn batch_edits_keep_graphemes_and_invalidate_only_changed_word_timings() {
    assert_eq!(caption_batch::wrap("你好👨‍👩‍👧‍👦世界", 3), "你好👨‍👩‍👧‍👦\n世界");
    let mut p = Project::default();
    let mut c = editing::new_clip("text", "text", 30, 90, "Hi");
    c.extra.insert("text".into(), json!("Hello, 世界!"));
    karaoke::manual(&mut c).unwrap();
    let id = c.id;
    p.clips.push(c);
    let options = Options {
        find: "Hello".into(),
        replace: "你好".into(),
        punctuation: "traditional".into(),
        line_length: 0,
        style: None,
    };
    caption_batch::apply(&mut p, &[id], &options).unwrap();
    assert_eq!(p.clips[0].extra["text"], "你好， 世界！");
    assert_eq!(p.clips[0].extra["karaoke"]["enabled"], false);
    let before = serde_json::to_value(&p).unwrap();
    p.tracks[0].locked = true;
    let options = Options {
        find: "你好".into(),
        replace: "changed".into(),
        ..Default::default()
    };
    caption_batch::apply(&mut p, &[id], &options).unwrap();
    assert_eq!(p.clips[0].extra["text"], before["clips"][0]["text"]);
}
#[test]
fn manual_lrc_uses_real_clip_offset_and_preserves_latin_words() {
    let mut c = editing::new_clip("text", "text", 60, 90, "你好 Rust world");
    c.extra.insert("text".into(), json!("你好 Rust world"));
    karaoke::manual(&mut c).unwrap();
    assert_eq!(
        karaoke::units("你好 Rust world"),
        vec!["你", "好 ", "Rust ", "world"]
    );
    assert!(
        karaoke::lrc(&c, 30)
            .unwrap()
            .starts_with("[00:02.00]<00:02.00>你")
    );
}
