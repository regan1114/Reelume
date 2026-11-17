use crate::{
    engine,
    media::Runtime,
    project::{Clip, Result},
    storage::MediaRecord,
};
use serde_json::{Value, json};
use std::{fs, path::Path, sync::atomic::AtomicBool};
use uuid::Uuid;
pub fn loudness(
    rt: &Runtime,
    m: &MediaRecord,
    c: &Clip,
    fps: u32,
    target: f64,
    root: &Path,
    cancel: &AtomicBool,
) -> Result<Value> {
    if !m.has_audio || !(-30.0..=-9.0).contains(&target) {
        return Err("素材沒有音訊或目標響度無效".into());
    }
    let duration = c.duration as f64 / fps as f64 * c.speed;
    if c.source_in + duration > m.duration + 0.1 {
        return Err("分析範圍超出素材長度".into());
    }
    let dir = root
        .join("cache")
        .join(format!("loudness-{}", Uuid::new_v4()));
    fs::create_dir(&dir).map_err(|e| e.to_string())?;
    let result = (|| {
        let args = vec![
            "-hide_banner".into(),
            "-nostdin".into(),
            "-ss".into(),
            c.source_in.to_string(),
            "-t".into(),
            duration.to_string(),
            "-i".into(),
            m.path.to_string_lossy().into_owned(),
            "-map".into(),
            "0:a:0".into(),
            "-vn".into(),
            "-af".into(),
            format!(
                "{},aresample=48000,aformat=channel_layouts=stereo,loudnorm=I=-16:TP=-1:LRA=11:print_format=json",
                crate::render::tempo(c.speed)
            ),
            "-f".into(),
            "null".into(),
            "-".into(),
        ];
        engine::run(&rt.ffmpeg, &args, None, &dir, cancel, |_| {})?;
        let log = fs::read_to_string(dir.join("engine.log")).map_err(|e| e.to_string())?;
        let start = log.rfind('{').ok_or("未取得響度分析結果")?;
        let end = log.rfind('}').ok_or("響度分析結果不完整")?;
        let data: Value = serde_json::from_str(&log[start..=end]).map_err(|e| e.to_string())?;
        let number = |key: &str| {
            data[key]
                .as_str()
                .and_then(|v| v.parse::<f64>().ok())
                .filter(|n| n.is_finite())
                .ok_or("片段沒有可測量的聲音".to_string())
        };
        let input = number("input_i")?;
        let peak = number("input_tp")?;
        let requested = target - input;
        let gain = requested.min(-1.0 - peak).min(30.0).max(-100.0);
        Ok(
            json!({"inputLufs":input,"truePeakDb":peak,"targetLufs":target,"gainDb":gain,"peakLimited":gain<requested-0.01}),
        )
    })();
    let _ = fs::remove_dir_all(dir);
    result
}
pub fn freeze(
    rt: &Runtime,
    m: &MediaRecord,
    time: f64,
    root: &Path,
    cancel: &AtomicBool,
) -> Result<MediaRecord> {
    if m.kind != "video" || time < 0.0 || time >= m.duration {
        return Err("定格位置超出影片範圍".into());
    }
    let id = Uuid::new_v4();
    let dir = root.join("cache").join(format!("freeze-{id}"));
    fs::create_dir(&dir).map_err(|e| e.to_string())?;
    let dest = root.join("media").join(format!("{id}.png"));
    let result = (|| {
        let args = vec![
            "-hide_banner".into(),
            "-nostdin".into(),
            "-loglevel".into(),
            "error".into(),
            "-ss".into(),
            time.to_string(),
            "-i".into(),
            m.path.to_string_lossy().into_owned(),
            "-map".into(),
            "0:v:0".into(),
            "-frames:v".into(),
            "1".into(),
            "-update".into(),
            "1".into(),
            dest.to_string_lossy().into_owned(),
        ];
        engine::run(&rt.ffmpeg, &args, None, &dir, cancel, |_| {})?;
        let mut value = rt.probe(&dest)?;
        value.name = format!("{} · 定格.png", m.name);
        value.owned = true;
        Ok(value)
    })();
    let _ = fs::remove_dir_all(dir);
    if result.is_err() {
        let _ = fs::remove_file(dest);
    }
    result
}

pub fn proxy(
    rt: &Runtime,
    m: &MediaRecord,
    root: &Path,
    cancel: &AtomicBool,
) -> Result<MediaRecord> {
    if m.kind != "video" {
        return Err("代理檔僅適用影片".into());
    }
    let before = fs::metadata(&m.path).map_err(|e| e.to_string())?;
    let stamp = source_stamp(m)?;
    let dir = root.join("cache").join(format!("proxy-{}", Uuid::new_v4()));
    fs::create_dir(&dir).map_err(|e| e.to_string())?;
    let dest = root.join("cache").join(format!("proxy-{}.mp4", m.id));
    let result = (|| {
        let args=vec!["-hide_banner".into(),"-nostdin".into(),"-loglevel".into(),"error".into(),"-i".into(),m.path.to_string_lossy().into_owned(),"-map".into(),"0:v:0".into(),"-map".into(),"0:a:0?".into(),"-vf".into(),"scale=w=min(960\\,iw):h=min(540\\,ih):force_original_aspect_ratio=decrease:force_divisible_by=2".into(),"-c:v".into(),"libx264".into(),"-preset".into(),"ultrafast".into(),"-crf".into(),"28".into(),"-pix_fmt".into(),"yuv420p".into(),"-g".into(),"30".into(),"-c:a".into(),"aac".into(),"-movflags".into(),"+faststart".into(),"proxy.mp4".into()];
        engine::run(&rt.ffmpeg, &args, None, &dir, cancel, |_| {})?;
        if source_stamp(m)? != stamp
            || fs::metadata(&m.path).map_err(|e| e.to_string())?.len() != before.len()
        {
            return Err("來源影片已變更，請重新建立代理檔".into());
        }
        let record = rt.probe(&dir.join("proxy.mp4"))?;
        if (record.duration - m.duration).abs() > 0.2 {
            return Err("代理檔長度驗證失敗".into());
        }
        fs::rename(dir.join("proxy.mp4"), &dest).map_err(|e| e.to_string())?;
        let mut result = m.clone();
        result.extra.insert("nativeProxy".into(), json!(dest));
        result.extra.insert("nativeProxyStamp".into(), json!(stamp));
        Ok(result)
    })();
    let _ = fs::remove_dir_all(dir);
    result
}
pub fn source_stamp(m: &MediaRecord) -> Result<String> {
    let meta = fs::metadata(&m.path).map_err(|e| e.to_string())?;
    Ok(format!(
        "{}:{}:{:?}",
        m.path.display(),
        meta.len(),
        meta.modified().ok()
    ))
}
pub fn preview_media(media: Vec<MediaRecord>) -> Vec<MediaRecord> {
    media
        .into_iter()
        .map(|mut m| {
            if let Some(path) = m
                .extra
                .get("nativeProxy")
                .and_then(|v| v.as_str())
                .map(std::path::PathBuf::from)
            {
                if path.is_file()
                    && source_stamp(&m).ok().as_deref()
                        == m.extra.get("nativeProxyStamp").and_then(|v| v.as_str())
                {
                    m.path = path;
                }
            }
            m
        })
        .collect()
}
pub fn beats(
    rt: &Runtime,
    m: &MediaRecord,
    c: &Clip,
    fps: u32,
    root: &Path,
    cancel: &AtomicBool,
) -> Result<Vec<f64>> {
    let dir = root.join("cache").join(format!("beats-{}", Uuid::new_v4()));
    fs::create_dir(&dir).map_err(|e| e.to_string())?;
    let result = (|| {
        let args = vec![
            "-hide_banner".into(),
            "-nostdin".into(),
            "-loglevel".into(),
            "error".into(),
            "-ss".into(),
            c.source_in.to_string(),
            "-t".into(),
            (c.duration as f64 / fps as f64 * c.speed).to_string(),
            "-i".into(),
            m.path.to_string_lossy().into_owned(),
            "-vn".into(),
            "-ac".into(),
            "1".into(),
            "-ar".into(),
            "8000".into(),
            "-c:a".into(),
            "pcm_s16le".into(),
            "beats.wav".into(),
        ];
        engine::run(&rt.ffmpeg, &args, None, &dir, cancel, |_| {})?;
        let analysis = crate::spectrum::Analysis::wav(&dir.join("beats.wav"), c.source_in)?;
        Ok(analysis.beat_times())
    })();
    let _ = fs::remove_dir_all(dir);
    result
}

pub fn export_selection(
    rt: &Runtime,
    clips: &[Clip],
    media: &[MediaRecord],
    fps: u32,
    destination: &Path,
    cancel: &AtomicBool,
    mut progress: impl FnMut(f64),
) -> Result<Vec<std::path::PathBuf>> {
    if clips.is_empty()
        || clips.len() > 100
        || clips
            .iter()
            .any(|c| !["audio", "video", "image"].contains(&c.kind.as_str()))
    {
        return Err("請選取 1–100 個影片、圖片或聲音區塊".into());
    }
    let mut paths = vec![];
    for (i, c) in clips.iter().enumerate() {
        let m = media
            .iter()
            .find(|m| Some(m.id) == c.media_id)
            .ok_or("找不到來源素材")?;
        let source_meta = fs::metadata(&m.path).map_err(|e| e.to_string())?;
        let duration = c.duration as f64 / fps as f64 * c.speed;
        if c.kind != "image" && c.source_in + duration > m.duration + 1.0 / fps as f64 + 0.001 {
            return Err("匯出區塊超出來源範圍".into());
        }
        let extension = match c.kind.as_str() {
            "audio" => "wav",
            "image" => "png",
            _ => "mp4",
        };
        let target = if clips.len() == 1 {
            destination.to_path_buf()
        } else {
            destination.join(format!(
                "{:03}-{}-{}.{}",
                i + 1,
                c.name.replace(['/', ':', '\\'], "-"),
                Uuid::new_v4(),
                extension
            ))
        };
        if target
            .canonicalize()
            .ok()
            .is_some_and(|p| m.path.canonicalize().ok() == Some(p))
        {
            return Err("匯出位置不能覆蓋來源素材".into());
        }
        let dir = target
            .parent()
            .ok_or("無效匯出路徑")?
            .join(format!(".reelume-selection-{}", Uuid::new_v4()));
        fs::create_dir(&dir).map_err(|e| e.to_string())?;
        let result = (|| {
            let mut args = vec![
                "-hide_banner".into(),
                "-nostdin".into(),
                "-loglevel".into(),
                "error".into(),
            ];
            if c.kind != "image" {
                args.extend(["-ss".into(), c.source_in.to_string()]);
            }
            args.extend(["-i".into(), m.path.to_string_lossy().into_owned()]);
            if c.kind != "image" {
                args.extend(["-t".into(), duration.to_string()]);
            }
            let options: &[&str] = match c.kind.as_str() {
                "image" => &["-map", "0:v:0", "-frames:v", "1", "-update", "1"],
                "audio" => &["-vn", "-map", "0:a:0", "-c:a", "pcm_s16le"],
                _ => &[
                    "-map",
                    "0:v:0",
                    "-map",
                    "0:a:0?",
                    "-vf",
                    "pad=ceil(iw/2)*2:ceil(ih/2)*2",
                    "-c:v",
                    "libx264",
                    "-preset",
                    "fast",
                    "-crf",
                    "18",
                    "-pix_fmt",
                    "yuv420p",
                    "-c:a",
                    "aac",
                    "-b:a",
                    "192k",
                    "-movflags",
                    "+faststart",
                ],
            };
            args.extend(options.iter().map(|v| v.to_string()));
            let file = dir.join(format!("output.{extension}"));
            args.push(file.to_string_lossy().into_owned());
            engine::run(&rt.ffmpeg, &args, None, &dir, cancel, |_| {})?;
            if c.kind != "image" && (rt.probe(&file)?.duration - duration).abs() > 0.2 {
                return Err("匯出長度驗證失敗".into());
            }
            if cancel.load(std::sync::atomic::Ordering::Relaxed) {
                return Err("已取消匯出".into());
            }
            let current_meta = fs::metadata(&m.path).map_err(|e| e.to_string())?;
            if source_meta.len() != current_meta.len()
                || source_meta.modified().ok() != current_meta.modified().ok()
            {
                return Err("來源素材在匯出期間變更，請重新匯出".into());
            }
            fs::rename(file, &target).map_err(|e| e.to_string())
        })();
        let _ = fs::remove_dir_all(dir);
        if let Err(e) = result {
            return Err(format!("{e}（已有 {} 個檔案儲存完成）", paths.len()));
        }
        paths.push(target);
        progress((i + 1) as f64 / clips.len() as f64);
    }
    Ok(paths)
}
