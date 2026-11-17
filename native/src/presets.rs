use crate::{
    editing,
    project::{Clip, Extra, Result},
};
use serde_json::{Value, json};
pub fn capture(c: &Clip, fps: u32) -> Value {
    let visual = [
        "x",
        "y",
        "scale",
        "rotation",
        "opacity",
        "flipX",
        "flipY",
        "fit",
        "crop",
        "fadeIn",
        "fadeOut",
        "brightness",
        "contrast",
        "saturation",
        "blur",
        "chroma",
        "chromaColor",
        "chromaSimilarity",
        "keyframes",
    ];
    let audio = ["audioFadeIn", "audioFadeOut", "denoise"];
    let mut settings = Extra::new();
    if c.kind != "audio" {
        for key in visual {
            if let Some(value) = c.extra.get(key) {
                settings.insert(key.into(), value.clone());
            }
        }
    }
    if ["audio", "video"].contains(&c.kind.as_str()) {
        settings.insert("speed".into(), json!(c.speed));
        settings.insert("volume".into(), json!(c.volume));
        for key in audio {
            if let Some(value) = c.extra.get(key) {
                settings.insert(key.into(), value.clone());
            }
        }
    }
    let keys: &[&str] = match c.kind.as_str() {
        "text" => &["fontId", "fontSize", "color", "textOutline"],
        "shape" => &["color", "shape"],
        "effect" => &["effects"],
        _ => &[],
    };
    for key in keys {
        if let Some(value) = c.extra.get(*key) {
            settings.insert((*key).into(), value.clone());
        }
    }
    if c.kind == "text" {
        if let Some(k) = c.extra.get("karaoke") {
            settings.insert(
                "karaoke".into(),
                json!({"enabled":k["enabled"],"color":k["color"]}),
            );
        }
    }
    json!({"id":c.id,"kind":c.kind,"name":c.name,"fps":fps,"settings":settings})
}
pub fn apply(preset: &Value, c: &Clip, fps: u32) -> Result<Clip> {
    if preset["kind"] != c.kind {
        return Err("請選取相同類型的片段".into());
    }
    let settings = preset["settings"].as_object().ok_or("片段設定格式錯誤")?;
    let old_fps = preset["fps"]
        .as_u64()
        .filter(|f| *f > 0)
        .ok_or("設定影格率錯誤")?;
    let mut result = c.clone();
    if let Some(speed) = settings.get("speed").and_then(Value::as_f64) {
        result.speed = speed;
    }
    if let Some(volume) = settings.get("volume").and_then(Value::as_f64) {
        result.volume = volume;
    }
    let duration = (c.duration as f64 * c.speed / result.speed)
        .round()
        .max(1.0) as u64;
    for (key, value) in settings {
        if ["speed", "volume"].contains(&key.as_str()) {
            continue;
        }
        if key == "karaoke" {
            if let Some(k) = result
                .extra
                .entry("karaoke".into())
                .or_insert(json!({}))
                .as_object_mut()
            {
                for key in ["enabled", "color"] {
                    if let Some(v) = value.get(key) {
                        k.insert(key.into(), v.clone());
                    }
                }
            }
            continue;
        }
        let value = if ["fadeIn", "fadeOut", "audioFadeIn", "audioFadeOut"].contains(&key.as_str())
        {
            json!(
                (value.as_f64().unwrap_or(0.0) * fps as f64 / old_fps as f64)
                    .round()
                    .min(duration as f64) as u64
            )
        } else {
            value.clone()
        };
        result.extra.insert(key.clone(), value);
    }
    if let Some(keys) = result
        .extra
        .get_mut("keyframes")
        .and_then(Value::as_array_mut)
    {
        let mut unique = std::collections::BTreeMap::new();
        for mut k in std::mem::take(keys) {
            let frame = (k["frame"].as_f64().unwrap_or(0.0) * fps as f64 / old_fps as f64)
                .round()
                .clamp(0.0, duration.saturating_sub(1) as f64) as u64;
            k["frame"] = json!(frame);
            unique.insert(frame, k);
        }
        *keys = unique.into_values().collect();
    }
    let _ = editing::slice_keyframes(&result, 0, result.duration)?;
    Ok(result)
}

pub fn remember(
    before: &crate::project::Project,
    after: &crate::project::Project,
    media: &[crate::storage::MediaRecord],
    prefs: &mut crate::workspace::Preferences,
) {
    let previous: std::collections::HashMap<_, _> =
        before.clips.iter().map(|c| (c.id, c)).collect();
    for c in &after.clips {
        let Some(old) = previous.get(&c.id) else {
            continue;
        };
        let mut record = capture(c, after.fps);
        record["projectId"] = json!(after.id);
        if capture(old, before.fps)["settings"] != record["settings"] {
            let values = prefs.extra.entry("clipPresets".into()).or_insert(json!([]));
            if let Some(values) = values.as_array_mut() {
                values.retain(|v| {
                    v["id"] != record["id"]
                        || (!v["projectId"].is_null() && v["projectId"] != record["projectId"])
                });
                values.insert(0, record);
                values.truncate(50);
            }
        }
        if c.kind == "text" {
            for key in editing::TEXT_STYLE_KEYS {
                if c.extra.get(*key) != old.extra.get(*key) {
                    if let Some(v) = c.extra.get(*key) {
                        prefs.text_style.insert((*key).into(), v.clone());
                    }
                }
            }
            if let Some(color) = c.extra.get("karaoke").and_then(|k| k.get("color")) {
                if old.extra.get("karaoke").and_then(|k| k.get("color")) != Some(color) {
                    prefs
                        .text_style
                        .insert("karaoke".into(), json!({"color":color}));
                }
            }
        }
        if c.extra.get("logo") == Some(&json!(true))
            && ["x", "y", "scale", "position"]
                .iter()
                .any(|key| c.extra.get(*key) != old.extra.get(*key))
        {
            for key in ["x", "y", "scale"] {
                if let Some(v) = c.extra.get(key) {
                    if old.extra.get(key) != Some(v) {
                        prefs.logo_style.insert(key.into(), v.clone());
                    }
                }
            }
            if let Some(m) = media.iter().find(|m| Some(m.id) == c.media_id) {
                let position = if c.extra.get("position").and_then(|v| v.as_str()) == Some("custom")
                {
                    "custom"
                } else {
                    crate::logos::position(after, m, &c.extra)
                };
                prefs.logo_style.insert("position".into(), json!(position));
            }
        }
    }
}
