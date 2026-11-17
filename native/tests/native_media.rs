use reelume_native::{media::Runtime, native_audio};
use std::path::Path;
fn without_external_engines() -> Runtime {
    Runtime {
        ffmpeg: "/missing/ffmpeg".into(),
        ffprobe: "/missing/ffprobe".into(),
    }
}
fn wav(path: &Path) {
    let mut writer = hound::WavWriter::create(
        path,
        hound::WavSpec {
            channels: 2,
            sample_rate: 48000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        },
    )
    .unwrap();
    for frame in 0..48000 {
        let value: i16 = if frame < 24000 { 0 } else { 16384 };
        writer.write_sample(value).unwrap();
        writer.write_sample(value).unwrap();
    }
    writer.finalize().unwrap();
}
#[test]
fn wav_and_image_work_with_no_ffmpeg_or_ffprobe() {
    let dir = tempfile::tempdir().unwrap();
    let rt = without_external_engines();
    let sound = dir.path().join("聲音.wav");
    wav(&sound);
    let audio = rt.probe(&sound).unwrap();
    assert_eq!(audio.kind, "audio");
    assert_eq!(audio.duration, 1.0);
    let wave = image::load_from_memory(&rt.waveform(&audio).unwrap())
        .unwrap()
        .to_rgba8();
    assert_eq!(wave.dimensions(), (2048, 64));
    assert!(
        wave.enumerate_pixels()
            .filter(|(x, _, _)| *x < 1000)
            .all(|(_, _, p)| p[3] == 0)
    );
    assert!(
        wave.enumerate_pixels()
            .filter(|(x, _, _)| *x > 1100)
            .any(|(_, _, p)| p[3] == 255)
    );
    let png = dir.path().join("圖片.png");
    image::RgbaImage::from_pixel(64, 32, image::Rgba([255, 0, 0, 128]))
        .save(&png)
        .unwrap();
    let record = rt.probe(&png).unwrap();
    assert_eq!(
        (record.width, record.height, record.has_audio),
        (64, 32, false)
    );
    let frame = image::load_from_memory(&rt.frame(&record, 3.0, 16, 16).unwrap())
        .unwrap()
        .to_rgba8();
    assert_eq!(frame.dimensions(), (16, 8));
    assert_eq!(frame.get_pixel(0, 0).0, [255, 0, 0, 128]);
    assert!(rt.frame(&record, 0.0, 0, 16).is_err());
    assert!(rt.frame(&record, 0.0, 16384, 16384).is_err());
}
#[test]
fn truncated_audio_is_not_presented_as_a_complete_waveform() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bad.wav");
    wav(&path);
    let record = native_audio::probe(&path).unwrap();
    std::fs::OpenOptions::new()
        .write(true)
        .open(&path)
        .unwrap()
        .set_len(1024)
        .unwrap();
    assert!(native_audio::waveform(&record).is_err());
}
#[test]
#[ignore = "uses FFmpeg only to generate independent codec fixtures"]
fn rust_waveforms_decode_mp3_flac_vorbis_and_video_aac() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("source.wav");
    wav(&input);
    let rt = Runtime::discover();
    for (extension, codec) in [
        ("mp3", "libmp3lame"),
        ("flac", "flac"),
        ("ogg", "libvorbis"),
        ("m4a", "aac"),
    ] {
        let path = dir.path().join(format!("output.{extension}"));
        assert!(
            std::process::Command::new(&rt.ffmpeg)
                .args(["-hide_banner", "-loglevel", "error", "-i"])
                .arg(&input)
                .args(["-c:a", codec])
                .arg(&path)
                .status()
                .unwrap()
                .success()
        );
        let record = rt.probe(&path).unwrap();
        assert!((record.duration - 1.0).abs() < 0.1);
        native_audio::waveform(&record).unwrap_or_else(|e| panic!("native {extension}: {e}"));
        let wave = without_external_engines()
            .waveform(&record)
            .unwrap_or_else(|e| panic!("{extension}: {e}"));
        assert_eq!(image::load_from_memory(&wave).unwrap().width(), 2048);
        if ["mp3", "flac"].contains(&extension) {
            assert_eq!(
                without_external_engines().probe(&path).unwrap().kind,
                "audio"
            );
        }
    }
}

#[test]
fn rust_vocal_focus_preserves_timing_and_cancel_preserves_source() {
    use std::sync::atomic::AtomicBool;
    let dir = tempfile::tempdir().unwrap();
    let mut energy = vec![];
    for frequency in [20.0, 1000.0, 7500.0] {
        let path = dir.path().join(format!("tone-{frequency}.wav"));
        let mut writer = hound::WavWriter::create(
            &path,
            hound::WavSpec {
                channels: 1,
                sample_rate: 16000,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            },
        )
        .unwrap();
        for i in 0..16000 {
            let sample = (std::f64::consts::TAU * frequency * i as f64 / 16000.0).sin() * 10000.0;
            writer.write_sample(sample as i16).unwrap();
        }
        writer.finalize().unwrap();
        let original = std::fs::read(&path).unwrap();
        assert!(native_audio::focus_vocals(&path, &AtomicBool::new(true)).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), original);
        native_audio::focus_vocals(&path, &AtomicBool::new(false)).unwrap();
        let decoded: Vec<f64> = hound::WavReader::open(&path)
            .unwrap()
            .samples::<i16>()
            .map(|v| v.unwrap() as f64 / 32768.0)
            .collect();
        assert_eq!(decoded.len(), 16000);
        energy.push((decoded[1600..].iter().map(|v| v * v).sum::<f64>() / 14400.0).sqrt());
    }
    assert!(energy[1] > 0.2);
    assert!(energy[0] < energy[1] / 5.0);
    assert!(energy[2] < energy[1] / 5.0);
    assert_eq!(
        std::fs::read_dir(dir.path()).unwrap().count(),
        3,
        "cancellation cleans scratch files"
    );
}

#[test]
fn native_jpeg_preview_and_dimensions_respect_exif_orientation() {
    use image::ImageEncoder;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("portrait.jpg");
    let mut jpeg = image::codecs::jpeg::JpegEncoder::new_with_quality(
        std::fs::File::create(&path).unwrap(),
        100,
    );
    let exif = vec![
        b'I', b'I', 42, 0, 8, 0, 0, 0, 1, 0, 0x12, 1, 3, 0, 1, 0, 0, 0, 6, 0, 0, 0, 0, 0, 0, 0,
    ];
    jpeg.set_exif_metadata(exif).unwrap();
    let pixels = image::RgbImage::from_fn(64, 32, |x, _| {
        if x < 32 {
            image::Rgb([255, 0, 0])
        } else {
            image::Rgb([0, 0, 255])
        }
    });
    jpeg.write_image(pixels.as_raw(), 64, 32, image::ExtendedColorType::Rgb8)
        .unwrap();
    let rt = without_external_engines();
    let record = rt.probe(&path).unwrap();
    assert_eq!((record.width, record.height), (32, 64));
    let preview = image::load_from_memory(&rt.frame(&record, 0.0, 32, 64).unwrap())
        .unwrap()
        .to_rgb8();
    assert_eq!(preview.dimensions(), (32, 64));
    assert!(preview.get_pixel(16, 8)[0] > 230);
    assert!(preview.get_pixel(16, 56)[2] > 230);
}
