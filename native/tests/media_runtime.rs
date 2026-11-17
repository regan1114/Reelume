use reelume_native::media::Runtime;
use std::process::Command;

#[test]
#[ignore = "requires installed or packaged FFmpeg and FFprobe runtimes"]
fn imports_video_audio_and_images_and_decodes_requested_frames() {
    let rt = Runtime::discover();
    let dir = tempfile::tempdir().unwrap();
    let video = dir.path().join("有 空格的影片.mp4");
    let status = Command::new(&rt.ffmpeg)
        .args([
            "-hide_banner",
            "-nostdin",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=c=red:s=320x180:r=30:d=1",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=1",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-shortest",
        ])
        .arg(&video)
        .status()
        .unwrap();
    assert!(status.success());
    let m = rt.probe(&video).unwrap();
    assert_eq!(m.kind, "video");
    assert!(m.has_audio);
    assert_eq!((m.width, m.height), (320, 180));
    assert!((m.duration - 1.0).abs() < 0.1);
    let bytes = rt.frame(&m, 0.5, 160, 90).unwrap();
    let frame = image::load_from_memory(&bytes).unwrap().to_rgb8();
    assert_eq!(frame.dimensions(), (160, 90));
    let rgb = frame.get_pixel(80, 45).0;
    assert!(rgb[0] > 240 && rgb[1] < 20 && rgb[2] < 20);
    let image = dir.path().join("logo.png");
    std::fs::write(&image, include_bytes!("../assets/demo.png")).unwrap();
    let m = rt.probe(&image).unwrap();
    assert_eq!(m.kind, "image");
    assert!(!m.has_audio);
    assert!(!rt.frame(&m, 0.0, 160, 90).unwrap().is_empty());
    let corrupt = dir.path().join("invalid.mp4");
    std::fs::write(&corrupt, b"invalid").unwrap();
    assert!(rt.probe(&corrupt).is_err());
}
