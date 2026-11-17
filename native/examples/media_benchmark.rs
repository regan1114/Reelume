//! Compare the migrated waveform path with its previous FFmpeg implementation.
use reelume_native::{media::Runtime, native_audio};
use std::{process::Command, time::Instant};
fn main() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("three-minutes.wav");
    let mut wav = hound::WavWriter::create(
        &path,
        hound::WavSpec {
            channels: 1,
            sample_rate: 48000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        },
    )
    .unwrap();
    for frame in 0..180 * 48000 {
        let amplitude = 0.1 + 0.4 * ((frame / 48000) % 3) as f64;
        wav.write_sample(
            ((frame as f64 * std::f64::consts::TAU * 440.0 / 48000.0).sin() * amplitude * 32767.0)
                as i16,
        )
        .unwrap();
    }
    wav.finalize().unwrap();
    let rt = Runtime::discover();
    let media = native_audio::probe(&path).unwrap();
    let mut native = vec![];
    let mut legacy = vec![];
    for run in 0..6 {
        let start = Instant::now();
        let result = native_audio::waveform(&media).unwrap();
        let elapsed = start.elapsed().as_secs_f64();
        assert_eq!(image::load_from_memory(&result).unwrap().width(), 2048);
        if run > 0 {
            native.push(elapsed);
        }
        let start = Instant::now();
        let result = Command::new(&rt.ffmpeg)
            .args(["-hide_banner", "-nostdin", "-loglevel", "error", "-i"])
            .arg(&path)
            .args([
                "-filter_complex",
                "aformat=channel_layouts=mono,showwavespic=s=2048x64:colors=0x999999:scale=sqrt",
                "-frames:v",
                "1",
                "-f",
                "image2pipe",
                "-vcodec",
                "png",
                "pipe:1",
            ])
            .output()
            .unwrap();
        let elapsed = start.elapsed().as_secs_f64();
        assert!(result.status.success());
        assert_eq!(
            image::load_from_memory(&result.stdout).unwrap().width(),
            2048
        );
        if run > 0 {
            legacy.push(elapsed);
        }
    }
    native.sort_by(f64::total_cmp);
    legacy.sort_by(f64::total_cmp);
    println!(
        "180-second 48 kHz mono WAV, warm-cache median of 5 runs\nRust: {:.1} ms\nPrevious FFmpeg path: {:.1} ms\nRatio (FFmpeg / Rust): {:.2}",
        native[2] * 1000.0,
        legacy[2] * 1000.0,
        legacy[2] / native[2]
    );
}
