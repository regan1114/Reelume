use crate::{
    editing,
    project::{Extra, Project, Result},
};
use serde_json::json;
use std::collections::HashSet;
use unicode_segmentation::UnicodeSegmentation;
use uuid::Uuid;
#[derive(Default)]
pub struct Options {
    pub find: String,
    pub replace: String,
    pub punctuation: String,
    pub line_length: usize,
    pub style: Option<Extra>,
}
pub fn wrap(text: &str, limit: usize) -> String {
    if limit == 0 {
        return text.into();
    }
    text.split('\n')
        .flat_map(|line| {
            let mut chars: Vec<_> = line.graphemes(true).collect();
            let mut lines = vec![];
            while chars.len() > limit {
                let at = (limit / 2 + 1..=limit)
                    .rev()
                    .find(|i| chars[*i].chars().all(char::is_whitespace))
                    .unwrap_or(limit);
                lines.push(chars.drain(..at).collect::<String>().trim_end().to_string());
                while chars.first() == Some(&" ") {
                    chars.remove(0);
                }
            }
            lines.push(chars.concat());
            lines
        })
        .collect::<Vec<_>>()
        .join("\n")
}
pub fn apply(p: &mut Project, ids: &[Uuid], options: &Options) -> Result<()> {
    if options.line_length > 80 {
        return Err("每行字數需介於 0–80".into());
    }
    let selected: HashSet<_> = ids.iter().copied().collect();
    let mut next = p.clone();
    let mut tracks = HashSet::new();
    for c in &mut next.clips {
        if c.kind != "text"
            || !selected.contains(&c.id)
            || next.tracks.iter().any(|t| t.id == c.track_id && t.locked)
        {
            continue;
        }
        tracks.insert(c.track_id.clone());
        let original = editing::text(c, "text", &c.name);
        let mut value = if options.find.is_empty() {
            original.to_string()
        } else {
            original.replace(&options.find, &options.replace)
        };
        if options.punctuation == "remove" {
            use unicode_general_category::{GeneralCategory::*, get_general_category};
            value.retain(|c| {
                !matches!(
                    get_general_category(c),
                    ClosePunctuation
                        | ConnectorPunctuation
                        | DashPunctuation
                        | FinalPunctuation
                        | InitialPunctuation
                        | OpenPunctuation
                        | OtherPunctuation
                )
            });
        } else if options.punctuation == "traditional" {
            value = value
                .chars()
                .map(|c| match c {
                    ',' => '，',
                    '.' => '。',
                    '?' => '？',
                    '!' => '！',
                    ':' => '：',
                    ';' => '；',
                    '(' => '（',
                    ')' => '）',
                    _ => c,
                })
                .collect();
        }
        value = wrap(&value, options.line_length);
        if value.trim().is_empty() {
            return Err("取代後字幕沒有文字，請調整條件".into());
        }
        if value != original {
            c.name = value.replace('\n', " ").chars().take(30).collect();
            c.extra.insert("text".into(), json!(value));
            if let Some(k) = c.extra.get_mut("karaoke").and_then(|v| v.as_object_mut()) {
                k.insert("words".into(), json!([]));
                k.insert("enabled".into(), json!(false));
                k.insert("offset".into(), json!(0));
            }
        }
    }
    if let Some(style) = &options.style {
        for c in &mut next.clips {
            if c.kind == "text" && tracks.contains(&c.track_id) {
                editing::apply_text_style(c, style, false);
            }
        }
        for t in &mut next.tracks {
            if tracks.contains(&t.id) {
                let values = t
                    .extra
                    .entry("textStyle".into())
                    .or_insert(json!({}))
                    .as_object_mut()
                    .ok_or("文字樣式格式錯誤")?;
                values.extend(style.clone());
            }
        }
    }
    next.validate()?;
    *p = next;
    Ok(())
}

pub fn merge(p: &mut Project, ids: &[Uuid]) -> Result<Uuid> {
    let mut clips: Vec<_> = p
        .clips
        .iter()
        .filter(|c| ids.contains(&c.id))
        .cloned()
        .collect();
    clips.sort_by_key(|c| c.start);
    if clips.len() < 2
        || clips.iter().any(|c| {
            c.kind != "text"
                || c.track_id != clips[0].track_id
                || p.tracks.iter().any(|t| t.id == c.track_id && t.locked)
        })
    {
        return Err("請選取同一條未鎖定軌道上的多個文字片段".into());
    }
    let mut c = clips[0].clone();
    let end = clips.iter().map(|c| c.start + c.duration).max().unwrap();
    c.duration = end - c.start;
    let text = clips
        .iter()
        .map(|c| editing::text(c, "text", &c.name))
        .collect::<Vec<_>>()
        .join("\n");
    c.extra.insert("text".into(), json!(text));
    c.name = text.chars().take(120).collect();
    c.extra.remove("karaoke");
    c.extra.remove("keyframes");
    let id = c.id;
    let mut next = p.clone();
    next.clips.retain(|c| !ids.contains(&c.id));
    editing::insert_clip(&mut next, c)?;
    next.validate()?;
    *p = next;
    Ok(id)
}
