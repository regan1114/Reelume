use reelume_native::{
    editing,
    raster::{Rasterizer, has_karaoke},
};
use serde_json::json;
#[test]
fn native_karaoke_fills_timed_words_and_respects_split_offset() {
    let mut c = editing::new_clip("text", "text", 0, 60, "lyrics");
    c.extra.insert("text".into(), json!("你好 Rust"));
    c.extra.insert("fontSize".into(), json!(60));
    c.extra.insert("karaoke".into(),json!({"enabled":true,"color":"#ffff00","offset":0,"words":[{"text":"你好 ","start":0,"end":30},{"text":"Rust","start":30,"end":60}]}));
    assert!(has_karaoke(&c));
    let dir = tempfile::tempdir().unwrap();
    let raster = Rasterizer::shared().unwrap();
    let frame = raster.prepare(&c, 640, 360, 640).unwrap();
    let mut counts = vec![];
    for at in [0, 15, 30, 60] {
        let file = dir.path().join(format!("{at}.png"));
        frame.save(&file, at).unwrap();
        let img = image::open(file).unwrap().to_rgba8();
        counts.push(
            img.pixels()
                .filter(|p| p[0] > 180 && p[1] > 180 && p[2] < 80 && p[3] > 200)
                .count(),
        );
    }
    assert_eq!(counts[0], 0);
    assert!(counts[1] > 100);
    assert!(counts[2] > counts[1]);
    assert!(counts[3] > counts[2]);
    c.extra.get_mut("karaoke").unwrap()["offset"] = json!(30);
    let shifted = raster.prepare(&c, 640, 360, 640).unwrap();
    let path = dir.path().join("shift.png");
    shifted.save(&path, 0).unwrap();
    assert_eq!(
        image::open(path).unwrap().to_rgba8(),
        image::open(dir.path().join("30.png")).unwrap().to_rgba8()
    );
}
