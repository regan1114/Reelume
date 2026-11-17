//! Rust audio decoding and bounded-memory waveform generation.
use crate::{
    project::{Extra, Result},
    storage::MediaRecord,
};
use rodio::Source;
use std::{
    fs::File,
    io::{BufReader, Cursor},
    path::Path,
};
use uuid::Uuid;

struct Biquad {
    b: [f64; 3],
    a: [f64; 2],
    z: [f64; 2],
}
impl Biquad {
    fn butterworth(rate: f64, frequency: f64, highpass: bool) -> Self {
        let angle = std::f64::consts::TAU * frequency / rate;
        let cosine = angle.cos();
        let alpha = angle.sin() / std::f64::consts::SQRT_2;
        let a0 = 1.0 + alpha;
        let b = if highpass {
            [(1.0 + cosine) / 2.0, -(1.0 + cosine), (1.0 + cosine) / 2.0]
        } else {
            [(1.0 - cosine) / 2.0, 1.0 - cosine, (1.0 - cosine) / 2.0]
        };
        Self {
            b: b.map(|v| v / a0),
            a: [-2.0 * cosine / a0, (1.0 - alpha) / a0],
            z: [0.0; 2],
        }
    }
    fn sample(&mut self, value: f64) -> f64 {
        let out = self.b[0] * value + self.z[0];
        self.z[0] = self.b[1] * value - self.a[0] * out + self.z[1];
        self.z[1] = self.b[2] * value - self.a[1] * out;
        out
    }
}

/// Match the original lyrics speech-focus band (100–6500 Hz) using Rust DSP.
pub fn focus_vocals(path: &Path, cancel: &std::sync::atomic::AtomicBool) -> Result<()> {
    let mut reader = hound::WavReader::open(path).map_err(|e| e.to_string())?;
    let spec = reader.spec();
    if spec.channels != 1
        || spec.sample_rate != 16000
        || spec.bits_per_sample != 16
        || spec.sample_format != hound::SampleFormat::Int
    {
        return Err("人聲頻段強化需要 16 kHz 單聲道 PCM 音訊".into());
    }
    let temporary = path.with_extension(format!("{}.wav", Uuid::new_v4()));
    let result = (|| {
        let mut writer = hound::WavWriter::create(&temporary, spec).map_err(|e| e.to_string())?;
        let mut high = Biquad::butterworth(16000.0, 100.0, true);
        let mut low = Biquad::butterworth(16000.0, 6500.0, false);
        for (i, sample) in reader.samples::<i16>().enumerate() {
            if i % 4096 == 0 && cancel.load(std::sync::atomic::Ordering::Relaxed) {
                return Err("工作已取消".into());
            }
            let value =
                low.sample(high.sample(sample.map_err(|e| e.to_string())? as f64 / 32768.0));
            writer
                .write_sample((value * 32768.0).round().clamp(-32768.0, 32767.0) as i16)
                .map_err(|e| e.to_string())?;
        }
        writer.finalize().map_err(|e| e.to_string())?;
        if cancel.load(std::sync::atomic::Ordering::Relaxed) {
            return Err("工作已取消".into());
        }
        drop(reader);
        std::fs::rename(&temporary, path).map_err(|e| e.to_string())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(temporary);
    }
    result
}

fn decoder(path: &Path) -> Result<rodio::Decoder<BufReader<File>>> {
    rodio::Decoder::try_from(File::open(path).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())
}

pub fn probe(path: &Path) -> Result<MediaRecord> {
    let source = decoder(path)?;
    let duration = source
        .total_duration()
        .ok_or("音訊沒有可確認的時長")?
        .as_secs_f64();
    if !duration.is_finite() || duration <= 0.0 || duration > 86400.0 {
        return Err("素材長度無效或超過 24 小時".into());
    }
    Ok(MediaRecord {
        id: Uuid::new_v4(),
        name: path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned(),
        kind: "audio".into(),
        path: path.into(),
        has_audio: true,
        width: 0,
        height: 0,
        duration,
        size: std::fs::metadata(path).map_err(|e| e.to_string())?.len(),
        owned: false,
        extra: Extra::new(),
    })
}

pub fn waveform(media: &MediaRecord) -> Result<Vec<u8>> {
    use symphonia::core::{
        audio::SampleBuffer, errors::Error, formats::FormatOptions, io::MediaSourceStream,
        probe::Hint,
    };
    let input = MediaSourceStream::new(
        Box::new(File::open(&media.path).map_err(|e| e.to_string())?),
        Default::default(),
    );
    let mut format = symphonia::default::get_probe()
        .format(
            &Hint::new(),
            input,
            &FormatOptions {
                enable_gapless: true,
                ..Default::default()
            },
            &Default::default(),
        )
        .map_err(|e| e.to_string())?
        .format;
    let track = format
        .tracks()
        .iter()
        .find(|t| t.codec_params.codec != symphonia::core::codecs::CODEC_TYPE_NULL)
        .ok_or("找不到可解碼的聲音串流")?;
    let track_id = track.id;
    let params = track.codec_params.clone();
    let mut channels = 0usize;
    let mut rate = 0.0;
    let duration = params
        .n_frames
        .zip(params.time_base)
        .map(|(frames, base)| {
            let time = base.calc_time(frames);
            time.seconds as f64 + time.frac
        })
        .unwrap_or(media.duration);
    if !duration.is_finite() || duration <= 0.0 || duration > 86400.0 {
        return Err("波形音訊長度無效".into());
    }
    let mut decoder = symphonia::default::get_codecs()
        .make(&params, &Default::default())
        .map_err(|e| e.to_string())?;
    let mut expected = 0u64;
    let mut squares = [0.0f64; 2048];
    let mut counts = [0u64; 2048];
    let mut frames = 0u64;
    let mut column = 0usize;
    let mut column_end = 0u64;
    let mut maximum_frames = 0u64;
    let mut buffer: Option<SampleBuffer<f32>> = None;
    loop {
        let packet = match format.next_packet() {
            Ok(packet) => packet,
            Err(Error::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(e) => return Err(e.to_string()),
        };
        if packet.track_id() != track_id {
            continue;
        }
        let decoded = decoder.decode(&packet).map_err(|e| e.to_string())?;
        let spec = *decoded.spec();
        if buffer.is_none() {
            channels = spec.channels.count();
            rate = spec.rate as f64;
            if channels == 0 || rate == 0.0 {
                return Err("無效音訊格式".into());
            }
            expected = (duration * rate).round().max(1.0) as u64;
            column_end = expected.div_ceil(2048);
            maximum_frames = (rate * 86400.0) as u64;
        }
        if spec.rate as f64 != rate || spec.channels.count() != channels {
            return Err("音訊格式在串流中變更".into());
        }
        if buffer
            .as_ref()
            .is_none_or(|b| b.capacity() < decoded.capacity() * channels)
        {
            buffer = Some(SampleBuffer::new(decoded.capacity() as u64, spec));
        }
        let buffer = buffer.as_mut().unwrap();
        buffer.copy_interleaved_ref(decoded);
        for frame in buffer.samples().chunks_exact(channels) {
            let mut mono = 0.0;
            for &sample in frame {
                if !sample.is_finite() {
                    return Err("音訊含有無效取樣值".into());
                }
                mono += sample as f64;
            }
            mono /= channels as f64;
            while column < 2047 && frames >= column_end {
                column += 1;
                column_end = (expected * (column as u64 + 1)).div_ceil(2048);
            }
            squares[column] += mono * mono;
            counts[column] += 1;
            frames += 1;
        }
        if frames > maximum_frames {
            return Err("音訊超過 24 小時".into());
        }
    }
    finish_waveform(&squares, &counts, frames, expected, rate)
}

fn finish_waveform(
    squares: &[f64; 2048],
    counts: &[u64; 2048],
    frames: u64,
    expected: u64,
    rate: f64,
) -> Result<Vec<u8>> {
    // Detect truncated decoding; callers may retry an unsupported format with the compatibility engine.
    if frames == 0 || frames.abs_diff(expected) as f64 > (rate * 0.25).max(expected as f64 * 0.03) {
        return Err("音訊解碼長度與來源不符".into());
    }
    let mut image = image::RgbaImage::new(2048, 64);
    for x in 0..2048 {
        if counts[x] == 0 {
            continue;
        }
        let rms = (squares[x] / counts[x] as f64).sqrt();
        let height = (rms.sqrt().clamp(0.0, 1.0) * 31.0).round() as u32;
        if height == 0 {
            continue;
        }
        for y in (32 - height)..(32 + height) {
            image.put_pixel(x as u32, y, image::Rgba([153, 153, 153, 255]));
        }
    }
    let mut bytes = Cursor::new(Vec::new());
    image
        .write_to(&mut bytes, image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    Ok(bytes.into_inner())
}
