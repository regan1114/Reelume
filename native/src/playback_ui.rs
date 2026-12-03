use crate::app::{Event, Reelume};
use eframe::egui;
use std::{
    hash::{Hash, Hasher},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
pub(crate) const PREVIEW_SECONDS: u64 = 2;
impl Reelume {
    pub fn composite_preview(&mut self, ctx: &egui::Context) -> String {
        let key = format!("composite:{}:{}", self.revision, self.frame);
        if (self.playing && !self.playback_slow)
            || self.play_requested
            || self.home
            || self.frame >= self.project.end()
        {
            return key;
        }
        if self.playing && self.composite_cancel.is_some() {
            return key;
        }
        if self
            .composite_target
            .as_ref()
            .is_none_or(|(rev, frame, _)| *rev != self.revision || *frame != self.frame)
        {
            self.composite_target = Some((self.revision, self.frame, std::time::Instant::now()));
            if let Some(cancel) = &self.composite_cancel {
                cancel.store(true, Ordering::Relaxed);
            }
        }
        if self.composite_cancel.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(40));
            return key;
        }
        if self.textures.contains_key(&key) || self.failed_frames.contains(&key) {
            return key;
        }
        if !self.playing
            && self.composite_target.as_ref().unwrap().2.elapsed()
                < std::time::Duration::from_millis(250)
        {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
            return key;
        }
        let media = reelume_native::media_tools::preview_media(self.media());
        if reelume_native::render::validate_export_range(
            &self.project,
            &media,
            self.frame,
            self.frame.saturating_add(1),
        )
        .is_err()
        {
            return key;
        }
        let Some(w) = &self.workspace else {
            return key;
        };
        let root = w.root.join("cache");
        let p = self.project.clone();
        let frame = self.frame;
        let rt = self.runtime.clone();
        let tx = self.tx.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        self.composite_cancel = Some(cancel.clone());
        let result_key = key.clone();
        std::thread::spawn(move || {
            let result =
                reelume_native::render::preview_frame(&rt, &p, &media, frame, &root, &cancel);
            let _ = tx.send(Event::CompositeDone(cancel, result_key, result));
        });
        ctx.request_repaint_after(std::time::Duration::from_millis(40));
        key
    }
    pub fn stop_playback(&mut self) {
        self.playback_activity = None;
        self.playback_slow = false;
        if let Some(cancel) = self.composite_cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        self.timeline_audio = None;
        if let Some(cancel) = self.audio_preview_cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        self.looping_range = false;
        self.audition_end = None;
        self.play_requested = false;
        self.preview_start = None;
        self.playing = false;
        self.playback = None;
        self.playback_texture = None;
        if let Some(cancel) = self.preview_cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
    }
    fn playback_bounds(&self) -> (u64, u64) {
        self.project
            .work_range()
            .filter(|_| self.looping_range)
            .unwrap_or((0, self.project.end()))
    }
    fn preview_path(&self, start: u64) -> std::path::PathBuf {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        if self.looping_range {
            self.playback_bounds().hash(&mut hasher);
        }
        serde_json::to_vec(&self.project).unwrap().hash(&mut hasher);
        for m in self.media() {
            m.path.hash(&mut hasher);
            if let Ok(meta) = std::fs::metadata(&m.path) {
                meta.len().hash(&mut hasher);
                meta.modified().ok().hash(&mut hasher);
            }
        }
        self.workspace
            .as_ref()
            .unwrap()
            .root
            .join("cache")
            .join(format!(
                "preview-v2-{PREVIEW_SECONDS}s-{}-{start}.mp4",
                hasher.finish()
            ))
    }
    fn prepare_preview(&mut self, start: u64) {
        if self.preview_cancel.is_some() || start >= self.playback_bounds().1 {
            return;
        }
        let path = self.preview_path(start);
        if path.is_file() {
            return;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        self.preview_cancel = Some(cancel.clone());
        self.preview_start = Some(start);
        self.preview_progress = 0.0;
        let p = self.project.clone();
        let rt = self.runtime.clone();
        let media = reelume_native::media_tools::preview_media(self.media());
        let tx = self.tx.clone();
        let end = (start + PREVIEW_SECONDS * p.fps as u64).min(self.playback_bounds().1);
        std::thread::spawn(move || {
            let settings = reelume_native::render::ExportSettings {
                resolution: 360,
                high_quality: false,
                hardware: false,
            };
            let result = reelume_native::render::export_range(
                &rt,
                &p,
                &media,
                &settings,
                &path,
                start,
                end,
                &cancel,
                |v| {
                    let _ = tx.send(Event::PreviewProgress(v));
                },
            )
            .map(|_| path);
            let _ = tx.send(Event::PreviewDone(cancel, result));
        });
    }
    fn audio_preview_path(&self) -> std::path::PathBuf {
        let media = self.media();
        let clips: Vec<_> = self
            .project
            .clips
            .iter()
            .filter(|c| {
                matches!(c.kind.as_str(), "audio" | "video")
                    && c.volume > 0.0
                    && !self
                        .project
                        .tracks
                        .iter()
                        .any(|t| t.id == c.track_id && (t.muted || t.hidden))
            })
            .filter_map(|c| {
                let m = media
                    .iter()
                    .find(|m| Some(m.id) == c.media_id && m.has_audio)?;
                let meta = std::fs::metadata(&m.path).ok();
                Some(serde_json::json!([
                    c.start,
                    c.duration,
                    c.source_in,
                    c.speed,
                    c.volume,
                    c.extra.get("volumePoints"),
                    c.extra.get("audioFadeIn"),
                    c.extra.get("audioFadeOut"),
                    c.extra.get("denoise"),
                    c.extra.get("loudness"),
                    m.path,
                    meta.as_ref().map(|m| m.len()),
                    meta.and_then(|m| m.modified().ok())
                        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                        .map(|d| d.as_nanos().to_string())
                ]))
            })
            .collect();
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        if self.looping_range {
            self.project.work_range().hash(&mut hash);
        }
        serde_json::to_vec(&(self.project.fps, self.project.end(), clips))
            .unwrap()
            .hash(&mut hash);
        self.workspace
            .as_ref()
            .unwrap()
            .root
            .join("cache")
            .join(format!(
                "{}-{}-{}.wav",
                if self.looping_range {
                    "audio-loop"
                } else {
                    "audio-v2"
                },
                self.project.id,
                hash.finish()
            ))
    }
    fn prepare_audio_preview(&mut self, path: std::path::PathBuf) {
        if self.audio_preview_cancel.is_some() {
            return;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        self.audio_preview_cancel = Some(cancel.clone());
        let project = self.project.clone();
        let frame = self.frame;
        let range = self.project.work_range().filter(|_| self.looping_range);
        let media = self.media();
        let runtime = self.runtime.clone();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let dir = path
                .parent()
                .unwrap()
                .join(format!(".preview-audio-{}", uuid::Uuid::new_v4()));
            let result = (|| {
                if !path.is_file() {
                    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
                    let (start, end) = range.unwrap_or((0, project.end()));
                    reelume_native::render::preview_range_audio(
                        &runtime, &project, &media, start, end, &dir, &cancel,
                    )?;
                    if cancel.load(Ordering::Relaxed) {
                        return Err("已取消播放".into());
                    }
                    std::fs::rename(dir.join("audio.wav"), &path).map_err(|e| e.to_string())?;
                }
                let audio = if let Some((start, end)) = range {
                    reelume_native::playback::PreparedAudio::looped(&path, start, end, project.fps)?
                } else {
                    reelume_native::playback::PreparedAudio::open(&path, frame, project.fps)?
                };
                Ok((path, audio))
            })();
            let _ = std::fs::remove_dir_all(dir);
            let _ = tx.send(Event::AudioPreviewDone(cancel, result));
        });
    }
    pub(crate) fn begin_prepared_audio(
        &mut self,
        path: std::path::PathBuf,
        prepared: reelume_native::playback::PreparedAudio,
    ) {
        match reelume_native::playback::TimelineAudio::from_prepared(prepared) {
            Ok(audio) => {
                audio.set_volume(if self.preview_muted { 0.0 } else { 1.0 });
                audio.play();
                self.timeline_audio = Some(audio);
                self.play_requested = false;
                self.playing = true;
                self.playback = None;
                self.playback_slow = false;
                // Only retire this project's obsolete audio versions after accepting the new source.
                let prefixes = [
                    format!("audio-v1-{}-", self.project.id),
                    format!(
                        "{}-{}-",
                        if self.looping_range {
                            "audio-loop"
                        } else {
                            "audio-v2"
                        },
                        self.project.id
                    ),
                ];
                if let Ok(entries) = std::fs::read_dir(path.parent().unwrap()) {
                    for entry in entries.flatten() {
                        let old = entry.path();
                        if old != path
                            && old.file_name().is_some_and(|n| {
                                prefixes
                                    .iter()
                                    .any(|prefix| n.to_string_lossy().starts_with(prefix))
                            })
                            && old.extension().is_some_and(|s| s == "wav")
                        {
                            let _ = std::fs::remove_file(old);
                        }
                    }
                }
            }
            Err(e) => {
                self.stop_playback();
                self.fail(e);
            }
        }
    }
    pub fn start_playback(&mut self) {
        if self.play_requested && self.timeline_audio.is_none() {
            self.stop_playback();
            return;
        }
        if self.home || self.busy || self.project.end() == 0 || self.workspace.is_none() {
            return;
        }
        let (start, end) = self.playback_bounds();
        if let Err(e) =
            reelume_native::render::validate_export_range(&self.project, &self.media(), start, end)
        {
            self.fail(e);
            return;
        }
        if self.frame >= self.project.end() {
            self.frame = 0;
        }
        if let Some(cancel) = self.composite_cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        self.play_requested = true;
        self.prepare_audio_preview(self.audio_preview_path());
    }
    pub fn playback_tick(&mut self, ctx: &egui::Context) {
        if !self.home
            && !self.busy
            && !self.playing
            && !self.play_requested
            && self.preview_cancel.is_none()
            && self.composite_cancel.is_none()
            && self.workspace.is_some()
            && self.frame < self.project.end()
        {
            let start = self.frame / (PREVIEW_SECONDS * self.project.fps as u64)
                * (PREVIEW_SECONDS * self.project.fps as u64);
            let target = (self.revision, start);
            if self.preview_warmed != Some(target) {
                ctx.request_repaint_after(std::time::Duration::from_millis(500));
            }
            if self.preview_warmed != Some(target)
                && self
                    .composite_target
                    .as_ref()
                    .is_some_and(|(rev, frame, at)| {
                        *rev == self.revision
                            && *frame == self.frame
                            && at.elapsed() > std::time::Duration::from_millis(500)
                    })
            {
                self.preview_warmed = Some(target);
                self.prepare_preview(start);
            }
        }
        if !self.playing {
            if self.timeline_audio.is_some() {
                self.stop_playback();
            }
            if self.play_requested || self.preview_cancel.is_some() {
                ctx.request_repaint_after(std::time::Duration::from_millis(40));
            }
            return;
        }
        let Some(audio) = &self.timeline_audio else {
            return;
        };
        let (frame, finished) = audio.position();
        if frame < self.frame {
            self.playback = None;
        }
        self.frame = frame.min(self.project.end());
        let end = self
            .audition_end
            .unwrap_or(self.project.end())
            .min(self.project.end());
        if finished || frame >= end {
            self.stop_playback();
            self.frame = end;
            return;
        }
        if self.playback_slow {
            if ctx.input(|i| i.viewport().visible().unwrap_or(true)) {
                self.composite_preview(ctx);
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(33));
            return;
        }
        let chunk = PREVIEW_SECONDS * self.project.fps as u64;
        let (lower, upper) = self.playback_bounds();
        let start = lower + frame.saturating_sub(lower) / chunk * chunk;
        if self.playback_base != start {
            self.playback = None;
        }
        if self.playback.is_none() {
            let path = self.preview_path(start);
            if path.is_file() && self.preview_start != Some(start) {
                let (width, height) =
                    reelume_native::render::output_size(&self.project, 360).unwrap();
                match reelume_native::playback::VideoPreview::open(
                    &self.runtime,
                    &path,
                    frame - start,
                    frame,
                    self.project.fps,
                    width,
                    height,
                ) {
                    Ok(video) => {
                        self.playback = Some(video);
                        self.playback_base = start;
                        self.playback_end = (start + chunk).min(upper);
                    }
                    Err(e) => self.status = format!("畫面預覽暫時無法更新：{e}"),
                }
            } else {
                self.prepare_preview(start);
            }
        }
        if let Some(video) = &mut self.playback {
            if let Some(bytes) = video.tick(frame) {
                let data = egui::ColorImage::from_rgb(
                    [video.width as usize, video.height as usize],
                    &bytes,
                );
                if let Some(tex) = &mut self.playback_texture {
                    tex.set(data, Default::default());
                } else {
                    self.playback_texture =
                        Some(ctx.load_texture("playback", data, Default::default()));
                }
            }
            self.prepare_preview(start + chunk);
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(10));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::App;
    use std::time::{Duration, Instant};

    fn wav(path: &std::path::Path, seconds: u32) {
        let mut writer = hound::WavWriter::create(
            path,
            hound::WavSpec {
                channels: 2,
                sample_rate: 8000,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            },
        )
        .unwrap();
        for _ in 0..seconds * 8000 * 2 {
            writer.write_sample(0i16).unwrap();
        }
        writer.finalize().unwrap();
    }

    #[test]
    #[ignore = "requires FFmpeg and system audio output"]
    fn range_playback_repeats_without_leaving_the_selected_frames() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut app = Reelume::with_workspace(&ctx, dir.path().into(), false);
        let mut project = app.project.clone();
        project.clips.push(reelume_native::editing::new_clip(
            "shape",
            "main",
            0,
            60,
            "循環測試",
        ));
        project
            .extra
            .insert("workRange".into(), serde_json::json!([9, 21]));
        app.activate(project);
        app.frame = 9;
        app.preview_muted = true;
        app.looping_range = true;
        app.start_playback();
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut wraps = 0;
        let mut last = app.frame;
        while wraps < 3 && Instant::now() < deadline {
            app.poll(&ctx);
            app.playback_tick(&ctx);
            assert!(!app.error, "{}", app.status);
            assert!((9..21).contains(&app.frame));
            if app.frame < last {
                wraps += 1;
            }
            last = app.frame;
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(wraps, 3, "{}", app.status);
        assert!(app.playing && app.looping_range);
        app.stop_playback();
        assert!(!app.playing && !app.looping_range);
    }
    #[test]
    fn returning_home_cancels_pending_audio_and_ignores_late_completion() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut app = Reelume::with_workspace(&ctx, dir.path().into(), false);
        app.home = false;
        app.play_requested = true;
        let token = Arc::new(AtomicBool::new(false));
        app.audio_preview_cancel = Some(token.clone());
        let path = dir.path().join("pending.wav");
        wav(&path, 1);
        let prepared = reelume_native::playback::PreparedAudio::open(&path, 0, 30).unwrap();
        app.leave_editor();
        assert!(token.load(Ordering::Relaxed));
        app.tx
            .send(Event::AudioPreviewDone(token, Ok((path, prepared))))
            .unwrap();
        app.poll(&ctx);
        app.start_playback();
        assert!(app.home);
        assert!(!app.playing && !app.play_requested && !app.error);
        assert!(app.timeline_audio.is_none() && app.audio_preview_cancel.is_none());
    }

    #[test]
    fn late_video_uses_completed_single_frames_without_cancelling_them_each_tick() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut app = Reelume::with_workspace(&ctx, dir.path().into(), false);
        app.home = false;
        app.project.clips.push(reelume_native::editing::new_clip(
            "shape", "main", 0, 600, "預覽",
        ));
        app.playing = true;
        app.frame = 90;
        app.preview_start = Some(0);
        let video = Arc::new(AtomicBool::new(false));
        app.preview_cancel = Some(video.clone());
        app.tx
            .send(Event::PreviewDone(video, Ok(dir.path().join("late.mp4"))))
            .unwrap();
        app.poll(&ctx);
        assert!(app.playback_slow);
        let token = Arc::new(AtomicBool::new(false));
        app.composite_cancel = Some(token.clone());
        let key = format!("composite:{}:90", app.revision);
        app.frame = 100;
        app.composite_preview(&ctx);
        assert!(
            !token.load(Ordering::Relaxed),
            "moving clock must not cancel the in-flight frame"
        );
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::RgbImage::from_pixel(2, 2, image::Rgb([255, 0, 0]))
            .write_to(&mut bytes, image::ImageFormat::Png)
            .unwrap();
        app.tx
            .send(Event::CompositeDone(
                token.clone(),
                key.clone(),
                Ok(bytes.into_inner()),
            ))
            .unwrap();
        app.poll(&ctx);
        assert!(
            app.playback_texture.is_some(),
            "finished image must reach the preview even after the clock has advanced"
        );
        assert!(app.textures.contains_key(&key));
        app.composite_cancel = Some(token.clone());
        app.stop_playback();
        assert!(token.load(Ordering::Relaxed));
        app.tx
            .send(Event::CompositeDone(token, key, Ok(vec![])))
            .unwrap();
        app.poll(&ctx);
        assert!(app.playback_texture.is_none());
    }

    #[test]
    fn audio_cache_tracks_sound_changes_but_reuses_visual_edits() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut app = Reelume::with_workspace(&ctx, dir.path().into(), false);
        let path = dir.path().join("source.wav");
        wav(&path, 6);
        let id = uuid::Uuid::new_v4();
        app.workspace.as_mut().unwrap().media.push(serde_json::from_value(serde_json::json!({
            "id": id, "name": "聲音", "kind": "audio", "path": path, "hasAudio": true, "duration": 6.0
        })).unwrap());
        let mut clip = reelume_native::editing::new_clip("audio", "music", 0, 180, "聲音");
        clip.media_id = Some(id);
        app.project.clips.push(clip);
        let original = app.audio_preview_path();
        app.project.name = "更改專案名稱".into();
        app.project
            .extra
            .insert("background".into(), serde_json::json!("#ffffff"));
        app.project.clips[0].name = "更改片段名稱".into();
        app.project.clips.push(reelume_native::editing::new_clip(
            "text", "text", 0, 60, "字幕",
        ));
        assert_eq!(app.audio_preview_path(), original);
        let visual = app.project.clone();
        for (key, value) in [
            ("audioFadeIn", serde_json::json!(15)),
            ("audioFadeOut", serde_json::json!(15)),
            ("denoise", serde_json::json!(true)),
            ("loudness", serde_json::json!({"gainDb": -3.0})),
        ] {
            app.project = visual.clone();
            app.project.clips[0].extra.insert(key.into(), value);
            assert_ne!(
                app.audio_preview_path(),
                original,
                "{key} must invalidate sound"
            );
        }
        app.project = visual.clone();
        app.project.clips[0].source_in = 1.0;
        assert_ne!(app.audio_preview_path(), original);
        app.project = visual.clone();
        app.project.clips[0].volume = 0.5;
        assert_ne!(app.audio_preview_path(), original);
        app.project = visual.clone();
        app.project
            .tracks
            .iter_mut()
            .find(|t| t.id == "music")
            .unwrap()
            .muted = true;
        assert_ne!(app.audio_preview_path(), original);
        app.project = visual;
        app.project.clips[1].duration = 300;
        assert_ne!(
            app.audio_preview_path(),
            original,
            "silent tail length must match the timeline"
        );
    }

    #[test]
    fn hidden_logic_processes_preview_results_and_requests_another_tick() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut app = Reelume::with_workspace(&ctx, dir.path().into(), false);
        let mut frame = eframe::Frame::_new_kittest();
        app.preview_cancel = Some(Arc::new(AtomicBool::new(false)));
        app.tx.send(Event::PreviewProgress(0.75)).unwrap();
        let mut input = egui::RawInput::default();
        input
            .viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .occluded = Some(true);
        let _ = ctx.run_logic(&input, |ctx| app.logic(ctx, &mut frame));
        assert_eq!(app.preview_progress, 0.75);
        assert!(ctx.has_requested_repaint());
        assert!(!app.playing);
    }

    #[test]
    #[ignore = "requires FFmpeg and system audio output"]
    fn slow_preview_refreshes_real_frames_while_audio_advances() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut app = Reelume::with_workspace(&ctx, dir.path().into(), false);
        let mut project = app.project.clone();
        project.clips.push(reelume_native::editing::new_clip(
            "text",
            "text",
            0,
            360,
            "持續更新預覽",
        ));
        app.activate(project);
        let path = app.audio_preview_path();
        wav(&path, 12);
        app.preview_muted = true;
        app.start_playback();
        let deadline = Instant::now() + Duration::from_secs(10);
        while !app.playing && Instant::now() < deadline {
            app.poll(&ctx);
            assert!(!app.error, "{}", app.status);
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(app.playing);
        app.playback_slow = true;
        let mut frame = eframe::Frame::_new_kittest();
        let mut images = std::collections::HashSet::new();
        while Instant::now() < deadline && (images.len() < 2 || app.frame < 90) {
            let _ = ctx.run_logic(&egui::RawInput::default(), |ctx| app.logic(ctx, &mut frame));
            if let Some(texture) = &app.playback_texture {
                images.insert(texture.id());
            }
            assert!(!app.error, "{}", app.status);
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(
            images.len() >= 2,
            "actual fallback frames did not update: {}",
            app.status
        );
        assert!(app.playing && app.frame >= 90 && app.timeline_audio.is_some());
        app.stop_playback();
    }

    #[test]
    #[ignore = "requires FFmpeg and system audio output"]
    fn hidden_playback_continues_without_ui_or_ready_video() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut app = Reelume::with_workspace(&ctx, dir.path().into(), false);
        let mut project = app.project.clone();
        project.fps = 30;
        project.clips.push(reelume_native::editing::new_clip(
            "shape",
            "main",
            0,
            180,
            "背景播放",
        ));
        app.activate(project);
        app.preview_muted = true;
        let obsolete = dir
            .path()
            .join(format!("cache/audio-v1-{}-obsolete.wav", app.project.id));
        let other_project = dir.path().join("cache/audio-v1-other-project.wav");
        std::fs::write(&obsolete, b"obsolete cache").unwrap();
        std::fs::write(&other_project, b"keep other project").unwrap();
        reelume_native::render::preview_audio_mix(
            &app.runtime,
            &app.project,
            &[],
            dir.path(),
            &AtomicBool::new(false),
        )
        .unwrap();
        std::fs::rename(dir.path().join("audio.wav"), app.audio_preview_path()).unwrap();
        // Simulate video rendering that cannot complete while another app uses the CPU.
        app.preview_cancel = Some(Arc::new(AtomicBool::new(false)));
        app.preview_start = Some(0);
        app.start_playback();
        for _ in 0..100 {
            app.poll(&ctx);
            if app.playing || app.error {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(app.playing, "{}", app.status);
        assert!(!obsolete.exists());
        assert!(other_project.exists());
        let mut frame = eframe::Frame::_new_kittest();
        let mut input = egui::RawInput::default();
        let viewport = input.viewports.get_mut(&egui::ViewportId::ROOT).unwrap();
        viewport.focused = Some(false);
        viewport.occluded = Some(true);
        viewport.minimized = Some(true);
        let deadline = Instant::now() + Duration::from_secs(9);
        let mut live_edit_done = false;
        while app.frame < 150 && Instant::now() < deadline {
            let _ = ctx.run_logic(&input, |ctx| app.logic(ctx, &mut frame));
            assert!(!app.error, "{}", app.status);
            if app.frame >= 30 && !live_edit_done {
                assert!(app.playback_activity.is_some());
                app.edit_live_text(|p| {
                    p.clips[0].name = "播放中更新".into();
                    Ok(())
                });
                assert!(app.timeline_audio.is_some() && app.playback_activity.is_some());
                assert!(app.playing);
                live_edit_done = true;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        assert!(
            app.playing && app.frame >= 150,
            "background playback stalled at {}",
            app.frame
        );
        assert!(app.timeline_audio.is_some());
        assert!(live_edit_done);
        assert!(app.playback.is_none());
        while app.playing && Instant::now() < deadline {
            let _ = ctx.run_logic(&input, |ctx| app.logic(ctx, &mut frame));
            std::thread::sleep(Duration::from_millis(100));
        }
        assert!(!app.playing);
        assert_eq!(app.frame, 180);
        assert!(app.playback.is_none());
        app.frame = 90;
        app.start_playback();
        for _ in 0..100 {
            app.poll(&ctx);
            if app.playing || app.error {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        std::thread::sleep(Duration::from_millis(350));
        let _ = ctx.run_logic(&input, |ctx| app.logic(ctx, &mut frame));
        assert!(
            (96..120).contains(&app.frame),
            "resume must start at selected frame: {}",
            app.frame
        );
        app.stop_playback();
        assert!(app.timeline_audio.is_none() && app.playback_activity.is_none());
        assert!(!app.playing && !app.play_requested);
    }
}
