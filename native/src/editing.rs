use crate::project::{Clip, Extra, Project, Result};
use serde_json::{Value, json};
use uuid::Uuid;
pub fn new_clip(kind: &str, track: &str, start: u64, duration: u64, name: &str) -> Clip {
    Clip {
        id: Uuid::new_v4(),
        kind: kind.into(),
        track_id: track.into(),
        start,
        duration,
        name: name.into(),
        media_id: None,
        source_in: 0.0,
        speed: 1.0,
        volume: 1.0,
        extra: Extra::from([
            ("x".into(), json!(0)),
            ("y".into(), json!(0)),
            ("scale".into(), json!(1)),
            ("opacity".into(), json!(1)),
            ("rotation".into(), json!(0)),
            ("fontSize".into(), json!(70)),
            ("fontId".into(), json!("notosanstc")),
            ("color".into(), json!("#ffffff")),
            ("textOutline".into(), json!(0)),
            ("keyframes".into(), json!([])),
            (
                "karaoke".into(),
                json!({"enabled":false,"color":"#ffe27a","words":[],"offset":0,"source":"manual"}),
            ),
        ]),
    }
}
pub fn number(c: &Clip, key: &str, default: f64) -> f64 {
    c.extra.get(key).and_then(Value::as_f64).unwrap_or(default)
}
pub fn audio_fade_frames(c: &Clip, key: &str) -> f64 {
    number(c, key, 0.0).clamp(0.0, c.duration as f64)
}
pub fn audio_fade_gain(c: &Clip, frame: f64) -> f64 {
    let fade = |elapsed: f64, duration: f64| {
        if duration <= 0.0 {
            1.0
        } else {
            0.5 - 0.5 * (std::f64::consts::PI * (elapsed / duration).clamp(0.0, 1.0)).cos()
        }
    };
    fade(frame, audio_fade_frames(c, "audioFadeIn"))
        * fade(
            c.duration as f64 - frame,
            audio_fade_frames(c, "audioFadeOut"),
        )
}
pub fn text<'a>(c: &'a Clip, key: &str, default: &'a str) -> &'a str {
    c.extra.get(key).and_then(Value::as_str).unwrap_or(default)
}
pub fn insert_clip(p: &mut Project, c: Clip) -> Result<Uuid> {
    place_clip(p, c, None)
}
pub fn place_clip(p: &mut Project, mut c: Clip, previous_track: Option<&str>) -> Result<Uuid> {
    let end = c.start.checked_add(c.duration).ok_or("片段長度超出範圍")?;
    let mut next = p.clone();
    let t = next
        .tracks
        .iter()
        .find(|t| t.id == c.track_id)
        .ok_or("軌道不存在")?
        .clone();
    if t.locked {
        return Err("請先解鎖軌道".into());
    }
    let source_index = next.tracks.iter().position(|lane| lane.id == t.id).unwrap();
    let free = |id: &str| {
        !next
            .clips
            .iter()
            .any(|a| a.track_id == id && a.start < end && c.start < a.start + a.duration)
    };
    if !free(&c.track_id) {
        let compatible = next
            .tracks
            .iter()
            .enumerate()
            .find(|(i, lane)| {
                let media = (t.kind == "audio" && c.kind == "audio")
                    || (t.kind == "video"
                        && ["video", "image", "shape"].contains(&c.kind.as_str()));
                lane.id != t.id
                    && free(&lane.id)
                    && (c.kind == "text"
                        && crate::placement::shared_text(&t)
                        && crate::placement::shared_text(lane)
                        || media
                            && lane.kind == t.kind
                            && !lane.locked
                            && lane.hidden == t.hidden
                            && lane.muted == t.muted
                            && (t.kind != "video" || *i < source_index))
            })
            .map(|(_, t)| t.id.clone());
        if let Some(id) = compatible {
            c.track_id = id;
        } else {
            if next.tracks.len() >= 32 {
                return Err("已達軌道上限".into());
            }
            let mut track = t.clone();
            track.id = Uuid::new_v4().to_string();
            if t.kind == "video" || t.kind == "audio" {
                track.extra.insert(
                    "overflowOf".into(),
                    t.extra.get("overflowOf").cloned().unwrap_or(json!(t.id)),
                );
            }
            c.track_id = track.id.clone();
            next.tracks.insert(source_index, track);
        }
    }
    if previous_track != Some(c.track_id.as_str()) {
        if let Some(style) = next
            .tracks
            .iter()
            .find(|t| t.id == c.track_id)
            .and_then(|t| t.extra.get("textStyle"))
            .and_then(Value::as_object)
        {
            apply_text_style(
                &mut c,
                &style.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
                false,
            );
        }
    }
    if let Some(id) = c.media_id {
        if !next.media_ids.contains(&id) {
            next.media_ids.push(id)
        }
    }
    let id = c.id;
    next.clips.push(c);
    next.validate()?;
    *p = next;
    Ok(id)
}
pub fn move_clip(p: &mut Project, id: Uuid, start: u64) -> Result<()> {
    let old = p
        .clips
        .iter()
        .find(|c| c.id == id)
        .ok_or("片段不存在")?
        .start;
    crate::selection::move_by(p, &[id], start as i64 - old as i64)
}

pub fn srt_clips(content: &str, p: &Project, style: &Extra) -> Result<Vec<Clip>> {
    fn stamp(s: &str, fps: u32) -> Option<u64> {
        let s = s.trim().replace(',', ".");
        let v: Vec<_> = s.split(':').collect();
        if v.len() != 3 {
            return None;
        }
        let h = v[0].parse::<u64>().ok()?;
        let m = v[1].parse::<u64>().ok()?;
        let sec = v[2].split_whitespace().next()?.parse::<f64>().ok()?;
        if m >= 60 || !(0.0..60.0).contains(&sec) {
            return None;
        }
        if h >= 24 {
            return None;
        }
        Some(((h * 3600 + m * 60) as f64 * fps as f64 + sec * fps as f64).round() as u64)
    }
    let track = p
        .tracks
        .iter()
        .find(|t| t.kind == "text" && !t.locked)
        .ok_or("請先解鎖文字軌")?;
    let normalized = content.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    let mut clips = vec![];
    for block in normalized.split("\n\n") {
        let lines: Vec<_> = block.lines().collect();
        let Some(i) = lines.iter().position(|s| s.contains("-->")) else {
            continue;
        };
        let Some((a, b)) = lines[i].split_once("-->") else {
            continue;
        };
        let (Some(from), Some(to)) = (stamp(a, p.fps), stamp(b, p.fps)) else {
            return Err("字幕時間格式錯誤".into());
        };
        if to <= from {
            return Err("字幕結束時間需晚於起點".into());
        }
        let value = lines[i + 1..].join("\n");
        if value.trim().is_empty() {
            continue;
        }
        let mut c = new_clip("text", &track.id, from, to - from, &value);
        c.extra.insert("y".into(), json!(0.35));
        c.extra.extend(style.clone());
        c.extra.insert("text".into(), json!(value));
        c.extra.insert("captionType".into(), json!("captions"));
        clips.push(c);
    }
    if clips.is_empty() {
        return Err("找不到有效的 SRT 字幕".into());
    }
    Ok(clips)
}
pub fn to_srt(p: &Project) -> String {
    fn stamp(f: u64, fps: u32) -> String {
        let ms = (f as f64 / fps as f64 * 1000.0).round() as u64;
        format!(
            "{:02}:{:02}:{:02},{:03}",
            ms / 3600000,
            ms / 60000 % 60,
            ms / 1000 % 60,
            ms % 1000
        )
    }
    let mut clips = p
        .clips
        .iter()
        .filter(|c| c.kind == "text")
        .collect::<Vec<_>>();
    clips.sort_by_key(|c| c.start);
    clips
        .iter()
        .enumerate()
        .map(|(i, c)| {
            format!(
                "{}\n{} --> {}\n{}\n",
                i + 1,
                stamp(c.start, p.fps),
                stamp(c.start + c.duration, p.fps),
                text(c, "text", &c.name)
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Same easing curves and sliced easing range as the existing project format.
pub fn transform_at(c: &Clip, frame: u64) -> [f64; 4] {
    let properties = [("x", 0.0), ("y", 0.0), ("scale", 1.0), ("opacity", 1.0)];
    let base = properties.map(|(k, default)| number(c, k, default));
    let Some(keys) = c.extra.get("keyframes").and_then(Value::as_array) else {
        return base;
    };
    let mut keys: Vec<_> = keys
        .iter()
        .filter(|k| k["frame"].as_u64().is_some())
        .collect();
    keys.sort_by_key(|k| k["frame"].as_u64().unwrap());
    if keys.is_empty() {
        return base;
    }
    let next = keys
        .iter()
        .find(|k| k["frame"].as_u64().unwrap() >= frame)
        .copied()
        .unwrap_or(keys[keys.len() - 1]);
    let prev = keys
        .iter()
        .rev()
        .find(|k| k["frame"].as_u64().unwrap() <= frame)
        .copied()
        .unwrap_or(keys[0]);
    let (a, b) = (
        prev["frame"].as_u64().unwrap(),
        next["frame"].as_u64().unwrap(),
    );
    let t = if a == b {
        0.0
    } else {
        (frame.saturating_sub(a) as f64 / (b - a) as f64).clamp(0.0, 1.0)
    };
    let curve = |x: f64| match prev["easing"].as_str().unwrap_or("linear") {
        "ease-in" => x * x,
        "ease-out" => 1.0 - (1.0 - x).powi(2),
        "ease-in-out" => x * x * (3.0 - 2.0 * x),
        _ => x,
    };
    let from = prev["easingRange"][0].as_f64().unwrap_or(0.0);
    let to = prev["easingRange"][1].as_f64().unwrap_or(1.0);
    let span = curve(to) - curve(from);
    let progress = if span > 1e-12 {
        (curve(from + (to - from) * t) - curve(from)) / span
    } else {
        t
    };
    properties.map(|(k, default)| {
        let from = prev[k].as_f64().unwrap_or(default);
        let to = next[k].as_f64().unwrap_or(default);
        from + (to - from) * progress
    })
}

pub fn slice_keyframes(c: &Clip, from: u64, to: u64) -> Result<Vec<Value>> {
    let Some(keys) = c.extra.get("keyframes").and_then(Value::as_array) else {
        return Ok(vec![]);
    };
    if keys.is_empty() {
        return Ok(vec![]);
    }
    for k in keys {
        if k["frame"].as_u64().is_none()
            || ["x", "y", "scale", "opacity"]
                .iter()
                .any(|prop| k[*prop].as_f64().is_none())
        {
            return Err("關鍵影格資料不完整".into());
        }
    }
    let mut keys: Vec<_> = keys.iter().collect();
    keys.sort_by_key(|k| k["frame"].as_u64().unwrap());
    let first = keys[0]["frame"].as_u64().unwrap();
    let last = keys[keys.len() - 1]["frame"].as_u64().unwrap();
    let mut points: Vec<_> = keys
        .iter()
        .map(|k| k["frame"].as_u64().unwrap())
        .filter(|f| *f >= from && *f <= to)
        .collect();
    if from > first && !points.contains(&from) {
        points.insert(0, from);
    }
    if to < last && to > first && !points.contains(&to) {
        points.push(to);
    }
    if points.is_empty() {
        points.push(from);
    }
    let mut output = vec![];
    for (i, at) in points.iter().copied().enumerate() {
        let [x, y, scale, opacity] = transform_at(c, at);
        let mut key = json!({"frame":at-from,"x":x,"y":y,"scale":scale,"opacity":opacity});
        if let Some(pair) = keys.windows(2).find(|pair| {
            pair[0]["frame"].as_u64().unwrap() <= at && pair[1]["frame"].as_u64().unwrap() > at
        }) {
            let a = pair[0];
            let b = pair[1];
            let easing = a["easing"].as_str().unwrap_or("linear");
            if easing != "linear" && i + 1 < points.len() {
                let lo = a["easingRange"][0].as_f64().unwrap_or(0.0);
                let hi = a["easingRange"][1].as_f64().unwrap_or(1.0);
                let af = a["frame"].as_u64().unwrap();
                let bf = b["frame"].as_u64().unwrap();
                let range = |f: u64| {
                    lo + (hi - lo)
                        * ((f.saturating_sub(af)) as f64 / (bf - af) as f64).clamp(0.0, 1.0)
                };
                key["easing"] = json!(easing);
                key["easingRange"] = json!([range(at), range(points[i + 1])]);
            }
        }
        output.push(key);
    }
    Ok(output)
}

pub fn trim_clip(
    p: &mut Project,
    id: Uuid,
    left: bool,
    delta: i64,
    media: &[crate::storage::MediaRecord],
) -> Result<()> {
    crate::selection::trim(p, &[id], left, delta, media)
}
pub(crate) fn trim_single(
    p: &mut Project,
    id: Uuid,
    left: bool,
    delta: i64,
    media: &[crate::storage::MediaRecord],
) -> Result<()> {
    let mut next = p.clone();
    let index = next
        .clips
        .iter()
        .position(|c| c.id == id)
        .ok_or("片段不存在")?;
    let c = &next.clips[index];
    if next.tracks.iter().any(|t| t.id == c.track_id && t.locked) {
        return Err("請先解鎖軌道".into());
    }
    if c.extra.contains_key("groupId") || c.extra.contains_key("linkId") {
        return Err("請先解除群組或連動".into());
    }
    let source = media
        .iter()
        .find(|m| Some(m.id) == c.media_id && m.kind != "image");
    let before = next
        .clips
        .iter()
        .filter(|x| x.track_id == c.track_id && x.id != id && x.start < c.start)
        .map(|x| x.start + x.duration)
        .max()
        .unwrap_or(0);
    let after = next
        .clips
        .iter()
        .filter(|x| x.track_id == c.track_id && x.id != id && x.start >= c.start)
        .map(|x| x.start)
        .min()
        .unwrap_or(86400 * p.fps as u64);
    let (low, high) = if left {
        (
            (before as i64 - c.start as i64).max(
                source
                    .map(|_| -(c.source_in / c.speed * p.fps as f64).floor() as i64)
                    .unwrap_or(-(c.start as i64)),
            ),
            c.duration as i64 - 1,
        )
    } else {
        let max = source
            .map(|m| {
                ((m.duration - c.source_in) / c.speed * p.fps as f64)
                    .floor()
                    .max(1.0) as u64
            })
            .unwrap_or(86400 * p.fps as u64 - c.start);
        (
            1 - c.duration as i64,
            (max as i64 - c.duration as i64).min(after as i64 - c.start as i64 - c.duration as i64),
        )
    };
    if low > high {
        return Err("片段無法在此處裁切".into());
    }
    let d = delta.clamp(low, high);
    let mut value = c.clone();
    if left {
        value.start = (c.start as i64 + d) as u64;
        value.duration = (c.duration as i64 - d) as u64;
        if source.is_some() {
            value.source_in = (c.source_in + d as f64 / p.fps as f64 * c.speed).max(0.0);
        }
        let keys = if d >= 0 {
            slice_keyframes(c, d as u64, c.duration)?
        } else {
            slice_keyframes(c, 0, c.duration)?
                .into_iter()
                .map(|mut k| {
                    k["frame"] = json!(k["frame"].as_u64().unwrap() + d.unsigned_abs());
                    k
                })
                .collect()
        };
        value.extra.insert("keyframes".into(), json!(keys));
        if let Some(k) = value
            .extra
            .get_mut("karaoke")
            .and_then(Value::as_object_mut)
        {
            let offset = k.get("offset").and_then(Value::as_i64).unwrap_or(0);
            k.insert("offset".into(), json!(offset + d));
        }
    } else {
        value.duration = (c.duration as i64 + d) as u64;
        value.extra.insert(
            "keyframes".into(),
            json!(slice_keyframes(c, 0, value.duration)?),
        );
    }
    next.clips[index] = value;
    next.validate()?;
    *p = next;
    Ok(())
}
pub fn dissolve(p: &mut Project, id: Uuid) -> Result<()> {
    let current = p
        .clips
        .iter()
        .find(|c| c.id == id)
        .ok_or("片段不存在")?
        .clone();
    if p.tracks
        .iter()
        .any(|t| t.id == current.track_id && t.locked)
    {
        return Err("請先解鎖軌道".into());
    }
    if current.extra.contains_key("groupId") || current.extra.contains_key("linkId") {
        return Err("請先解除群組或連動".into());
    }
    let prev = p
        .clips
        .iter()
        .filter(|c| c.track_id == current.track_id && c.start < current.start)
        .max_by_key(|c| c.start)
        .ok_or("交叉溶解需要同軌的前一個片段")?
        .clone();
    let fade = (p.fps as u64 / 2)
        .min(current.duration / 2)
        .min(prev.duration / 2);
    if fade == 0 {
        return Err("片段太短，無法交叉溶解".into());
    }
    let mut next = p.clone();
    next.clips.retain(|c| c.id != id);
    let mut c = current;
    c.start = prev.start + prev.duration - fade;
    c.extra.insert("fadeIn".into(), json!(fade));
    if let Some(c) = next.clips.iter_mut().find(|c| c.id == prev.id) {
        c.extra.insert("fadeOut".into(), json!(0));
    }
    insert_clip(&mut next, c)?;
    *p = next;
    Ok(())
}

pub fn upsert_keyframe(c: &mut Clip, frame: u64, pose: [f64; 4]) {
    let mut keys = c
        .extra
        .get("keyframes")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let frame = frame.min(c.duration);
    let mut key = keys
        .iter()
        .find(|k| k["frame"].as_u64() == Some(frame))
        .cloned()
        .unwrap_or(json!({"frame":frame}));
    for (name, value) in ["x", "y", "scale", "opacity"].into_iter().zip(pose) {
        key[name] = json!(value);
    }
    keys.retain(|k| k["frame"].as_u64() != Some(frame));
    keys.push(key);
    keys.sort_by_key(|k| k["frame"].as_u64().unwrap_or(0));
    c.extra.insert("keyframes".into(), json!(keys));
}
/// Apply inspector fields while preserving linked timing and track-wide text style.
pub fn patch_clip(
    p: &mut Project,
    value: Clip,
    media: &[crate::storage::MediaRecord],
    frame: u64,
) -> Result<()> {
    let original = p
        .clips
        .iter()
        .find(|c| c.id == value.id)
        .ok_or("片段不存在")?
        .clone();
    let mut next = p.clone();
    if next
        .tracks
        .iter()
        .any(|t| t.id == original.track_id && t.locked)
    {
        return Err("請先解鎖軌道".into());
    }
    if value.start != original.start {
        crate::selection::move_by(
            &mut next,
            &[value.id],
            value.start as i64 - original.start as i64,
        )?;
    }
    if value.duration != original.duration && value.speed == original.speed {
        crate::selection::trim(
            &mut next,
            &[value.id],
            false,
            value.duration as i64 - original.duration as i64,
            media,
        )?;
    }
    if value.speed != original.speed {
        if !(0.25..=4.0).contains(&value.speed) {
            return Err("速度需介於 0.25–4 倍".into());
        }
        let link = original.extra.get("linkId").and_then(Value::as_str);
        let mut changed = vec![];
        for c in &mut next.clips {
            if c.id != value.id
                && !(link.is_some() && c.extra.get("linkId").and_then(Value::as_str) == link)
            {
                continue;
            }
            if next.tracks.iter().any(|t| t.id == c.track_id && t.locked) {
                return Err("連動片段包含鎖定軌道".into());
            }
            let ratio = c.speed / value.speed;
            c.speed = value.speed;
            c.duration = (c.duration as f64 * ratio).round().max(1.0) as u64;
            if let Some(keys) = c.extra.get_mut("keyframes").and_then(Value::as_array_mut) {
                for k in keys {
                    if let Some(f) = k["frame"].as_f64() {
                        k["frame"] = json!((f * ratio).round() as u64);
                    }
                }
            }
            changed.push(c.clone());
        }
        let ids: std::collections::HashSet<_> = changed.iter().map(|c| c.id).collect();
        next.clips.retain(|c| !ids.contains(&c.id));
        for c in changed {
            let previous = c.track_id.clone();
            place_clip(&mut next, c, Some(&previous))?;
        }
    }
    let target = next.clips.iter_mut().find(|c| c.id == value.id).unwrap();
    target.volume = value.volume;
    target.name = value.name.clone();
    target.source_in = value.source_in;
    // Only replace changed extras so timing edits retain sliced/rescaled keyframes.
    for (key, v) in &value.extra {
        if original.extra.get(key) != Some(v) {
            target.extra.insert(key.clone(), v.clone());
        }
    }
    for key in original.extra.keys() {
        if !value.extra.contains_key(key) {
            target.extra.remove(key);
        }
    }
    if original.kind == "text" && original.extra.get("text") != value.extra.get("text") {
        if let Some(k) = target
            .extra
            .get_mut("karaoke")
            .and_then(Value::as_object_mut)
        {
            k.insert("enabled".into(), json!(false));
        }
    }
    let pose_keys = ["x", "y", "scale", "opacity"];
    if original.kind != "text"
        && value.extra.get("keyframes") == original.extra.get("keyframes")
        && original
            .extra
            .get("keyframes")
            .and_then(Value::as_array)
            .is_some_and(|k| !k.is_empty())
        && pose_keys
            .iter()
            .any(|key| value.extra.get(*key) != original.extra.get(*key))
    {
        let relative = frame.saturating_sub(target.start).min(target.duration);
        let mut pose = transform_at(target, relative);
        for (i, key) in pose_keys.iter().enumerate() {
            if value.extra.get(*key) != original.extra.get(*key) {
                pose[i] = number(&value, key, pose[i]);
            }
        }
        upsert_keyframe(target, relative, pose);
    }
    if original.kind == "text" {
        let mut style: Extra = TEXT_STYLE_KEYS
            .iter()
            .copied()
            .filter(|key| value.extra.get(*key) != original.extra.get(*key))
            .filter_map(|key| value.extra.get(key).map(|v| (key.into(), v.clone())))
            .collect();
        if original.extra.get("text") == value.extra.get("text") {
            let mut k = serde_json::Map::new();
            for key in ["enabled", "color"] {
                let old = original.extra.get("karaoke").and_then(|v| v.get(key));
                if let Some(v) = value.extra.get("karaoke").and_then(|v| v.get(key)) {
                    if old != Some(v) {
                        k.insert(key.into(), v.clone());
                    }
                }
            }
            if !k.is_empty() {
                style.insert("karaoke".into(), Value::Object(k));
            }
        }
        let reset = value
            .extra
            .get("keyframes")
            .is_some_and(|v| v.as_array().is_some_and(Vec::is_empty))
            && original
                .extra
                .get("keyframes")
                .is_some_and(|v| v.as_array().is_some_and(|a| !a.is_empty()));
        let track = target.track_id.clone();
        for c in next
            .clips
            .iter_mut()
            .filter(|c| c.kind == "text" && c.track_id == track)
        {
            apply_text_style(c, &style, reset);
        }
        if !style.is_empty() {
            if let Some(t) = next.tracks.iter_mut().find(|t| t.id == track) {
                let values = t
                    .extra
                    .entry("textStyle".into())
                    .or_insert(json!({}))
                    .as_object_mut()
                    .ok_or("文字樣式格式錯誤")?;
                for (key, value) in style {
                    if key == "karaoke" {
                        let k = values
                            .entry(key)
                            .or_insert(json!({}))
                            .as_object_mut()
                            .ok_or("逐字樣式格式錯誤")?;
                        k.extend(value.as_object().unwrap().clone());
                    } else {
                        values.insert(key, value);
                    }
                }
            }
        }
    }
    if value.track_id != original.track_id {
        let index = next
            .clips
            .iter()
            .position(|c| c.id == value.id)
            .ok_or("片段不存在")?;
        let mut c = next.clips.remove(index);
        c.track_id = value.track_id.clone();
        insert_clip(&mut next, c)?;
    }
    next.validate()?;
    *p = next;
    Ok(())
}
pub fn add_track(p: &mut Project, kind: &str, name: &str) -> Result<String> {
    if p.tracks.len() >= 32 || !["video", "audio", "text", "effect"].contains(&kind) {
        return Err("不支援的軌道類型，或已達 32 條軌道上限".into());
    }
    let id = uuid::Uuid::new_v4().to_string();
    p.tracks.insert(
        0,
        crate::project::Track {
            id: id.clone(),
            name: name.into(),
            kind: kind.into(),
            locked: false,
            hidden: false,
            muted: false,
            extra: Default::default(),
        },
    );
    Ok(id)
}

pub const TEXT_STYLE_KEYS: &[&str] = &[
    "fontId",
    "fontSize",
    "color",
    "textOutline",
    "x",
    "y",
    "scale",
    "rotation",
    "opacity",
    "flipX",
    "flipY",
    "fit",
    "crop",
];

pub fn apply_text_style(c: &mut Clip, style: &Extra, reset_keys: bool) {
    if c.kind != "text" {
        return;
    }
    for key in TEXT_STYLE_KEYS {
        if let Some(value) = style.get(*key) {
            c.extra.insert((*key).into(), value.clone());
        }
    }
    if let Some(k) = style.get("karaoke").and_then(Value::as_object) {
        let target = c.extra.entry("karaoke".into()).or_insert(json!({}));
        if let Some(target) = target.as_object_mut() {
            for key in ["enabled", "color"] {
                if let Some(v) = k.get(key) {
                    target.insert(key.into(), v.clone());
                }
            }
        }
    }
    if reset_keys {
        c.extra.insert("keyframes".into(), json!([]));
    } else if let Some(keys) = c.extra.get_mut("keyframes").and_then(Value::as_array_mut) {
        for k in keys {
            for key in ["x", "y", "scale", "opacity"] {
                if let Some(v) = style.get(key) {
                    k[key] = v.clone();
                }
            }
        }
    }
}

pub fn move_marker(p: &mut Project, id: &str, delta: i64) -> Result<()> {
    let marker = p
        .extra
        .get("markers")
        .and_then(|v| v.as_array())
        .and_then(|v| v.iter().find(|m| m["id"] == id))
        .cloned()
        .ok_or("標記不存在")?;
    let clip = marker["sourceClipId"]
        .as_str()
        .and_then(|id| p.clips.iter().find(|c| c.id.to_string() == id));
    let original = if let Some(c) = clip {
        c.start as i64
            + ((marker["sourceTime"].as_f64().unwrap_or(c.source_in) - c.source_in) / c.speed
                * p.fps as f64)
                .round() as i64
    } else {
        marker["frame"].as_i64().unwrap_or(0)
    };
    let frame = (original + delta).clamp(
        clip.map(|c| c.start as i64).unwrap_or(0),
        clip.map(|c| (c.start + c.duration - 1) as i64)
            .unwrap_or(86400 * p.fps as i64),
    );
    let source =
        clip.map(|c| c.source_in + (frame - c.start as i64) as f64 / p.fps as f64 * c.speed);
    let m = p
        .extra
        .get_mut("markers")
        .and_then(|v| v.as_array_mut())
        .and_then(|v| v.iter_mut().find(|m| m["id"] == id))
        .unwrap();
    m["frame"] = json!(frame);
    if let Some(source) = source {
        m["sourceTime"] = json!(source);
    }
    Ok(())
}
