use reelume_native::{editing, media::Runtime, project::Project, render, storage};
use serde_json::json;
use std::{path::Path, process::Command, sync::atomic::AtomicBool};

#[test]
fn fades_are_smooth_bounded_and_survive_save_trim_and_split() {
    let mut p = Project::default();
    let mut c = editing::new_clip("audio", "music", 15, 120, "淡入淡出");
    c.media_id = Some(uuid::Uuid::new_v4());
    assert_eq!(editing::audio_fade_gain(&c, 0.0), 1.0);
    c.extra.insert("audioFadeIn".into(), json!(30));
    c.extra.insert("audioFadeOut".into(), json!(30));
    let gain = |f| editing::audio_fade_gain(&c, f);
    assert_eq!(gain(0.0), 0.0);
    assert!((gain(7.5) - 0.1464466094).abs() < 1e-9);
    assert!((gain(15.0) - 0.5).abs() < 1e-9);
    assert_eq!(gain(30.0), 1.0);
    assert_eq!(gain(90.0), 1.0);
    assert_eq!(gain(120.0), 0.0);
    for f in 0..30 {
        assert!(gain(f as f64) <= gain(f as f64 + 1.0));
        assert!((gain(f as f64) - gain(120.0 - f as f64)).abs() < 1e-9);
    }
    assert!(gain(0.01) / 0.01 < 0.0001);
    assert!((1.0 - gain(29.99)) / 0.01 < 0.0001);
    p.clips.push(c.clone());
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("fades.json");
    storage::save(&path, &p).unwrap();
    p = storage::load(&path).unwrap();
    assert_eq!(p.clips[0].extra["audioFadeIn"], 30);
    assert_eq!(p.clips[0].extra["audioFadeOut"], 30);
    p.split(c.id, 75).unwrap();
    assert_eq!(editing::audio_fade_gain(&p.clips[0], 60.0), 1.0);
    assert_eq!(editing::audio_fade_gain(&p.clips[1], 0.0), 1.0);
    editing::trim_clip(&mut p, c.id, false, -50, &[]).unwrap();
    assert_eq!(editing::audio_fade_frames(&p.clips[0], "audioFadeIn"), 10.0);
    assert_eq!(editing::audio_fade_gain(&p.clips[0], 10.0), 1.0);
    c.extra.insert("audioFadeIn".into(), json!(120));
    c.extra.insert("audioFadeOut".into(), json!(120));
    assert!((editing::audio_fade_gain(&c, 60.0) - 0.25).abs() < 1e-9);
    for key in ["audioFadeIn", "audioFadeOut"] {
        for invalid in [json!(-1), json!("30"), json!(null), json!(1e20)] {
            let mut invalid_project = p.clone();
            invalid_project.clips[0].extra.insert(key.into(), invalid);
            assert!(invalid_project.validate().is_err());
        }
    }
}

fn samples(path: &Path) -> Vec<f64> {
    let mut wav = hound::WavReader::open(path).unwrap();
    let channels = wav.spec().channels as usize;
    assert_eq!(wav.spec().sample_rate, 48000);
    wav.samples::<i16>()
        .step_by(channels)
        .map(|s| s.unwrap() as f64)
        .collect()
}

fn rms(samples: &[f64], seconds: f64) -> f64 {
    let start = (seconds * 48000.0).round() as usize;
    (samples[start..start + 480]
        .iter()
        .map(|s| s * s)
        .sum::<f64>()
        / 480.0)
        .sqrt()
}

#[test]
#[ignore = "requires FFmpeg, FFprobe and bundled fonts"]
fn rendered_fades_match_the_curve_in_preview_export_and_seeked_ranges() {
    let dir = tempfile::tempdir().unwrap();
    let rt = Runtime::discover();
    let source = dir.path().join("tone.wav");
    let mut wav = hound::WavWriter::create(
        &source,
        hound::WavSpec {
            channels: 2,
            sample_rate: 48000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        },
    )
    .unwrap();
    for i in 0..48000 * 10 {
        let sample = ((i as f64 * 440.0 * std::f64::consts::TAU / 48000.0).sin() * 8000.0) as i16;
        wav.write_sample(sample).unwrap();
        wav.write_sample(-sample / 2).unwrap();
    }
    wav.finalize().unwrap();
    let media = rt.probe(&source).unwrap();
    let mut p = Project::default();
    p.width = 320;
    p.height = 180;
    let mut c = editing::new_clip("audio", "music", 15, 120, "tone");
    c.media_id = Some(media.id);
    c.source_in = 0.4;
    c.speed = 2.0;
    c.volume = 0.7;
    c.extra.insert("loudness".into(), json!({"gainDb": -3.0}));
    p.clips.push(c);
    let unfaded = p.clone();
    let cancel = AtomicBool::new(false);
    render::preview_audio_mix(&rt, &p, &[media.clone()], dir.path(), &cancel).unwrap();
    let baseline = samples(&dir.path().join("audio.wav"));
    p.clips[0].extra.insert("audioFadeIn".into(), json!(60));
    p.clips[0].extra.insert("audioFadeOut".into(), json!(45));
    render::preview_audio_mix(&rt, &p, &[media.clone()], dir.path(), &cancel).unwrap();
    let faded = samples(&dir.path().join("audio.wav"));
    assert_eq!(baseline.len(), faded.len());
    assert!(faded[..24000].iter().all(|s| *s == 0.0));
    for local in [0.1, 0.5, 1.0, 1.5, 2.2, 3.0, 3.5, 3.9] {
        let actual = rms(&faded, local + 0.5) / rms(&baseline, local + 0.5);
        let expected = editing::audio_fade_gain(&p.clips[0], (local + 0.005) * 30.0);
        assert!(
            (actual - expected).abs() < 0.015,
            "local={local}: {actual} != {expected}"
        );
    }
    let points = [(0.4, 1.0), (2.4, 0.2), (4.4, 0.8), (8.4, 0.5)];
    reelume_native::volume::save(&mut p.clips[0], &points);
    let expected_gain = |local: f64| {
        let clip = &p.clips[0];
        editing::audio_fade_gain(clip, local * 30.0)
            * reelume_native::volume::gain(&points, clip.source_in + local * clip.speed)
    };
    render::preview_range_audio(&rt, &p, &[media.clone()], 30, 60, dir.path(), &cancel).unwrap();
    let range_path = dir.path().join("audio.wav");
    let range_audio = samples(&range_path);
    assert_eq!(range_audio.len(), 48000);
    let actual = rms(&range_audio, 0.1) / rms(&baseline, 1.1);
    assert!((actual - expected_gain(0.605)).abs() < 0.015);
    let mut stereo = hound::WavReader::open(&range_path).unwrap();
    assert_eq!(stereo.spec().channels, 2);
    let stereo: Vec<i16> = stereo
        .samples()
        .skip(9600)
        .take(960)
        .map(Result::unwrap)
        .collect();
    for pair in stereo.chunks_exact(2) {
        assert!((pair[0] as i32 + 2 * pair[1] as i32).abs() < 10);
    }
    for from in [1.0, 3.5] {
        render::audio_mix(
            &rt,
            &unfaded,
            &[media.clone()],
            from,
            from + 0.5,
            48000,
            dir.path(),
            "slice-unfaded.wav",
            &cancel,
        )
        .unwrap();
        let slice_baseline = samples(&dir.path().join("slice-unfaded.wav"));
        render::audio_mix(
            &rt,
            &p,
            &[media.clone()],
            from,
            from + 0.5,
            48000,
            dir.path(),
            "slice.wav",
            &cancel,
        )
        .unwrap();
        let slice = samples(&dir.path().join("slice.wav"));
        let actual = rms(&slice, 0.1) / rms(&slice_baseline, 0.1);
        let expected = expected_gain(from + 0.105 - 0.5);
        assert!(
            (actual - expected).abs() < 0.02,
            "seek {from}: {actual} != {expected}"
        );
    }
    let settings = render::ExportSettings {
        resolution: 360,
        high_quality: false,
        hardware: false,
    };
    for (from, to) in [(0, 135), (30, 45), (105, 120)] {
        let path = dir.path().join(format!("export-{from}.mp4"));
        let job = reelume_native::jobs::Job::new_range(
            p.clone(),
            vec![media.clone()],
            settings.clone(),
            path.clone(),
            Some((from, to)),
        )
        .unwrap();
        job.save(dir.path()).unwrap();
        let mut job = reelume_native::jobs::list(dir.path(), false)
            .unwrap()
            .into_iter()
            .find(|j| j.id == job.id)
            .unwrap();
        assert_eq!(job.range, Some((from, to)));
        job.run(&rt, dir.path(), &cancel, |_| {}).unwrap();
        let duration = rt.probe(&path).unwrap().duration;
        assert!((duration - (to - from) as f64 / 30.0).abs() < 1.0 / 30.0);
        let decoded = dir.path().join(format!("decoded-{from}.wav"));
        let output = Command::new(&rt.ffmpeg)
            .args(["-hide_banner", "-loglevel", "error", "-i"])
            .arg(&path)
            .args(["-vn", "-ac", "2", "-ar", "48000", "-c:a", "pcm_s16le"])
            .arg(&decoded)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let exported = samples(&decoded);
        let at = if from == 0 { 1.0 } else { 0.1 };
        let absolute = from as f64 / 30.0 + at;
        let actual = rms(&exported, at) / rms(&baseline, absolute);
        let expected = expected_gain(absolute + 0.005 - 0.5);
        assert!(
            (actual - expected).abs() < 0.03,
            "export {from}: {actual} != {expected}"
        );
    }
}

#[test]
fn automation_follows_source_time_through_edits_and_rejects_invalid_points() {
    use reelume_native::volume;
    let mut p = Project::default();
    let mut clip = editing::new_clip("audio", "music", 0, 120, "音樂");
    clip.speed = 2.0;
    clip.source_in = 0.5;
    let mut media: reelume_native::storage::MediaRecord = serde_json::from_value(json!({
        "id":uuid::Uuid::new_v4(),"name":"tone","kind":"audio","path":"/unused/tone.wav","duration":10.0,"width":0,"height":0,"hasAudio":true,"size":1
    })).unwrap();
    clip.media_id = Some(media.id);
    let points = [(0.5, 0.2), (2.5, 0.8), (6.5, 0.4)];
    volume::save(&mut clip, &points);
    let gain_at = |c: &reelume_native::project::Clip, at: u64| {
        volume::gain(
            &volume::read(c).unwrap(),
            volume::source_time(c, (at - c.start) as f64, 30),
        )
    };
    let gain = gain_at(&clip, 80);
    p.clips.push(clip.clone());
    let right = p.split(clip.id, 45).unwrap();
    editing::trim_clip(&mut p, right, true, 10, &[media.clone()]).unwrap();
    let right = p.clips.iter().find(|c| c.id == right).unwrap();
    assert!((gain_at(right, 80) - gain).abs() < 1e-9);
    for invalid in [
        json!([[2.0, 0.1], [1.0, 0.8]]),
        json!([[2.0, 2.0]]),
        json!([[-1.0, 0.5]]),
    ] {
        let mut bad = p.clone();
        bad.clips[0].extra.insert("volumePoints".into(), invalid);
        assert!(bad.validate().is_err());
    }
    // A missing source beyond the selected interval must not prevent a partial export.
    media.path = std::path::PathBuf::from("/unused/tone.wav");
    let mut partial = Project::default();
    partial
        .clips
        .push(editing::new_clip("shape", "main", 0, 30, "片頭"));
    clip.start = 30;
    partial.clips.push(clip);
    assert!(render::validate_export(&partial, &[media.clone()]).is_err());
    assert!(
        reelume_native::jobs::Job::new_range(
            partial,
            vec![media],
            render::ExportSettings {
                resolution: 360,
                high_quality: false,
                hardware: false
            },
            "out.mp4".into(),
            Some((0, 30))
        )
        .is_ok()
    );
}
