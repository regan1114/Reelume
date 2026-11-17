use reelume_native::{
    editing,
    media::Runtime,
    project::{Extra, Project},
    render::{self, ExportSettings},
};
use serde_json::json;
use std::{process::Command, sync::atomic::AtomicBool};
#[test]
fn plans_boundaries_and_easing_without_changing_source() {
    let mut p = Project::default();
    p.clips
        .push(editing::new_clip("shape", "main", 15, 600, "shape"));
    assert_eq!(
        render::segments(&p),
        [(0, 15), (15, 300), (300, 600), (600, 615)]
    );
    assert_eq!(render::output_size(&p, 720).unwrap(), (1280, 720));
    assert!(render::output_size(&p, 100).is_err());
    let mut extreme = p.clone();
    extreme.width = 8192;
    extreme.height = 16;
    assert!(render::output_size(&extreme, 2160).is_err());
    assert_eq!(render::tempo(0.25), "atempo=0.5,atempo=0.50000000");
    let mut c = p.clips[0].clone();
    c.extra.insert(
        "keyframes".into(),
        json!([{"frame":0,"scale":1,"easing":"ease-in"},{"frame":30,"scale":2}]),
    );
    assert!(render::key_expression(&c, "scale", "t", 30).contains("pow("));
}
#[test]
#[ignore = "requires FFmpeg, FFprobe and bundled fonts"]
fn exports_video_image_text_and_audio_with_atomic_cancellation() {
    let dir = tempfile::tempdir().unwrap();
    let rt = Runtime::discover();
    let src = dir.path().join("有聲影片.mp4");
    assert!(
        Command::new(&rt.ffmpeg)
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "color=c=red:s=320x180:r=30:d=2",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=2",
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "aac",
                "-shortest"
            ])
            .arg(&src)
            .status()
            .unwrap()
            .success()
    );
    let m = rt.probe(&src).unwrap();
    let mut p = Project::default();
    p.width = 320;
    p.height = 180;
    p.media_ids.push(m.id);
    let mut c = editing::new_clip("video", "main", 0, 60, "video");
    c.media_id = Some(m.id);
    p.clips.push(c);
    let mut c = editing::new_clip("text", "text", 15, 30, "標題");
    c.extra.extend(Extra::from([
        ("text".into(), json!("Rust 字幕")),
        ("fontSize".into(), json!(32)),
    ]));
    p.clips.push(c);
    std::fs::create_dir_all(dir.path().join("cache")).unwrap();
    std::fs::create_dir_all(dir.path().join("media")).unwrap();
    let gain = reelume_native::media_tools::loudness(
        &rt,
        &m,
        &p.clips[0],
        p.fps,
        -16.0,
        dir.path(),
        &AtomicBool::new(false),
    )
    .unwrap();
    assert!(gain["gainDb"].as_f64().unwrap().is_finite());
    assert!(gain["truePeakDb"].as_f64().unwrap() + gain["gainDb"].as_f64().unwrap() <= -0.99);
    let freeze =
        reelume_native::media_tools::freeze(&rt, &m, 0.5, dir.path(), &AtomicBool::new(false))
            .unwrap();
    assert_eq!(freeze.kind, "image");
    assert!(freeze.owned);
    let proxy =
        reelume_native::media_tools::proxy(&rt, &m, dir.path(), &AtomicBool::new(false)).unwrap();
    assert_eq!(proxy.path, m.path);
    assert_ne!(
        reelume_native::media_tools::preview_media(vec![proxy])[0].path,
        m.path
    );
    let wave = image::load_from_memory(&rt.waveform(&m).unwrap()).unwrap();
    assert_eq!(wave.width(), 2048);
    let cut = dir.path().join("source-cut.mp4");
    let mut part = p.clips[0].clone();
    part.source_in = 0.5;
    part.duration = 30;
    reelume_native::media_tools::export_selection(
        &rt,
        &[part],
        &[m.clone()],
        p.fps,
        &cut,
        &AtomicBool::new(false),
        |_| {},
    )
    .unwrap();
    assert!((rt.probe(&cut).unwrap().duration - 1.0).abs() < 0.15);
    let dest = dir.path().join("輸出 空格.mp4");
    let settings = ExportSettings {
        resolution: 360,
        high_quality: false,
        hardware: false,
    };
    render::export(
        &rt,
        &p,
        &[m.clone()],
        &settings,
        &dest,
        &AtomicBool::new(false),
        |_| {},
    )
    .unwrap();
    let chunk = dir.path().join("chunk.mp4");
    let hardware_output = dir.path().join("hardware.mp4");
    render::export(
        &rt,
        &p,
        &[m.clone()],
        &ExportSettings {
            hardware: true,
            ..settings.clone()
        },
        &hardware_output,
        &AtomicBool::new(false),
        |_| {},
    )
    .unwrap();
    assert!((rt.probe(&hardware_output).unwrap().duration - 2.0).abs() < 0.1);
    render::export_range(
        &rt,
        &p,
        &[m.clone()],
        &settings,
        &chunk,
        20,
        50,
        &AtomicBool::new(false),
        |_| {},
    )
    .unwrap();
    let part = rt.probe(&chunk).unwrap();
    assert!(part.has_audio);
    assert!((part.duration - 1.0).abs() < 0.1);
    let output = rt.probe(&dest).unwrap();
    assert!(output.has_audio);
    assert_eq!((output.width, output.height), (640, 360));
    assert!((output.duration - 2.0).abs() < 0.1);
    let frame = image::load_from_memory(&rt.frame(&output, 0.1, 640, 360).unwrap())
        .unwrap()
        .to_rgb8();
    let pixel = frame.get_pixel(5, 5).0;
    assert!(pixel[0] > 240 && pixel[1] < 20);
    let frame = image::load_from_memory(&rt.frame(&output, 0.75, 640, 360).unwrap())
        .unwrap()
        .to_rgb8();
    assert!(
        frame
            .pixels()
            .filter(|p| p[0] > 180 && p[1] > 180 && p[2] > 180)
            .count()
            > 100,
        "text must be visible"
    );
    let pixel = frame.get_pixel(5, 5).0;
    assert!(
        pixel[0] > 240 && pixel[1] < 20,
        "text layer must preserve transparency"
    );
    let preview = render::preview_frame(
        &rt,
        &p,
        &[m.clone()],
        22,
        dir.path(),
        &AtomicBool::new(false),
    )
    .unwrap();
    let preview = image::load_from_memory(&preview).unwrap().to_rgb8();
    assert!(
        preview
            .pixels()
            .filter(|p| p[0] > 180 && p[1] > 180 && p[2] > 180)
            .count()
            > 100
    );
    let mut effect_project = p.clone();
    effect_project.extra.insert(
        "effects".into(),
        json!({"enabled":["snow","spectrum"],"intensity":0.8,"seed":42}),
    );
    let fx = dir.path().join("effects.mp4");
    render::export(
        &rt,
        &effect_project,
        &[m.clone()],
        &settings,
        &fx,
        &AtomicBool::new(false),
        |_| {},
    )
    .unwrap();
    let fx = rt.probe(&fx).unwrap();
    assert!(fx.has_audio);
    assert!((fx.duration - 2.0).abs() < 0.1);
    let fx_frame = image::load_from_memory(&rt.frame(&fx, 0.1, 640, 360).unwrap())
        .unwrap()
        .to_rgb8();
    assert_ne!(
        fx_frame, frame,
        "effects compositor must alter actual output frames"
    );
    let before = std::fs::read(&dest).unwrap();
    assert!(
        render::export(
            &rt,
            &p,
            &[m],
            &settings,
            &dest,
            &AtomicBool::new(true),
            |_| {}
        )
        .is_err()
    );
    assert_eq!(std::fs::read(&dest).unwrap(), before);
    assert!(!std::fs::read_dir(dir.path()).unwrap().any(|e| {
        e.unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".reelume-export-")
    }));
}

#[test]
#[ignore = "requires FFmpeg, FFprobe and bundled fonts"]
fn logo_corners_match_in_preview_and_export() {
    let rt = Runtime::discover();
    let dir = tempfile::tempdir().unwrap();
    let image_path = dir.path().join("logo.png");
    image::RgbImage::from_pixel(160, 90, image::Rgb([0, 255, 0]))
        .save(&image_path)
        .unwrap();
    let m = rt.probe(&image_path).unwrap();
    let mut p = Project::default();
    p.width = 320;
    p.height = 180;
    p.media_ids.push(m.id);
    let corners = [(-0.38, -0.35), (0.38, -0.35), (-0.38, 0.35), (0.38, 0.35)];
    for (i, (x, y)) in corners.iter().enumerate() {
        let mut clip = editing::new_clip("image", "main", i as u64 * 3, 3, "logo");
        clip.media_id = Some(m.id);
        clip.extra.extend([
            ("logo".into(), json!(true)),
            ("x".into(), json!(x)),
            ("y".into(), json!(y)),
            ("scale".into(), json!(0.15)),
        ]);
        p.clips.push(clip);
    }
    let path = dir.path().join("corners.mp4");
    render::export(
        &rt,
        &p,
        &[m.clone()],
        &ExportSettings {
            resolution: 360,
            high_quality: false,
            hardware: false,
        },
        &path,
        &AtomicBool::new(false),
        |_| {},
    )
    .unwrap();
    let video = rt.probe(&path).unwrap();
    for (i, (x, y)) in corners.iter().enumerate() {
        let frame = i as u64 * 3 + 1;
        let preview = render::preview_frame(
            &rt,
            &p,
            &[m.clone()],
            frame,
            dir.path(),
            &AtomicBool::new(false),
        )
        .unwrap();
        let exported = rt
            .frame(&video, frame as f64 / p.fps as f64, 640, 360)
            .unwrap();
        for bytes in [preview, exported] {
            let pixels = image::load_from_memory(&bytes).unwrap().to_rgb8();
            let pixel = pixels
                .get_pixel(
                    ((x + 0.5) * pixels.width() as f64) as u32,
                    ((y + 0.5) * pixels.height() as f64) as u32,
                )
                .0;
            assert!(
                pixel[1] > 220 && pixel[0] < 30 && pixel[2] < 30,
                "Logo must be at corner {i}: {pixel:?}"
            );
        }
    }
}

#[test]
#[ignore = "requires a system audio output device and FFmpeg"]
fn device_playback_decodes_video_and_advances_clock() {
    let dir = tempfile::tempdir().unwrap();
    let rt = Runtime::discover();
    let dest = dir.path().join("device.mp4");
    assert!(
        Command::new(&rt.ffmpeg)
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "color=c=red:s=640x360:r=30:d=2",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=2",
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "aac",
                "-shortest"
            ])
            .arg(&dest)
            .status()
            .unwrap()
            .success()
    );
    // Exercise the real audio clock and bounded video decoder without audible test sound.
    let mut player =
        reelume_native::playback::Session::open(&rt, &dest, 15, 60, 30, 640, 360).unwrap();
    player.set_volume(0.0);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    let mut saw_frame = false;
    let mut advanced = false;
    while std::time::Instant::now() < deadline {
        let (frame, pixels, done) = player.tick();
        saw_frame |= pixels.is_some();
        advanced |= frame > 25;
        if done || (saw_frame && advanced) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(
        saw_frame && advanced,
        "native playback must decode frames and advance its audio clock"
    );
    drop(player);
}

#[test]
#[ignore = "requires FFmpeg and FFprobe"]
fn preview_audio_keeps_stereo_and_existing_speech_mix_stays_mono() {
    let dir = tempfile::tempdir().unwrap();
    let rt = Runtime::discover();
    let src = dir.path().join("stereo.wav");
    let mut wav = hound::WavWriter::create(
        &src,
        hound::WavSpec {
            channels: 2,
            sample_rate: 48000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        },
    )
    .unwrap();
    for i in 0..48000 {
        let sample = ((i as f64 * 440.0 * std::f64::consts::TAU / 48000.0).sin() * 5000.0) as i16;
        wav.write_sample(sample).unwrap();
        wav.write_sample(-sample).unwrap();
    }
    wav.finalize().unwrap();
    let media = rt.probe(&src).unwrap();
    let mut p = Project::default();
    let mut clip = editing::new_clip("audio", "music", 0, 30, "stereo");
    clip.media_id = Some(media.id);
    p.clips.push(clip);
    let cancel = AtomicBool::new(false);
    render::preview_audio_mix(&rt, &p, &[media.clone()], dir.path(), &cancel).unwrap();
    let mut reader = hound::WavReader::open(dir.path().join("audio.wav")).unwrap();
    assert_eq!(reader.spec().channels, 2);
    assert_eq!(reader.spec().sample_rate, 48000);
    let samples: Vec<_> = reader.samples::<i16>().map(Result::unwrap).collect();
    assert_eq!(samples.len(), 96000);
    assert!(samples.iter().any(|s| s.abs() > 1000));
    assert!(
        samples
            .chunks_exact(2)
            .all(|s| (i32::from(s[0]) + i32::from(s[1])).abs() < 5)
    );
    render::audio_mix(
        &rt,
        &p,
        &[media],
        0.0,
        1.0,
        16000,
        dir.path(),
        "speech.wav",
        &cancel,
    )
    .unwrap();
    let reader = hound::WavReader::open(dir.path().join("speech.wav")).unwrap();
    assert_eq!(reader.spec().channels, 1);
    assert_eq!(reader.spec().sample_rate, 16000);
}
