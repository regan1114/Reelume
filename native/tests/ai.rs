use reelume_native::{
    ai, editing, engine,
    media::Runtime,
    project::{Extra, Project},
};
use serde_json::json;
use std::{process::Command, sync::atomic::AtomicBool};
#[test]
fn caption_windows_own_each_segment_once_and_preserve_style() {
    let p = Project::default();
    let style = Extra::from([("fontSize".into(), json!(90))]);
    let value = json!({"transcription":[{"text":"第一句","offsets":{"from":0,"to":2000}},{"text":"第二句","offsets":{"from":29000,"to":31000}},{"text":"[BLANK_AUDIO]","offsets":{"from":4000,"to":5000}}]});
    let a = ai::transcript_clips(&value, &p, 0.0, 0.0, 30.0, &style).unwrap();
    assert_eq!(a.len(), 1);
    assert_eq!(a[0].extra["fontSize"], 90);
    assert_eq!(a[0].extra["y"], 0.35);
    let b = ai::transcript_clips(&value, &p, 0.0, 30.0, 60.0, &style).unwrap();
    assert_eq!(b.len(), 1);
    assert_eq!(b[0].start, 900);
    assert_eq!(b[0].duration, 30);
}
#[test]
fn engine_cancellation_does_not_launch_process() {
    let dir = tempfile::tempdir().unwrap();
    let result = engine::run(
        std::path::Path::new("/does/not/exist"),
        &[],
        None,
        dir.path(),
        &AtomicBool::new(true),
        |_| {},
    );
    assert!(result.unwrap_err().contains("取消"));
}
#[test]
#[ignore = "requires packaged AI engines and models"]
fn real_local_vocals_and_speech_engines_produce_results() {
    let dir = tempfile::tempdir().unwrap();
    for child in ["cache", "media"] {
        std::fs::create_dir(dir.path().join(child)).unwrap();
    }
    let rt = Runtime::discover();
    let source = dir.path().join("silence.wav");
    assert!(
        Command::new(&rt.ffmpeg)
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "anullsrc=r=44100:cl=stereo",
                "-t",
                "1"
            ])
            .arg(&source)
            .status()
            .unwrap()
            .success()
    );
    let m = rt.probe(&source).unwrap();
    let result = ai::vocals(&rt, &m, dir.path(), &AtomicBool::new(false), |_, _| {}).unwrap();
    assert_eq!(result.kind, "audio");
    assert!((result.duration - 1.0).abs() < 0.05);
    assert!(result.path.is_file());
    let speech =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/original-en.wav");
    let m = rt.probe(&speech).unwrap();
    let mut p = Project::default();
    let mut c = editing::new_clip(
        "audio",
        "music",
        0,
        (m.duration * 30.0).ceil() as u64,
        "speech",
    );
    c.media_id = Some(m.id);
    p.media_ids.push(m.id);
    p.clips.push(c);
    let clips = ai::captions_with_options(
        &rt,
        &p,
        &[m],
        &Extra::new(),
        dir.path(),
        &AtomicBool::new(false),
        |_, _| {},
        &ai::SpeechOptions {
            karaoke: true,
            lyrics: true,
            vocal_focus: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(!clips.is_empty(), "actual speech should yield subtitles");
    assert!(clips.iter().all(|c| c.duration > 0));
}

#[test]
fn alignment_keeps_unmatched_lines_and_valid_word_timing() {
    let p = Project::default();
    let v = json!({"segments":[{"id":0,"text":"你好","start":1.0,"end":2.0,"words":[{"text":"你","start":1.0,"end":1.5},{"text":"好","start":1.5,"end":2.0}]}],"unmatched":[{"id":1,"text":"未對齊","reason":"not found"}]});
    let (clips, pending) = ai::alignment_clips(&v, &p, &Extra::new()).unwrap();
    assert_eq!(pending[0]["text"], "未對齊");
    assert_eq!(clips[0].start, 30);
    assert_eq!(clips[0].duration, 30);
    assert!(reelume_native::raster::has_karaoke(&clips[0]));
}
#[test]
#[ignore = "requires packaged lyric alignment engine and model"]
fn real_known_lyrics_alignment_keeps_every_source_line() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("cache")).unwrap();
    let rt = Runtime::discover();
    let source =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/original-lyrics.wav");
    let m = rt.probe(&source).unwrap();
    let mut p = Project::default();
    let mut c = editing::new_clip(
        "audio",
        "music",
        0,
        (m.duration * 30.0).ceil() as u64,
        "song",
    );
    c.media_id = Some(m.id);
    p.media_ids.push(m.id);
    p.clips.push(c);
    let (clips, pending) = ai::align_lyrics(
        &rt,
        &p,
        &[m],
        &Extra::new(),
        "We walk into the morning light.\nWe sing a song and feel all right.",
        dir.path(),
        &AtomicBool::new(false),
        |_, _| {},
    )
    .unwrap();
    assert!(!clips.is_empty(), "known original lyrics should align");
    assert_eq!(clips.len() + pending.len(), 2);
}
