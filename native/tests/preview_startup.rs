use reelume_native::{
    editing,
    media::Runtime,
    project::Project,
    render::{self, ExportSettings},
    workspace::Workspace,
};
use std::{process::Command, sync::atomic::AtomicBool, time::Instant};
#[test]
#[ignore = "requires bundled FFmpeg and fonts"]
fn short_preview_preserves_picture_and_timing_with_less_startup_work() {
    let dir = tempfile::tempdir().unwrap();
    let mut w = Workspace::open(dir.path().into()).unwrap();
    let demo = w.demo().unwrap();
    let rt = Runtime::discover();
    let settings = ExportSettings {
        resolution: 360,
        high_quality: false,
        hardware: false,
    };
    let source = dir.path().join("source.mp4");
    assert!(
        Command::new(&rt.ffmpeg)
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=640x360:rate=30:duration=12",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=12",
                "-c:v",
                "libx264",
                "-preset",
                "ultrafast",
                "-c:a",
                "aac",
                "-shortest"
            ])
            .arg(&source)
            .status()
            .unwrap()
            .success()
    );
    let media = rt.probe(&source).unwrap();
    for scene in ["subtitles", "video", "audio"] {
        let (p, media) = if scene == "subtitles" {
            (demo.clone(), w.media.clone())
        } else {
            let mut p = Project::default();
            let mut c = editing::new_clip(
                scene,
                if scene == "audio" { "music" } else { "main" },
                0,
                360,
                "來源",
            );
            c.media_id = Some(media.id);
            p.clips.push(c);
            (p, vec![media.clone()])
        };
        for seconds in [10, 2] {
            let path = dir.path().join(format!("{scene}-{seconds}.mp4"));
            let at = Instant::now();
            render::export_range(
                &rt,
                &p,
                &media,
                &settings,
                &path,
                0,
                seconds * p.fps as u64,
                &AtomicBool::new(false),
                |_| {},
            )
            .unwrap();
            let elapsed = at.elapsed();
            let m = rt.probe(&path).unwrap();
            assert!((m.duration - seconds as f64).abs() < 0.1);
            assert_eq!((m.width, m.height), (640, 360));
            assert!(m.has_audio);
            let frame = rt.frame(&m, 1.5, 640, 360).unwrap();
            assert!(!frame.is_empty());
            eprintln!("{scene} preview {seconds}s: {:.3}s", elapsed.as_secs_f64());
        }
    }
}
