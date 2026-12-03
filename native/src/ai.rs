use crate::{
    editing, engine,
    media::Runtime,
    project::{Clip, Extra, Project, Result},
    render,
    storage::MediaRecord,
};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};
use uuid::Uuid;
pub fn resource_root() -> PathBuf {
    if let Some(path) = std::env::var_os("REELUME_NATIVE_ENGINES_DIR") {
        return path.into();
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(root) = exe.parent().and_then(Path::parent) {
            let p = root.join("Resources/engines");
            if p.is_dir() {
                return p;
            }
        }
    }
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("resources")
}
fn platform() -> &'static str {
    if cfg!(target_arch = "aarch64") {
        "darwin-arm64"
    } else {
        "darwin-x64"
    }
}
pub fn speech_available() -> bool {
    let r = resource_root().join("speech");
    r.join(platform()).join("whisper-cli").is_file() && r.join("ggml-small-q5_1.bin").is_file()
}
pub fn vocals_available() -> bool {
    let r = resource_root().join("vocal-separation");
    r.join(platform())
        .join("mycut-vocals/mycut-vocals")
        .is_file()
        && r.join("models/955717e8-8726e21a.th").is_file()
}
pub fn vocals(
    rt: &Runtime,
    source: &MediaRecord,
    root: &Path,
    cancel: &AtomicBool,
    mut progress: impl FnMut(f64, &str),
) -> Result<MediaRecord> {
    if !source.has_audio || !source.path.is_file() {
        return Err("請選擇含聲音的影片或音訊".into());
    }
    if !vocals_available() {
        return Err("缺少人聲分離引擎或模型".into());
    }
    let id = Uuid::new_v4();
    let dir = root.join("cache").join(format!("vocals-{id}"));
    fs::create_dir(&dir).map_err(|e| e.to_string())?;
    let output = root.join("media").join(format!("{id}-vocals.wav"));
    let result = (|| {
        progress(0.0, "準備音訊");
        engine::run(
            &rt.ffmpeg,
            &["-hide_banner", "-nostdin", "-loglevel", "error", "-i"]
                .map(String::from)
                .into_iter()
                .chain([source.path.to_string_lossy().into_owned()])
                .chain(
                    [
                        "-map",
                        "0:a:0",
                        "-vn",
                        "-ac",
                        "2",
                        "-ar",
                        "44100",
                        "-c:a",
                        "pcm_f32le",
                        "input.wav",
                    ]
                    .map(String::from),
                )
                .collect::<Vec<_>>(),
            None,
            &dir,
            cancel,
            |_| {},
        )?;
        progress(0.1, "分離人聲");
        let base = resource_root().join("vocal-separation");
        engine::run(
            &base.join(platform()).join("mycut-vocals/mycut-vocals"),
            &[
                "--models".into(),
                base.join("models").to_string_lossy().into_owned(),
                "--input".into(),
                dir.join("input.wav").to_string_lossy().into_owned(),
                "--output".into(),
                output.to_string_lossy().into_owned(),
            ],
            None,
            &dir,
            cancel,
            |line| {
                if let Some(seconds) = line
                    .strip_prefix("out_time_us=")
                    .and_then(|s| s.parse::<f64>().ok())
                {
                    progress(
                        (0.1 + seconds / 1e6 / source.duration * 0.85).min(0.95),
                        "分離人聲",
                    );
                }
            },
        )?;
        let mut media = rt.probe(&output)?;
        media.owned = true;
        media.name = format!("{} · 人聲.wav", source.name);
        progress(1.0, "完成");
        Ok(media)
    })();
    let _ = fs::remove_dir_all(dir);
    if result.is_err() {
        let _ = fs::remove_file(output);
    }
    result
}
fn clean(s: &str) -> String {
    let mut text = s.to_string();
    for (start, end) in [("<|", "|>"), ("[_", "]")] {
        while let Some(a) = text.find(start) {
            if let Some(b) = text[a..].find(end) {
                text.replace_range(a..a + b + end.len(), "");
            } else {
                break;
            }
        }
    }
    for token in [
        "[BLANK_AUDIO]",
        "[MUSIC]",
        "[SILENCE]",
        "[APPLAUSE]",
        "♪",
        "♫",
        "♬",
    ] {
        text = text.replace(token, "");
    }
    text
}
#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct SpeechOptions {
    pub language: String,
    pub traditional: bool,
    pub karaoke: bool,
    pub lyrics: bool,
    pub vocal_focus: bool,
    pub clip_id: Option<Uuid>,
}
impl Default for SpeechOptions {
    fn default() -> Self {
        Self {
            language: "auto".into(),
            traditional: true,
            karaoke: false,
            lyrics: false,
            vocal_focus: false,
            clip_id: None,
        }
    }
}
#[derive(Clone)]
struct Piece {
    text: String,
    from: f64,
    to: f64,
    aligned: bool,
}
fn is_cjk(text: &str) -> bool {
    text.chars()
        .any(|c| matches!(c as u32,0x2e80..=0x9fff|0xac00..=0xd7af|0x20000..=0x323af))
}
fn word_timings(group: &[Piece], text: &str, start: u64, end: u64, fps: u32) -> Vec<Value> {
    if !group.iter().all(|p| p.aligned) {
        return vec![];
    }
    let raw = group.iter().map(|p| p.text.as_str()).collect::<String>();
    let left = raw.chars().count() - raw.trim_start().chars().count();
    let right = raw.trim_end().chars().count();
    let chars: Vec<_> = text.chars().collect();
    if raw.trim().chars().count() != chars.len() {
        return vec![];
    }
    let mut words: Vec<Value> = vec![];
    let mut offset = 0;
    for part in group {
        let from = left.max(offset);
        let to = right.min(offset + part.text.chars().count());
        offset += part.text.chars().count();
        if to <= from {
            continue;
        }
        let token: String = chars[from - left..to - left].iter().collect();
        use unicode_general_category::{GeneralCategory::*, get_general_category};
        let punctuation = token.chars().all(|c| {
            c.is_whitespace()
                || matches!(
                    get_general_category(c),
                    ClosePunctuation
                        | ConnectorPunctuation
                        | DashPunctuation
                        | FinalPunctuation
                        | InitialPunctuation
                        | OpenPunctuation
                        | OtherPunctuation
                        | CurrencySymbol
                        | MathSymbol
                        | ModifierSymbol
                        | OtherSymbol
                )
        });
        let begins = ((part.from * fps as f64).round() as u64).saturating_sub(start);
        let ends = ((part.to * fps as f64).round() as u64)
            .saturating_sub(start)
            .min(end - start);
        if !words.is_empty()
            && (punctuation
                || (!is_cjk(&token) && !token.starts_with(char::is_whitespace))
                || begins >= end - start - 1)
        {
            let last = words.last_mut().unwrap();
            last["text"] = json!(format!("{}{}", last["text"].as_str().unwrap(), token));
            last["end"] = json!(last["end"].as_u64().unwrap().max(ends));
        } else {
            let a = words
                .last()
                .and_then(|w| w["end"].as_u64())
                .unwrap_or(0)
                .max(begins);
            let b = (a + 1).max(ends);
            if b > end - start {
                if let Some(last) = words.last_mut() {
                    last["text"] = json!(format!("{}{}", last["text"].as_str().unwrap(), token));
                } else {
                    return vec![];
                }
            } else {
                words.push(json!({"text":token,"start":a,"end":b}));
            }
        }
    }
    if crate::karaoke::valid(&json!(words), text) {
        words
    } else {
        vec![]
    }
}
pub fn transcript_clips(
    value: &Value,
    p: &Project,
    from: f64,
    core_from: f64,
    core_to: f64,
    style: &Extra,
) -> Result<Vec<Clip>> {
    transcript_clips_options(
        value,
        p,
        from,
        core_from,
        core_to,
        style,
        &SpeechOptions::default(),
    )
}
pub fn transcript_clips_options(
    value: &Value,
    p: &Project,
    from: f64,
    core_from: f64,
    core_to: f64,
    style: &Extra,
    options: &SpeechOptions,
) -> Result<Vec<Clip>> {
    let track = p
        .tracks
        .iter()
        .find(|t| t.kind == "text" && !t.locked)
        .ok_or("請先解鎖文字軌")?;
    let mut pieces = vec![];
    for segment in value["transcription"]
        .as_array()
        .ok_or("辨識結果格式錯誤")?
    {
        let usable: Vec<_> = segment["tokens"]
            .as_array()
            .map(|tokens| {
                tokens
                    .iter()
                    .filter(|t| !clean(t["text"].as_str().unwrap_or("")).trim().is_empty())
                    .collect()
            })
            .unwrap_or_default();
        let mut tokens: Vec<(String, f64, f64)> = vec![];
        let mut pending = String::new();
        for (i, t) in usable.iter().enumerate() {
            let text = clean(t["text"].as_str().unwrap_or(""));
            let mut a = t["offsets"]["from"].as_f64().unwrap_or(-1.0);
            let mut b = t["offsets"]["to"].as_f64().unwrap_or(-1.0);
            if options.karaoke {
                if let Some(dtw) = t["t_dtw"].as_f64().filter(|t| *t >= 0.0) {
                    let current = dtw * 10.0;
                    if i > 0 {
                        if let Some(prev) = usable[i - 1]["t_dtw"].as_f64().filter(|t| *t >= 0.0) {
                            a = (prev * 10.0 + current) / 2.0;
                        }
                    }
                    if let Some(next) = usable
                        .get(i + 1)
                        .and_then(|t| t["t_dtw"].as_f64())
                        .filter(|t| *t >= 0.0)
                    {
                        b = (current + next * 10.0) / 2.0;
                    }
                    a = a.max(segment["offsets"]["from"].as_f64().unwrap_or(0.0));
                    b = b.min(segment["offsets"]["to"].as_f64().unwrap_or(b));
                }
            }
            if a >= 0.0 && b > a {
                tokens.push((format!("{pending}{text}"), a, b));
                pending.clear();
            } else if let Some(last) = tokens.last_mut() {
                last.0 += &text;
            } else {
                pending += &text;
            }
        }
        let aligned = !tokens.is_empty() && tokens.len() as f64 >= usable.len() as f64 * 0.7;
        if !aligned {
            tokens = vec![(
                clean(segment["text"].as_str().unwrap_or("")),
                segment["offsets"]["from"].as_f64().ok_or("缺少字幕起點")?,
                segment["offsets"]["to"].as_f64().ok_or("缺少字幕終點")?,
            )];
        }
        for (text, a, b) in tokens {
            let a = a / 1000.0 + from;
            let b = b / 1000.0 + from;
            if text.trim().is_empty()
                || b <= a
                || (a + b) / 2.0 < core_from
                || (a + b) / 2.0 >= core_to
            {
                continue;
            }
            pieces.push(Piece {
                text,
                from: a.max(core_from),
                to: b.min(core_to),
                aligned,
            });
        }
    }
    let mut groups: Vec<Vec<Piece>> = vec![];
    let mut group: Vec<Piece> = vec![];
    for part in pieces {
        let text = group.iter().map(|p| p.text.as_str()).collect::<String>() + &part.text;
        let limit = match (options.lyrics, is_cjk(&text)) {
            (true, true) => 16,
            (true, false) => 38,
            (false, true) => 24,
            (false, false) => 60,
        };
        if let Some(last) = group.last() {
            if part.from - last.to > if options.lyrics { 0.45 } else { 0.8 }
                || text.chars().count() > limit
                || part.to - group[0].from > if options.lyrics { 5.0 } else { 7.0 }
            {
                groups.push(std::mem::take(&mut group));
            }
        }
        let ending = part.text.trim_end().ends_with(['。', '！', '？', '!', '?'])
            || options.lyrics && part.text.trim_end().ends_with(['，', ',', ';', '；']);
        group.push(part);
        if ending {
            groups.push(std::mem::take(&mut group));
        }
    }
    if !group.is_empty() {
        groups.push(group);
    }
    let mut out = vec![];
    for group in groups {
        let raw = group.iter().map(|p| p.text.as_str()).collect::<String>();
        let text = if options.traditional {
            crate::traditional::convert(raw.trim())
        } else {
            raw.trim().into()
        };
        let start = (group[0].from * p.fps as f64).round() as u64;
        let end = (group.last().unwrap().to * p.fps as f64).round() as u64;
        if end <= start || text.trim().is_empty() {
            continue;
        }
        let noise = text
            .trim_matches(['（', '）', '(', ')', '[', ']', '.', '。'])
            .to_lowercase();
        if ["音樂", "音乐", "伴奏", "music", "silence", "無聲", "无声"].contains(&noise.as_str())
        {
            continue;
        }
        let mut c = editing::new_clip(
            "text",
            &track.id,
            start,
            end - start,
            &text.chars().take(30).collect::<String>(),
        );
        c.extra.insert("y".into(), json!(0.35));
        c.extra.extend(style.clone());
        c.extra.insert("text".into(), json!(text));
        c.extra.insert(
            "captionType".into(),
            json!(if options.lyrics { "lyrics" } else { "captions" }),
        );
        if options.karaoke {
            let words = word_timings(&group, &text, start, end, p.fps);
            c.extra.insert("karaoke".into(),json!({"enabled":!words.is_empty(),"color":"#ffe27a","offset":0,"source":"whisper","words":words}));
        }
        out.push(c);
    }
    Ok(out)
}
fn has_signal(file: &Path) -> Result<bool> {
    let bytes = fs::read(file).map_err(|e| e.to_string())?;
    let mut offset = 12;
    while offset + 8 <= bytes.len() {
        let n = u32::from_le_bytes(bytes[offset + 4..offset + 8].try_into().unwrap()) as usize;
        let end = (offset + 8 + n).min(bytes.len());
        if &bytes[offset..offset + 4] == b"data" {
            return Ok(bytes[offset + 8..end]
                .chunks_exact(2)
                .any(|b| i16::from_le_bytes([b[0], b[1]]).unsigned_abs() > 32));
        }
        offset = offset.saturating_add(8 + n + (n % 2));
    }
    Err("音訊 WAV 格式錯誤".into())
}
pub fn captions(
    rt: &Runtime,
    p: &Project,
    media: &[MediaRecord],
    style: &Extra,
    root: &Path,
    cancel: &AtomicBool,
    progress: impl FnMut(f64, &str),
) -> Result<Vec<Clip>> {
    captions_with_options(
        rt,
        p,
        media,
        style,
        root,
        cancel,
        progress,
        &SpeechOptions::default(),
    )
}
pub fn captions_with_options(
    rt: &Runtime,
    p: &Project,
    media: &[MediaRecord],
    style: &Extra,
    root: &Path,
    cancel: &AtomicBool,
    mut progress: impl FnMut(f64, &str),
    options: &SpeechOptions,
) -> Result<Vec<Clip>> {
    if !["auto", "zh", "en", "ja", "ko", "es", "fr", "de"].contains(&options.language.as_str()) {
        return Err("不支援的辨識語言".into());
    }
    let mut selected = p.clone();
    if let Some(id) = options.clip_id {
        selected.clips.retain(|c| c.id == id);
    }
    let p = &selected;
    if !p.clips.iter().any(|c| {
        c.volume > 0.0
            && ["audio", "video"].contains(&c.kind.as_str())
            && p.tracks
                .iter()
                .any(|t| t.id == c.track_id && !t.hidden && !t.muted)
            && media
                .iter()
                .any(|m| Some(m.id) == c.media_id && m.has_audio)
    }) {
        return Err("沒有可辨識的聲音，請確認時間軸音軌未靜音".into());
    }
    if !speech_available() {
        return Err("缺少語音辨識引擎或模型".into());
    }
    let duration = p.end() as f64 / p.fps as f64;
    if duration <= 0.0 {
        return Err("沒有可辨識的片段".into());
    }
    let dir = root
        .join("cache")
        .join(format!("speech-{}", Uuid::new_v4()));
    fs::create_dir(&dir).map_err(|e| e.to_string())?;
    let mut fingerprint = audio_signature(p);
    fingerprint += &serde_json::to_string(options).unwrap();
    for m in media
        .iter()
        .filter(|m| p.clips.iter().any(|c| c.media_id == Some(m.id)))
    {
        fingerprint += &crate::media_tools::source_stamp(m)?;
    }
    fingerprint += &format!("{}:{duration}", p.fps);
    let model = resource_root().join("speech/ggml-small-q5_1.bin");
    if let Ok(meta) = fs::metadata(&model) {
        fingerprint += &format!("{}:{:?}", meta.len(), meta.modified().ok());
    }
    let hash = ring::digest::digest(&ring::digest::SHA256, fingerprint.as_bytes());
    let key = hash
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    let checkpoint = root.join("caption-checkpoints").join(key);
    fs::create_dir_all(&checkpoint).map_err(|e| e.to_string())?;
    let result = (|| {
        let mut clips = vec![];
        let base = resource_root().join("speech");
        let range_from = if options.clip_id.is_some() {
            p.clips.iter().map(|c| c.start).min().unwrap_or(0) as f64 / p.fps as f64
        } else {
            0.0
        };
        let mut core = range_from;
        while core < duration {
            if cancel.load(Ordering::Relaxed) {
                return Err("工作已取消".into());
            }
            let core_end = (core + 30.0).min(duration);
            let from = (core - 1.0_f64).max(0.0);
            let to = (core_end + 1.0).min(duration);
            let saved = checkpoint.join(format!("{}.json", core as u64));
            if let Ok(bytes) = fs::read(&saved) {
                if let Ok(value) = serde_json::from_slice::<Value>(&bytes) {
                    clips.extend(transcript_clips_options(
                        &value, p, from, core, core_end, style, options,
                    )?);
                    core = core_end;
                    progress(core / duration, "接續已完成的辨識區間");
                    continue;
                }
            }
            progress(core / duration, "準備辨識音訊");
            render::audio_mix(rt, p, media, from, to, 16000, &dir, "input.wav", cancel)?;
            if options.lyrics && options.vocal_focus {
                crate::native_audio::focus_vocals(&dir.join("input.wav"), cancel)?;
            }
            if has_signal(&dir.join("input.wav"))? {
                progress(core / duration, "本機語音辨識");
                let mut args = vec![
                    "-m".into(),
                    base.join("ggml-small-q5_1.bin")
                        .to_string_lossy()
                        .into_owned(),
                    "-f".into(),
                    "input.wav".into(),
                    "-l".into(),
                    options.language.clone(),
                    "-t".into(),
                    "4".into(),
                    "-ojf".into(),
                    "-of".into(),
                    "transcript".into(),
                    "-ng".into(),
                    "-np".into(),
                    "-sns".into(),
                    "-bs".into(),
                    "3".into(),
                    "-bo".into(),
                    "3".into(),
                ];
                if options.karaoke {
                    args.extend(["-dtw".into(), "small".into()]);
                }
                engine::run(
                    &base.join(platform()).join("whisper-cli"),
                    &args,
                    None,
                    &dir,
                    cancel,
                    |_| {},
                )?;
                let value: Value = serde_json::from_slice(
                    &fs::read(dir.join("transcript.json")).map_err(|e| e.to_string())?,
                )
                .map_err(|e| e.to_string())?;
                clips.extend(transcript_clips_options(
                    &value, p, from, core, core_end, style, options,
                )?);
                crate::workspace::atomic_json(&saved, &value)?;
                if clips.len() > 20000 {
                    return Err("字幕數量超過上限".into());
                }
            } else {
                crate::workspace::atomic_json(&saved, &json!({"transcription":[]}))?;
            }
            core = core_end;
        }
        progress(1.0, "辨識完成，請校對");
        Ok(clips)
    })();
    let _ = fs::remove_dir_all(dir);
    result
}

pub fn alignment_available() -> bool {
    let r = resource_root().join("lyrics-alignment");
    r.join(platform())
        .join("mycut-aligner/mycut-aligner")
        .is_file()
        && r.join("models/small.pt").is_file()
}
pub fn alignment_clips(
    value: &Value,
    p: &Project,
    style: &Extra,
) -> Result<(Vec<Clip>, Vec<Value>)> {
    let track = p
        .tracks
        .iter()
        .find(|t| t.kind == "text" && !t.locked)
        .ok_or("請先解鎖文字軌")?;
    let mut clips = vec![];
    let mut unmatched = value["unmatched"].as_array().cloned().unwrap_or_default();
    for segment in value["segments"].as_array().ok_or("歌詞對齊結果格式錯誤")? {
        let content = segment["text"].as_str().ok_or("歌詞缺少文字")?;
        let from = segment["start"].as_f64().ok_or("歌詞缺少起點")?;
        let to = segment["end"].as_f64().ok_or("歌詞缺少終點")?;
        if !from.is_finite() || !to.is_finite() || from < 0.0 || to > 86400.0 {
            return Err("歌詞時間超出範圍".into());
        }
        let start = (from * p.fps as f64).round() as u64;
        let end = (to * p.fps as f64).round() as u64;
        if end <= start {
            unmatched.push(json!({"id":segment["id"],"text":content,"start":from,"reason":"模型回傳時長短於一個影格，請手動設定時間"}));
            continue;
        }
        let mut c = editing::new_clip("text", &track.id, start, end - start, content);
        c.extra.insert("y".into(), json!(0.35));
        c.extra.extend(style.clone());
        c.extra.insert("text".into(), json!(content));
        c.extra.insert("captionType".into(), json!("lyrics"));
        let mut words = vec![];
        let mut concatenated = String::new();
        let mut previous = 0;
        if let Some(items) = segment["words"].as_array() {
            for word in items {
                let token = word["text"].as_str().unwrap_or("");
                let a = (word["start"].as_f64().unwrap_or(-1.0) * p.fps as f64).round() as i64
                    - start as i64;
                let b = (word["end"].as_f64().unwrap_or(-1.0) * p.fps as f64).round() as i64
                    - start as i64;
                if a < previous || b <= a || b > (end - start) as i64 {
                    words.clear();
                    break;
                }
                words.push(json!({"text":token,"start":a,"end":b}));
                concatenated += token;
                previous = b;
            }
        }
        if concatenated != content {
            words.clear();
        }
        c.extra.insert("karaoke".into(),json!({"enabled":!words.is_empty(),"color":"#ffe27a","words":words,"offset":0,"source":"alignment"}));
        clips.push(c);
    }
    Ok((clips, unmatched))
}
pub fn align_lyrics(
    rt: &Runtime,
    p: &Project,
    media: &[MediaRecord],
    style: &Extra,
    lyrics: &str,
    root: &Path,
    cancel: &AtomicBool,
    progress: impl FnMut(f64, &str),
) -> Result<(Vec<Clip>, Vec<Value>)> {
    align_lyrics_with_options(
        rt, p, media, style, lyrics, true, true, root, cancel, progress,
    )
}
pub fn align_lyrics_with_options(
    rt: &Runtime,
    p: &Project,
    media: &[MediaRecord],
    style: &Extra,
    lyrics: &str,
    lyrics_mode: bool,
    preserve_lines: bool,
    root: &Path,
    cancel: &AtomicBool,
    mut progress: impl FnMut(f64, &str),
) -> Result<(Vec<Clip>, Vec<Value>)> {
    if !alignment_available() {
        return Err("缺少歌詞對齊引擎或模型".into());
    }
    let duration = p.end() as f64 / p.fps as f64;
    if !(0.0..=1200.0).contains(&duration) || duration == 0.0 {
        return Err("歌詞對齊需要 20 分鐘以內的音訊".into());
    }
    if lyrics.trim().is_empty() || lyrics.chars().count() > 12000 {
        return Err("原稿需為 1–12000 字".into());
    }
    let lines:Vec<_>=lyrics.lines().filter(|s|{let s=s.trim();!s.is_empty()&&!(lyrics_mode&&s.starts_with('[')&&s.ends_with(']'))}).map(|line|json!({"text":line,"units":line.chars().map(|c|c.to_string()).collect::<Vec<_>>()})).collect();
    let dir = root
        .join("cache")
        .join(format!("alignment-{}", Uuid::new_v4()));
    fs::create_dir(&dir).map_err(|e| e.to_string())?;
    let result = (|| {
        progress(0.0, "準備對齊音訊");
        render::audio_mix(
            rt,
            p,
            media,
            0.0,
            duration,
            16000,
            &dir,
            "input.wav",
            cancel,
        )?;
        let base = resource_root().join("lyrics-alignment");
        let input=serde_json::to_vec(&json!({"audio":dir.join("input.wav"),"model":base.join("models/small.pt"),"lines":lines,"preserve_lines":preserve_lines})).map_err(|e|e.to_string())?;
        let mut result = None;
        let mut error = None;
        engine::run(
            &base.join(platform()).join("mycut-aligner/mycut-aligner"),
            &[],
            Some(&input),
            &dir,
            cancel,
            |line| {
                if let Ok(event) = serde_json::from_str::<Value>(line) {
                    match event["type"].as_str() {
                        Some("progress") => progress(
                            event["percent"].as_f64().unwrap_or(0.0) / 100.0,
                            event["message"].as_str().unwrap_or("對齊歌詞"),
                        ),
                        Some("result") => result = Some(event["project"].clone()),
                        Some("error") => {
                            error = Some(format!(
                                "{}：{}",
                                event["message"].as_str().unwrap_or("對齊失敗"),
                                event["details"].as_str().unwrap_or("")
                            ))
                        }
                        _ => {}
                    }
                }
            },
        )?;
        if let Some(e) = error {
            return Err(e);
        }
        let (mut clips, mut pending) =
            alignment_clips(&result.ok_or("對齊引擎沒有回傳結果")?, p, style)?;
        if !lyrics_mode {
            for line in &mut pending {
                line["captionType"] = json!("captions");
            }
            for c in &mut clips {
                c.extra.insert("captionType".into(), json!("captions"));
            }
        }
        Ok((clips, pending))
    })();
    let _ = fs::remove_dir_all(dir);
    result
}

pub fn audio_signature(p: &Project) -> String {
    let audible: Vec<_> = p.clips.iter()
        .filter(|c| matches!(c.kind.as_str(),"audio" | "video") && c.volume > 0.0 && p.tracks.iter().any(|t| t.id == c.track_id && !t.muted && !t.hidden))
        .map(|c| {
            let mut signature = json!({"id":c.id,"mediaId":c.media_id,"start":c.start,"duration":c.duration,"sourceIn":c.source_in,"speed":c.speed,"volume":c.volume,"fadeIn":c.extra.get("audioFadeIn"),"fadeOut":c.extra.get("audioFadeOut"),"denoise":c.extra.get("denoise"),"loudness":c.extra.get("loudness")});
            if let Some(points) = c.extra.get("volumePoints") {
                signature["volumePoints"] = points.clone();
            }
            signature
        }).collect();
    json!({"fps":p.fps,"clips":audible}).to_string()
}

pub fn review_signature(p: &Project, media: &[MediaRecord]) -> String {
    let mut signature = audio_signature(p);
    for m in media
        .iter()
        .filter(|m| p.clips.iter().any(|c| c.media_id == Some(m.id)))
    {
        signature.push_str(
            &crate::media_tools::source_stamp(m).unwrap_or_else(|_| format!("missing:{}", m.id)),
        );
    }
    signature
}
