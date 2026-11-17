use crate::{project::Result, storage::MediaRecord};
use cpal::{
    FromSample, Sample, SampleFormat, SizedSample,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, SyncSender},
    },
    thread::JoinHandle,
    time::Instant,
};
use uuid::Uuid;

#[derive(Default)]
struct Failure {
    failed: AtomicBool,
    message: Mutex<Option<String>>,
}
impl Failure {
    fn set(&self, message: String) {
        if !self.failed.swap(true, Ordering::Relaxed) {
            if let Ok(mut value) = self.message.try_lock() {
                *value = Some(message);
            }
        }
    }
    fn get(&self) -> Option<String> {
        self.failed.load(Ordering::Relaxed).then(|| {
            self.message
                .lock()
                .ok()
                .and_then(|v| v.clone())
                .unwrap_or("錄音裝置已中斷".into())
        })
    }
}

/// Capture uses the device's native sample rate; no FFmpeg process or resampling is needed.
pub struct Recording {
    stream: Option<cpal::Stream>,
    writer: Option<JoinHandle<Result<u64>>>,
    error: Arc<Failure>,
    path: PathBuf,
    pub started: Instant,
    keep: bool,
}

pub fn mono_pcm<T: Sample>(data: &[T], channels: usize) -> Result<Vec<i16>>
where
    f32: FromSample<T>,
{
    if channels == 0 || data.len() % channels != 0 {
        return Err("錄音聲道資料不完整".into());
    }
    data.chunks_exact(channels)
        .map(|frame| {
            let mut sum = 0.0f64;
            for &value in frame {
                let value = f32::from_sample(value);
                if !value.is_finite() {
                    return Err("錄音裝置傳回無效取樣值".into());
                }
                sum += value as f64;
            }
            Ok(((sum / channels as f64).clamp(-1.0, 1.0) * 32768.0)
                .round()
                .clamp(-32768.0, 32767.0) as i16)
        })
        .collect()
}

fn input<T: SizedSample>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    tx: SyncSender<Vec<i16>>,
    failure: Arc<Failure>,
) -> Result<cpal::Stream>
where
    f32: FromSample<T>,
{
    let channels = config.channels as usize;
    let callback_failure = failure.clone();
    device
        .build_input_stream(
            config,
            move |data: &[T], _| {
                if callback_failure.failed.load(Ordering::Relaxed) {
                    return;
                }
                match mono_pcm(data, channels) {
                    Ok(samples) => {
                        if let Err(e) = tx.try_send(samples) {
                            callback_failure
                                .set(format!("錄音無法及時寫入，已停止以避免遺失聲音：{e}"));
                        }
                    }
                    Err(e) => callback_failure.set(e),
                }
            },
            move |e| failure.set(format!("錄音裝置錯誤：{e}")),
            None,
        )
        .map_err(|e| format!("無法開啟麥克風，請確認系統權限：{e}"))
}

fn write_samples(
    mut wav: hound::WavWriter<std::io::BufWriter<fs::File>>,
    rx: mpsc::Receiver<Vec<i16>>,
) -> Result<u64> {
    let mut count = 0u64;
    for block in rx {
        if count + block.len() as u64 > (u32::MAX as u64 - 36) / 2 {
            return Err("錄音已超過 WAV 檔案容量上限".into());
        }
        for value in &block {
            wav.write_sample(*value).map_err(|e| e.to_string())?;
        }
        count += block.len() as u64;
    }
    wav.finalize().map_err(|e| e.to_string())?;
    if count == 0 {
        return Err("沒有錄到聲音，請確認麥克風權限".into());
    }
    Ok(count)
}

impl Recording {
    pub fn start(root: &Path) -> Result<Self> {
        let device = cpal::default_host()
            .default_input_device()
            .ok_or("找不到麥克風")?;
        let supported = device
            .default_input_config()
            .map_err(|e| format!("無法讀取麥克風設定：{e}"))?;
        let format = supported.sample_format();
        let config: cpal::StreamConfig = supported.into();
        let path = root
            .join("media")
            .join(format!("{}-recording.wav", Uuid::new_v4()));
        let wav = hound::WavWriter::create(
            &path,
            hound::WavSpec {
                channels: 1,
                sample_rate: config.sample_rate,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            },
        )
        .map_err(|e| e.to_string())?;
        let (tx, rx) = mpsc::sync_channel(32);
        let error = Arc::new(Failure::default());
        let worker_error = error.clone();
        let writer = std::thread::spawn(move || {
            let result = write_samples(wav, rx);
            if let Err(e) = &result {
                worker_error.set(e.clone());
            }
            result
        });
        let mut recording = Self {
            stream: None,
            writer: Some(writer),
            error: error.clone(),
            path,
            started: Instant::now(),
            keep: false,
        };
        let stream = match format {
            SampleFormat::F32 => input::<f32>(&device, config, tx, error),
            SampleFormat::F64 => input::<f64>(&device, config, tx, error),
            SampleFormat::I8 => input::<i8>(&device, config, tx, error),
            SampleFormat::I16 => input::<i16>(&device, config, tx, error),
            SampleFormat::I24 => input::<cpal::I24>(&device, config, tx, error),
            SampleFormat::I32 => input::<i32>(&device, config, tx, error),
            SampleFormat::I64 => input::<i64>(&device, config, tx, error),
            SampleFormat::U8 => input::<u8>(&device, config, tx, error),
            SampleFormat::U16 => input::<u16>(&device, config, tx, error),
            SampleFormat::U24 => input::<cpal::U24>(&device, config, tx, error),
            SampleFormat::U32 => input::<u32>(&device, config, tx, error),
            SampleFormat::U64 => input::<u64>(&device, config, tx, error),
            _ => {
                drop(tx);
                Err("麥克風使用尚未支援的取樣格式".into())
            }
        }?;
        stream.play().map_err(|e| format!("無法開始錄音：{e}"))?;
        recording.stream = Some(stream);
        Ok(recording)
    }
    pub fn failure(&mut self) -> Option<String> {
        self.error.get()
    }
    pub fn finish(mut self) -> Result<MediaRecord> {
        self.stream.take();
        self.writer
            .take()
            .unwrap()
            .join()
            .map_err(|_| "錄音寫入工作中斷")??;
        if let Some(error) = self.error.get() {
            return Err(error);
        }
        fs::File::open(&self.path)
            .and_then(|f| f.sync_all())
            .map_err(|e| e.to_string())?;
        let mut media = crate::native_audio::probe(&self.path)?;
        media.owned = true;
        media.name = "旁白錄音.wav".into();
        self.keep = true;
        Ok(media)
    }
}
impl Drop for Recording {
    fn drop(&mut self) {
        self.stream.take();
        if let Some(writer) = self.writer.take() {
            let _ = writer.join();
        }
        if !self.keep {
            let _ = fs::remove_file(&self.path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn synthetic(path: PathBuf) -> Recording {
        let wav = hound::WavWriter::create(
            &path,
            hound::WavSpec {
                channels: 1,
                sample_rate: 48000,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            },
        )
        .unwrap();
        let (tx, rx) = mpsc::sync_channel(1);
        tx.send(vec![1000; 48000]).unwrap();
        drop(tx);
        Recording {
            stream: None,
            writer: Some(std::thread::spawn(move || write_samples(wav, rx))),
            error: Arc::new(Failure::default()),
            path,
            started: Instant::now(),
            keep: false,
        }
    }
    #[test]
    fn finish_keeps_valid_recording_and_cancel_or_error_cleans_only_its_file() {
        let dir = tempfile::tempdir().unwrap();
        let success = dir.path().join("saved.wav");
        let media = synthetic(success.clone()).finish().unwrap();
        assert!(media.owned && success.is_file());
        assert_eq!(media.duration, 1.0);
        let canceled = dir.path().join("canceled.wav");
        drop(synthetic(canceled.clone()));
        assert!(!canceled.exists());
        let failed = dir.path().join("failed.wav");
        let recording = synthetic(failed.clone());
        recording.error.set("模擬裝置中斷".into());
        assert!(recording.finish().unwrap_err().contains("裝置中斷"));
        assert!(!failed.exists());
        assert!(success.is_file());
    }
    #[test]
    fn captured_blocks_form_a_valid_wav_without_media_executables() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("recording.wav");
        let writer = hound::WavWriter::create(
            &path,
            hound::WavSpec {
                channels: 1,
                sample_rate: 48000,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            },
        )
        .unwrap();
        let (tx, rx) = mpsc::sync_channel(2);
        tx.send(mono_pcm(&[0.5f32, -0.5].repeat(24000), 2).unwrap())
            .unwrap();
        tx.send(mono_pcm(&[1.0f32, 1.0].repeat(24000), 2).unwrap())
            .unwrap();
        drop(tx);
        assert_eq!(write_samples(writer, rx).unwrap(), 48000);
        let record = crate::native_audio::probe(&path).unwrap();
        assert_eq!(record.duration, 1.0);
        let decoded: Vec<_> = hound::WavReader::open(path)
            .unwrap()
            .samples::<i16>()
            .map(|v| v.unwrap())
            .collect();
        assert!(decoded[..24000].iter().all(|v| *v == 0));
        assert!(decoded[24000..].iter().all(|v| *v == i16::MAX));
        assert!(mono_pcm(&[f32::NAN], 1).is_err());
        assert!(mono_pcm(&[0.0f32], 2).is_err());
        assert_eq!(
            mono_pcm(&[0u16, u16::MAX], 1).unwrap(),
            [i16::MIN, i16::MAX]
        );
    }
}
