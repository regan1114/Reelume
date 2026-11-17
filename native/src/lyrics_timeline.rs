//! Seconds-based interchange compatible with the archived desktop application.
use crate::{
    editing,
    project::{Clip, Project, Result},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashSet;
#[derive(Serialize, Deserialize)]
pub struct Timeline {
    pub version: String,
    pub duration: f64,
    pub mode: String,
    pub segments: Vec<Segment>,
    #[serde(default)]
    pub unmatched: Vec<Value>,
}
#[derive(Serialize, Deserialize)]
pub struct Segment {
    pub id: u64,
    pub start: f64,
    pub end: f64,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confidence: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub words: Option<Vec<Word>>,
}
#[derive(Serialize, Deserialize)]
pub struct Word {
    pub text: String,
    pub start: f64,
    pub end: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confidence: Option<f64>,
}
impl Timeline {
    pub fn validate(&self) -> Result<()> {
        let fail = || "歌詞 Timeline JSON 格式或時間無效".to_string();
        if self.version != "1.0.0"
            || !self.duration.is_finite()
            || self.duration < 0.0
            || !["auto_recognition", "known_lyrics", "hybrid", "import"]
                .contains(&self.mode.as_str())
            || self.unmatched.len() > 12000
        {
            return Err(fail());
        }
        let score = |v: Option<f64>| v.is_none_or(|v| v.is_finite() && (0.0..=1.0).contains(&v));
        let mut ids = HashSet::new();
        let mut previous = 0.0;
        for s in &self.segments {
            if s.id == 0
                || !ids.insert(s.id)
                || !s.start.is_finite()
                || !s.end.is_finite()
                || s.start < previous
                || s.end <= s.start
                || s.end > self.duration
                || !score(s.confidence)
            {
                return Err(fail());
            }
            previous = s.start;
            if let Some(words) = &s.words {
                let mut end = s.start;
                let mut text = String::new();
                if words.is_empty() {
                    return Err(fail());
                }
                for w in words {
                    if w.text.is_empty()
                        || !w.start.is_finite()
                        || !w.end.is_finite()
                        || w.start < end
                        || w.end <= w.start
                        || w.end > s.end
                        || !score(w.confidence)
                    {
                        return Err(fail());
                    }
                    end = w.end;
                    text.push_str(&w.text);
                }
                if text != s.text {
                    return Err(fail());
                }
            }
        }
        for line in &self.unmatched {
            let id = line["id"].as_u64().ok_or_else(fail)?;
            if id == 0
                || !ids.insert(id)
                || line["text"]
                    .as_str()
                    .is_none_or(|s| s.is_empty() || s.chars().count() > 12000)
                || line["reason"]
                    .as_str()
                    .is_none_or(|s| s.is_empty() || s.chars().count() > 1000)
            {
                return Err(fail());
            }
            for k in ["start", "end"] {
                if let Some(v) = line.get(k) {
                    if v.as_f64()
                        .is_none_or(|v| !v.is_finite() || !(0.0..=86400.0).contains(&v))
                    {
                        return Err(fail());
                    }
                }
            }
        }
        Ok(())
    }
    pub fn clips(&self, p: &Project) -> Result<Vec<Clip>> {
        self.validate()?;
        let track = p
            .tracks
            .iter()
            .find(|t| t.kind == "text" && !t.locked)
            .ok_or("請先建立或解鎖文字軌道")?;
        self.segments.iter().map(|s|{let start=(s.start*p.fps as f64).round()as u64;let end=(s.end*p.fps as f64).round()as u64;if end<=start{return Err("字幕短於一個影格".into());}let mut c=editing::new_clip("text",&track.id,start,end-start,&s.text);c.extra.insert("text".into(),json!(s.text));c.extra.insert("captionType".into(),json!("lyrics"));c.extra.insert("y".into(),json!(0.35));if let Some(words)=&s.words {let words:Vec<_>=words.iter().map(|w|json!({"text":w.text,"start":(w.start*p.fps as f64).round()as i64-start as i64,"end":(w.end*p.fps as f64).round()as i64-start as i64})).collect();let value=json!(words);if !crate::karaoke::valid(&value,&s.text){return Err("逐字時間短於影格精度".into());}c.extra.insert("karaoke".into(),json!({"enabled":true,"color":"#ffe27a","offset":0,"source":"import","words":value}));}Ok(c)}).collect()
    }
    pub fn from_clips(clips: &[Clip], fps: u32, pending: &[Value]) -> Self {
        let mut clips: Vec<_> = clips.iter().filter(|c| c.kind == "text").collect();
        clips.sort_by_key(|c| c.start);
        let segments: Vec<_> = clips
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let words = if crate::raster::has_karaoke(c) {
                    let k = &c.extra["karaoke"];
                    let offset = k["offset"].as_i64().unwrap_or(0);
                    Some(
                        k["words"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .map(|w| Word {
                                text: w["text"].as_str().unwrap_or("").into(),
                                start: (c.start as i64 + w["start"].as_i64().unwrap_or(0) - offset)
                                    as f64
                                    / fps as f64,
                                end: (c.start as i64 + w["end"].as_i64().unwrap_or(0) - offset)
                                    as f64
                                    / fps as f64,
                                confidence: None,
                            })
                            .collect::<Vec<_>>(),
                    )
                } else {
                    None
                };
                Segment {
                    id: i as u64 + 1,
                    start: c.start as f64 / fps as f64,
                    end: (c.start + c.duration) as f64 / fps as f64,
                    text: editing::text(c, "text", &c.name).into(),
                    confidence: None,
                    words: words.filter(|words| {
                        words.iter().all(|w| {
                            w.start >= c.start as f64 / fps as f64
                                && w.end <= (c.start + c.duration) as f64 / fps as f64
                        })
                    }),
                }
            })
            .collect();
        let unmatched = pending
            .iter()
            .enumerate()
            .map(|(i, v)| {
                let mut v = v.clone();
                v["id"] = json!(segments.len() + i + 1);
                if v["reason"].as_str().is_none() {
                    v["reason"] = json!("待校時");
                }
                v
            })
            .collect();
        let duration = segments.iter().map(|s| s.end).fold(0.0, f64::max);
        Self {
            version: "1.0.0".into(),
            mode: "import".into(),
            duration,
            segments,
            unmatched,
        }
    }
}
