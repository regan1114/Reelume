use crate::{media::Runtime, project::Result};
use std::{
    io::Read,
    path::Path,
    process::{Child, Command, Stdio},
    sync::{
        Arc, Mutex,
        mpsc::{self, Receiver},
    },
    time::Duration,
};

struct Video {
    process: Arc<Mutex<Child>>,
    frames: Receiver<(u64, Vec<u8>)>,
    next: Option<(u64, Vec<u8>)>,
    disconnected: bool,
}
impl Video {
    fn open(
        rt: &Runtime,
        path: &Path,
        seek: u64,
        offset: u64,
        fps: u32,
        width: u32,
        height: u32,
    ) -> Result<Self> {
        let mut child = Command::new(&rt.ffmpeg)
            .args([
                "-hide_banner",
                "-nostdin",
                "-loglevel",
                "error",
                "-ss",
                &format!("{:.8}", seek as f64 / fps as f64),
                "-i",
            ])
            .arg(path)
            .args([
                "-an",
                "-vf",
                &format!("fps={fps}"),
                "-f",
                "rawvideo",
                "-pix_fmt",
                "rgb24",
                "pipe:1",
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| e.to_string())?;
        let mut stdout = child.stdout.take().unwrap();
        let process = Arc::new(Mutex::new(child));
        let worker = process.clone();
        let (tx, rx) = mpsc::sync_channel(8);
        std::thread::spawn(move || {
            let mut index = offset;
            loop {
                let mut bytes = vec![0; width as usize * height as usize * 3];
                if stdout.read_exact(&mut bytes).is_err() || tx.send((index, bytes)).is_err() {
                    break;
                }
                index += 1;
            }
            if let Ok(mut p) = worker.lock() {
                let _ = p.kill();
                let _ = p.wait();
            }
        });
        Ok(Self {
            process,
            frames: rx,
            next: None,
            disconnected: false,
        })
    }
    fn tick(&mut self, frame: u64) -> Option<Vec<u8>> {
        let mut latest = None;
        loop {
            if self.next.is_none() {
                match self.frames.try_recv() {
                    Ok(frame) => self.next = Some(frame),
                    Err(mpsc::TryRecvError::Disconnected) => self.disconnected = true,
                    Err(mpsc::TryRecvError::Empty) => (),
                }
            }
            if !self.next.as_ref().is_some_and(|(f, _)| *f <= frame) {
                break;
            }
            latest = self.next.take().map(|(_, bytes)| bytes);
        }
        latest
    }
}
impl Drop for Video {
    fn drop(&mut self) {
        if let Ok(mut p) = self.process.lock() {
            let _ = p.kill();
        }
    }
}

// Decode outside the audio callback, and discard AAC tail padding at segment boundaries.
fn audio(path: &Path, start: u64, end: u64, fps: u32) -> Result<rodio::buffer::SamplesBuffer> {
    if fps == 0 || start >= end || end - start > 60 * fps as u64 {
        return Err("無效預覽音訊範圍".into());
    }
    let source = rodio::Decoder::try_from(std::fs::File::open(path).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    let channels = std::num::NonZeroU16::new(2).unwrap();
    let rate = std::num::NonZeroU32::new(48000).unwrap();
    let source = rodio::source::UniformSourceIterator::new(source, channels, rate);
    let first = (start * 48000 / fps as u64) as usize * 2;
    let count = ((end * 48000 / fps as u64) as usize * 2) - first;
    let mut samples: Vec<f32> = source.skip(first).take(count).collect();
    samples.resize(count, 0.0);
    Ok(rodio::buffer::SamplesBuffer::new(channels, rate, samples))
}

pub struct Session {
    player: rodio::Player,
    _device: rodio::MixerDeviceSink,
    audio: Arc<rodio::queue::SourcesQueueInput>,
    video: Video,
    pending: Option<(u64, Video)>,
    started: bool,
    pub failure: Option<String>,
    opened: std::time::Instant,
    start: u64,
    end: u64,
    fps: u32,
    pub width: u32,
    pub height: u32,
}
impl Session {
    pub fn open(
        rt: &Runtime,
        path: &Path,
        start: u64,
        end: u64,
        fps: u32,
        width: u32,
        height: u32,
    ) -> Result<Self> {
        let source = audio(path, start, end, fps)?;
        let video = Video::open(rt, path, start, start, fps, width, height)?;
        let device = rodio::DeviceSinkBuilder::open_default_sink()
            .map_err(|e| format!("無法開啟聲音輸出：{e}"))?;
        let player = rodio::Player::connect_new(device.mixer());
        player.pause();
        let (audio, output) = rodio::queue::queue(false);
        audio.append(source);
        // One source keeps the audio clock continuous across queued segments.
        player.append(output);
        Ok(Self {
            player,
            _device: device,
            audio,
            video,
            pending: None,
            started: false,
            failure: None,
            opened: std::time::Instant::now(),
            start,
            end,
            fps,
            width,
            height,
        })
    }
    pub fn can_queue(&self) -> bool {
        self.pending.is_none() && !self.player.empty()
    }
    pub fn queue_next(&mut self, rt: &Runtime, path: &Path, frames: u64) -> Result<bool> {
        if !self.can_queue() {
            return Err("預覽佇列尚未就緒".into());
        }
        let source = audio(path, 0, frames, self.fps)?;
        let video = Video::open(rt, path, 0, self.end, self.fps, self.width, self.height)?;
        if self.player.empty() {
            return Ok(false);
        }
        self.audio.append(source);
        self.pending = Some((self.end, video));
        self.end += frames;
        Ok(true)
    }
    pub fn set_volume(&self, volume: f32) {
        self.player.set_volume(volume.clamp(0.0, 1.0));
    }
    pub fn tick(&mut self) -> (u64, Option<Vec<u8>>, bool) {
        let frame =
            self.start + (self.player.get_pos().as_secs_f64() * self.fps as f64).floor() as u64;
        if self.pending.as_ref().is_some_and(|(at, _)| frame >= *at) {
            self.video = self.pending.take().unwrap().1;
        }
        let latest = self.video.tick(frame);
        if !self.started && latest.is_some() {
            self.started = true;
            self.player.play();
        }
        if !self.started
            && (self.video.disconnected || self.opened.elapsed() > Duration::from_secs(15))
        {
            self.failure = Some("預覽解碼失敗或逾時，請重新建立預覽".into());
        }
        (
            frame,
            latest,
            (self.started && self.player.empty())
                || (!self.started
                    && (self.video.disconnected
                        || self.opened.elapsed() > Duration::from_secs(15))),
        )
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        self.player.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn queued_pcm_has_exact_length_and_no_silence_between_segments() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tone.wav");
        let mut wav = hound::WavWriter::create(
            &path,
            hound::WavSpec {
                channels: 2,
                sample_rate: 48000,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            },
        )
        .unwrap();
        // Include extra codec-style trailing samples; these must not lengthen a segment.
        for _ in 0..(48000 * 2 + 2048) {
            wav.write_sample(8192_i16).unwrap();
        }
        wav.finalize().unwrap();
        let (input, output) = rodio::queue::queue(false);
        input.append(audio(&path, 15, 30, 30).unwrap());
        input.append(audio(&path, 0, 30, 30).unwrap());
        let samples: Vec<_> = output.collect();
        assert_eq!(samples.len(), 144000);
        assert!(samples.iter().all(|v| (*v - 0.25).abs() < 0.001));
        assert!(audio(&path, 0, 1, 0).is_err());
    }

    #[test]
    #[ignore = "requires FFmpeg and system audio output"]
    fn audio_crosses_video_boundary_without_ui_tick_or_device_restart() {
        let rt = Runtime::discover();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("segment.mp4");
        let status = Command::new(&rt.ffmpeg)
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "color=c=red:s=160x90:r=30:d=2",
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
                "-shortest",
            ])
            .arg(&path)
            .status()
            .unwrap();
        assert!(status.success());
        let mut session = Session::open(&rt, &path, 0, 30, 30, 160, 90).unwrap();
        session.set_volume(0.0);
        assert!(session.queue_next(&rt, &path, 30).unwrap());
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while !session.started && std::time::Instant::now() < deadline {
            session.tick();
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(session.started);
        // No UI servicing across the boundary: audio must still reach the next segment.
        std::thread::sleep(Duration::from_millis(1200));
        let (frame, pixels, done) = session.tick();
        assert!((34..55).contains(&frame), "continuous audio clock: {frame}");
        assert!(!done && pixels.is_some());
        assert!(session.can_queue());
        assert!(session.queue_next(&rt, &path, 30).unwrap());
        assert_eq!(session.end, 90);
    }
}

// A streaming timeline source keeps sound and its clock independent of video rendering.
pub struct TimelineAudio {
    player: rodio::Player,
    _device: rodio::MixerDeviceSink,
    loop_frames: Option<u64>,
    start: u64,
    fps: u32,
}
pub struct PreparedAudio {
    source: Box<dyn rodio::Source + Send>,
    loop_frames: Option<u64>,
    start: u64,
    fps: u32,
}
impl PreparedAudio {
    pub fn open(path: &Path, start: u64, fps: u32) -> Result<Self> {
        use rodio::Source;
        if fps == 0 {
            return Err("無效影格率".into());
        }
        let mut source =
            rodio::Decoder::try_from(std::fs::File::open(path).map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?;
        source
            .try_seek(Duration::from_secs_f64(start as f64 / fps as f64))
            .map_err(|e| format!("無法定位音訊：{e}"))?;
        Ok(Self {
            source: Box::new(source),
            start,
            fps,
            loop_frames: None,
        })
    }
    pub fn looped(path: &Path, start: u64, end: u64, fps: u32) -> Result<Self> {
        if start >= end || fps == 0 {
            return Err("無效循環區段".into());
        }
        let file = std::io::BufReader::new(std::fs::File::open(path).map_err(|e| e.to_string())?);
        let source = rodio::Decoder::new_looped(file).map_err(|e| e.to_string())?;
        Ok(Self {
            source: Box::new(source),
            start,
            fps,
            loop_frames: Some(end - start),
        })
    }
}
impl TimelineAudio {
    pub fn open(path: &Path, start: u64, fps: u32) -> Result<Self> {
        Self::from_prepared(PreparedAudio::open(path, start, fps)?)
    }
    pub fn from_prepared(prepared: PreparedAudio) -> Result<Self> {
        let PreparedAudio {
            source,
            start,
            fps,
            loop_frames,
        } = prepared;
        let device = rodio::DeviceSinkBuilder::open_default_sink()
            .map_err(|e| format!("無法開啟聲音輸出：{e}"))?;
        let player = rodio::Player::connect_new(device.mixer());
        player.pause();
        player.append(source);
        Ok(Self {
            player,
            _device: device,
            loop_frames,
            start,
            fps,
        })
    }
    pub fn play(&self) {
        self.player.play();
    }
    pub fn set_volume(&self, value: f32) {
        self.player.set_volume(value);
    }
    pub fn position(&self) -> (u64, bool) {
        let elapsed = (self.player.get_pos().as_secs_f64() * self.fps as f64).floor() as u64;
        (
            self.start + self.loop_frames.map_or(elapsed, |n| elapsed % n),
            self.player.empty(),
        )
    }
}
impl Drop for TimelineAudio {
    fn drop(&mut self) {
        self.player.stop();
    }
}

#[cfg(test)]
mod audio_seek_tests {
    use super::*;
    use std::io::{Seek, SeekFrom, Write};

    #[test]
    fn prepared_loop_repeats_range_audio_at_each_boundary() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("range.wav");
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
        for i in 0..1600 {
            wav.write_sample(if i < 800 { 16384i16 } else { -8192i16 })
                .unwrap();
        }
        wav.finalize().unwrap();
        let mut prepared = PreparedAudio::looped(&path, 45, 46, 30).unwrap();
        assert_eq!(prepared.loop_frames, Some(1));
        for i in 0..4800 {
            let expected = if i % 1600 < 800 { 0.5 } else { -0.25 };
            assert!(
                (prepared.source.next().unwrap() - expected).abs() < 0.001,
                "sample {i}"
            );
        }
    }
    #[test]
    fn prepared_audio_seeks_into_a_long_wav_without_streaming_the_prefix() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("two-hours.wav");
        let rate = 16000u32;
        let seconds = 7200u32;
        let data_len = rate * seconds * 2;
        let mut file = std::fs::File::create(&path).unwrap();
        file.write_all(b"RIFF").unwrap();
        file.write_all(&(data_len + 36).to_le_bytes()).unwrap();
        file.write_all(b"WAVEfmt ").unwrap();
        file.write_all(&16u32.to_le_bytes()).unwrap();
        file.write_all(&1u16.to_le_bytes()).unwrap();
        file.write_all(&1u16.to_le_bytes()).unwrap();
        file.write_all(&rate.to_le_bytes()).unwrap();
        file.write_all(&(rate * 2).to_le_bytes()).unwrap();
        file.write_all(&2u16.to_le_bytes()).unwrap();
        file.write_all(&16u16.to_le_bytes()).unwrap();
        file.write_all(b"data").unwrap();
        file.write_all(&data_len.to_le_bytes()).unwrap();
        // Sparse silence keeps this regression small while seeking past nearly two hours.
        file.set_len(44 + data_len as u64).unwrap();
        file.seek(SeekFrom::Start(44 + (seconds - 1) as u64 * rate as u64 * 2))
            .unwrap();
        for _ in 0..rate {
            file.write_all(&16384i16.to_le_bytes()).unwrap();
        }
        drop(file);
        let before = std::time::Instant::now();
        let mut prepared = PreparedAudio::open(&path, (seconds - 1) as u64 * 30, 30).unwrap();
        assert!((prepared.source.next().unwrap() - 0.5).abs() < 0.001);
        assert!(
            before.elapsed() < Duration::from_secs(2),
            "seeking must not decode two hours of earlier samples"
        );
        assert!(PreparedAudio::open(&path, 0, 0).is_err());
    }
}

pub struct VideoPreview {
    video: Video,
    pub width: u32,
    pub height: u32,
}
impl VideoPreview {
    pub fn open(
        rt: &Runtime,
        path: &Path,
        seek: u64,
        offset: u64,
        fps: u32,
        width: u32,
        height: u32,
    ) -> Result<Self> {
        Ok(Self {
            video: Video::open(rt, path, seek, offset, fps, width, height)?,
            width,
            height,
        })
    }
    pub fn tick(&mut self, frame: u64) -> Option<Vec<u8>> {
        self.video.tick(frame)
    }
}
