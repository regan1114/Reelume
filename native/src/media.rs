use crate::{
    project::{Extra, Result},
    storage::MediaRecord,
};
use image::{ImageDecoder, metadata::Orientation};
use serde_json::Value;
use std::{
    path::{Path, PathBuf},
    process::Command,
};
use uuid::Uuid;
#[derive(Clone)]
pub struct Runtime {
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
}
impl Runtime {
    pub fn discover() -> Self {
        if let Some(root) = std::env::var_os("REELUME_NATIVE_RUNTIME_DIR") {
            let root = PathBuf::from(root);
            return Self {
                ffmpeg: root.join("ffmpeg"),
                ffprobe: root.join("ffprobe"),
            };
        }
        if let Ok(exe) = std::env::current_exe() {
            if let Some(root) = exe.parent().and_then(Path::parent) {
                let root = root.join("Resources/runtime");
                if root.join("ffmpeg").is_file() {
                    return Self {
                        ffmpeg: root.join("ffmpeg"),
                        ffprobe: root.join("ffprobe"),
                    };
                }
            }
        }
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let platform = if cfg!(target_arch = "aarch64") {
            "darwin-arm64"
        } else {
            "darwin-x64"
        };
        let runtime = root.join("resources/runtime").join(platform);
        Self {
            ffmpeg: runtime.join("ffmpeg"),
            ffprobe: runtime.join("ffprobe"),
        }
    }
    pub fn waveform(&self, m: &MediaRecord) -> Result<Vec<u8>> {
        if let Ok(bytes) = crate::native_audio::waveform(m) {
            return Ok(bytes);
        }
        let output = Command::new(&self.ffmpeg)
            .args(["-hide_banner", "-nostdin", "-loglevel", "error", "-i"])
            .arg(&m.path)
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
            .map_err(|e| e.to_string())?;
        if !output.status.success() {
            return Err(String::from_utf8_lossy(&output.stderr)
                .chars()
                .take(1000)
                .collect());
        }
        Ok(output.stdout)
    }
    pub fn probe(&self, path: &Path) -> Result<MediaRecord> {
        let path = std::fs::canonicalize(path).map_err(|e| e.to_string())?;
        let meta = std::fs::metadata(&path).map_err(|e| e.to_string())?;
        if !meta.is_file() {
            return Err("請選擇媒體檔案".into());
        }
        if let Ok(reader) = image::ImageReader::open(&path).and_then(|r| r.with_guessed_format()) {
            if reader.format().is_some() {
                if let Ok(mut decoder) = reader.into_decoder() {
                    let (mut width, mut height) = decoder.dimensions();
                    if matches!(
                        decoder.orientation().unwrap_or(Orientation::NoTransforms),
                        Orientation::Rotate90
                            | Orientation::Rotate270
                            | Orientation::Rotate90FlipH
                            | Orientation::Rotate270FlipH
                    ) {
                        std::mem::swap(&mut width, &mut height);
                    }
                    return Ok(MediaRecord {
                        id: Uuid::new_v4(),
                        name: path
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned(),
                        kind: "image".into(),
                        path,
                        has_audio: false,
                        width,
                        height,
                        duration: 5.0,
                        size: meta.len(),
                        owned: false,
                        extra: Extra::new(),
                    });
                }
            }
        }
        let extension = path
            .extension()
            .unwrap_or_default()
            .to_string_lossy()
            .to_ascii_lowercase();
        // Only inherently audio containers: an MP4/MOV file may also contain video.
        if ["wav", "wave", "mp3", "flac", "aif", "aiff"].contains(&extension.as_str()) {
            if let Ok(record) = crate::native_audio::probe(&path) {
                return Ok(record);
            }
        }
        let output = Command::new(&self.ffprobe)
            .args([
                "-v",
                "error",
                "-show_streams",
                "-show_format",
                "-of",
                "json",
            ])
            .arg(&path)
            .output()
            .map_err(|e| format!("無法啟動媒體引擎：{e}"))?;
        if !output.status.success() {
            return Err(String::from_utf8_lossy(&output.stderr)
                .chars()
                .take(1000)
                .collect());
        }
        let value: Value = serde_json::from_slice(&output.stdout).map_err(|e| e.to_string())?;
        let streams = value["streams"].as_array().ok_or("找不到媒體串流")?;
        let video = streams.iter().find(|s| {
            s["codec_type"] == "video"
                && s["disposition"]["attached_pic"].as_u64().unwrap_or(0) == 0
        });
        let audio = streams.iter().find(|s| s["codec_type"] == "audio");
        if video.is_none() && audio.is_none() {
            return Err("此檔案沒有可用的影像或音訊".into());
        }
        let extension = path
            .extension()
            .unwrap_or_default()
            .to_string_lossy()
            .to_ascii_lowercase();
        let still =
            ["png", "jpg", "jpeg", "webp", "bmp", "tif", "tiff"].contains(&extension.as_str());
        let duration = if still {
            5.0
        } else {
            value["format"]["duration"]
                .as_str()
                .and_then(|s| s.parse::<f64>().ok())
                .unwrap_or(0.0)
        };
        if !duration.is_finite() || duration <= 0.0 || duration > 86400.0 {
            return Err("素材長度無效或超過 24 小時".into());
        }
        Ok(MediaRecord {
            id: Uuid::new_v4(),
            name: path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into(),
            kind: if still {
                "image"
            } else if video.is_some() {
                "video"
            } else {
                "audio"
            }
            .into(),
            path,
            has_audio: audio.is_some(),
            width: video.and_then(|v| v["width"].as_u64()).unwrap_or(0) as u32,
            height: video.and_then(|v| v["height"].as_u64()).unwrap_or(0) as u32,
            duration,
            size: meta.len(),
            owned: false,
            extra: Extra::new(),
        })
    }
    pub fn frame(&self, m: &MediaRecord, seconds: f64, width: u32, height: u32) -> Result<Vec<u8>> {
        if m.kind == "audio" {
            return Err("音訊沒有影像".into());
        }
        if width == 0 || height == 0 || width > 8192 || height > 8192 {
            return Err("預覽尺寸超出支援範圍".into());
        }
        if m.kind == "image" {
            if let Ok(reader) =
                image::ImageReader::open(&m.path).and_then(|r| r.with_guessed_format())
            {
                if let Ok(mut decoder) = reader.into_decoder() {
                    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
                    if let Ok(mut image) = image::DynamicImage::from_decoder(decoder) {
                        image.apply_orientation(orientation);
                        let resized = image.thumbnail(width, height);
                        let mut bytes = std::io::Cursor::new(Vec::new());
                        resized
                            .write_to(&mut bytes, image::ImageFormat::Png)
                            .map_err(|e| e.to_string())?;
                        return Ok(bytes.into_inner());
                    }
                }
            }
        }
        let out = Command::new(&self.ffmpeg)
            .args([
                "-hide_banner",
                "-nostdin",
                "-loglevel",
                "error",
                "-ss",
                &format!("{:.6}", seconds.max(0.0)),
            ])
            .arg("-i")
            .arg(&m.path)
            .args([
                "-frames:v",
                "1",
                "-vf",
                &format!("scale={width}:{height}:force_original_aspect_ratio=decrease"),
                "-f",
                "image2pipe",
                "-vcodec",
                "png",
                "pipe:1",
            ])
            .output()
            .map_err(|e| e.to_string())?;
        if !out.status.success() {
            return Err(String::from_utf8_lossy(&out.stderr)
                .chars()
                .take(1000)
                .collect());
        }
        if out.stdout.is_empty() {
            return Err("這個時間點沒有影像".into());
        }
        Ok(out.stdout)
    }
}
