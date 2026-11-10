use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};
use uuid::Uuid;

pub type Result<T> = std::result::Result<T, String>;
pub type Extra = BTreeMap<String, Value>;
fn one() -> f64 {
    1.0
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Track {
    pub id: String,
    pub name: String,
    pub kind: String,
    #[serde(default)]
    pub locked: bool,
    #[serde(default)]
    pub hidden: bool,
    #[serde(default)]
    pub muted: bool,
    #[serde(flatten)]
    pub extra: Extra,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Clip {
    pub id: Uuid,
    pub track_id: String,
    pub kind: String,
    pub name: String,
    pub start: u64,
    pub duration: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_id: Option<Uuid>,
    #[serde(default)]
    pub source_in: f64,
    #[serde(default = "one")]
    pub speed: f64,
    #[serde(default = "one")]
    pub volume: f64,
    #[serde(flatten)]
    pub extra: Extra,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub version: u32,
    pub id: Uuid,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub tracks: Vec<Track>,
    pub clips: Vec<Clip>,
    #[serde(default)]
    pub media_ids: Vec<Uuid>,
    #[serde(default)]
    pub logo_media_ids: Vec<Uuid>,
    #[serde(flatten)]
    pub extra: Extra,
}
impl Default for Project {
    fn default() -> Self {
        Self {
            version: 1,
            id: Uuid::new_v4(),
            name: "新專案".into(),
            width: 1920,
            height: 1080,
            fps: 30,
            tracks: [
                ("text", "文字與字幕", "text"),
                ("main", "影片與圖片", "video"),
                ("music", "人聲與音樂", "audio"),
            ]
            .into_iter()
            .map(|(id, name, kind)| Track {
                id: id.into(),
                name: name.into(),
                kind: kind.into(),
                locked: false,
                hidden: false,
                muted: false,
                extra: Extra::new(),
            })
            .collect(),
            clips: vec![],
            media_ids: vec![],
            logo_media_ids: vec![],
            extra: BTreeMap::from([("background".into(), json!("#101418"))]),
        }
    }
}
impl Project {
    pub fn validate(&self) -> Result<()> {
        if self.version != 1 {
            return Err("不支援的專案版本".into());
        }
        if ![24, 25, 30, 50, 60].contains(&self.fps) {
            return Err("不支援的影格率".into());
        }
        if self.name.trim().is_empty() || self.name.chars().count() > 120 {
            return Err("專案名稱需為 1–120 字".into());
        }
        if [self.width, self.height]
            .iter()
            .any(|n| !(160..=4096).contains(n) || n % 2 != 0)
        {
            return Err("畫布尺寸需為 160–4096 的偶數".into());
        }
        if self.tracks.is_empty() || self.tracks.len() > 32 || self.clips.len() > 20_000 {
            return Err("軌道或片段數量超出限制".into());
        }
        let mut ids = HashSet::new();
        for t in &self.tracks {
            if t.id.is_empty()
                || !ids.insert(&t.id)
                || !["video", "audio", "text", "effect"].contains(&t.kind.as_str())
            {
                return Err("軌道無效或 ID 重複".into());
            }
        }
        let mut ids = HashSet::new();
        for c in &self.clips {
            let track = self
                .tracks
                .iter()
                .find(|t| t.id == c.track_id)
                .ok_or("片段所屬軌道不存在")?;
            if !ids.insert(c.id)
                || c.duration == 0
                || c.start
                    .checked_add(c.duration)
                    .is_none_or(|n| n > 86400 * self.fps as u64)
            {
                return Err("片段 ID 或時間無效".into());
            }
            if !["video", "audio", "image", "text", "shape", "effect"].contains(&c.kind.as_str())
                || (c.kind == "effect") != (track.kind == "effect")
            {
                return Err("片段類型與軌道不相容".into());
            }
            if ["video", "audio", "image"].contains(&c.kind.as_str()) && c.media_id.is_none() {
                return Err("片段缺少素材".into());
            }
            if !c.speed.is_finite()
                || !(0.25..=4.0).contains(&c.speed)
                || !c.source_in.is_finite()
                || !(0.0..=86400.0).contains(&c.source_in)
                || !c.volume.is_finite()
                || !(0.0..=2.0).contains(&c.volume)
            {
                return Err("來源時間、速度或音量無效".into());
            }
        }
        Ok(())
    }
    pub fn end(&self) -> u64 {
        self.clips
            .iter()
            .filter_map(|c| c.start.checked_add(c.duration))
            .max()
            .unwrap_or(0)
    }
    fn editable(&self, id: Uuid) -> Result<usize> {
        let i = self
            .clips
            .iter()
            .position(|c| c.id == id)
            .ok_or("找不到片段")?;
        if self
            .tracks
            .iter()
            .find(|t| t.id == self.clips[i].track_id)
            .is_none_or(|t| t.locked)
        {
            return Err("請先解鎖片段所在軌道".into());
        }
        Ok(i)
    }
    pub fn detach_audio(&mut self, id: Uuid) -> Result<Uuid> {
        let i = self.editable(id)?;
        if self.clips[i].kind != "video" {
            return Err("請選擇影片片段".into());
        }
        if self.clips[i].extra.contains_key("linkId") {
            return Err("請先解除音畫連動".into());
        }
        let mut next = self.clone();
        // A separate lane preserves exact timing even when existing audio lanes are occupied.
        let source = &next.clips[i];
        let track = next
            .tracks
            .iter()
            .find(|t| {
                t.kind == "audio"
                    && !t.locked
                    && !next.clips.iter().any(|c| {
                        c.track_id == t.id
                            && c.start < source.start + source.duration
                            && source.start < c.start + c.duration
                    })
            })
            .map(|t| t.id.clone());
        let track = match track {
            Some(t) => t,
            None => {
                if next.tracks.len() >= 32 {
                    return Err("已達 32 條軌道上限".into());
                }
                let id = Uuid::new_v4().to_string();
                next.tracks.push(Track {
                    id: id.clone(),
                    name: "分離音訊".into(),
                    kind: "audio".into(),
                    locked: false,
                    hidden: false,
                    muted: false,
                    extra: Extra::new(),
                });
                id
            }
        };
        let mut audio = next.clips[i].clone();
        audio.id = Uuid::new_v4();
        audio.kind = "audio".into();
        audio.track_id = track;
        audio.name.push_str(" · 音訊");
        audio.extra.remove("groupId");
        audio.extra.remove("linkId");
        next.clips[i].volume = 0.0;
        let id = audio.id;
        next.clips.push(audio);
        next.validate()?;
        *self = next;
        Ok(id)
    }
    pub fn split(&mut self, id: Uuid, at: u64) -> Result<Uuid> {
        let i = self.editable(id)?;
        let original = &self.clips[i];
        if at <= original.start || at >= original.start + original.duration {
            return Err("播放頭必須位於片段內".into());
        }
        // Do not silently damage timing until these transforms have parity tests.
        if original
            .extra
            .get("keyframes")
            .and_then(Value::as_array)
            .is_some_and(|v| !v.is_empty())
            || original.extra.contains_key("linkId")
            || original.extra.contains_key("groupId")
        {
            return Err("此移植版本尚未支援含關鍵影格或群組的分割，請使用現有 Reelume".into());
        }
        if original.kind == "text" {
            return Err("字幕分割尚在移植，請使用現有 Reelume".into());
        }
        let mut next = self.clone();
        let mut right = original.clone();
        let offset = at - original.start;
        right.id = Uuid::new_v4();
        right.start = at;
        right.duration -= offset;
        right.source_in += offset as f64 / self.fps as f64 * right.speed;
        right.extra.insert("fadeIn".into(), json!(0));
        right.extra.insert("audioFadeIn".into(), json!(0));
        next.clips[i].duration = offset;
        next.clips[i].extra.insert("fadeOut".into(), json!(0));
        next.clips[i].extra.insert("audioFadeOut".into(), json!(0));
        let id = right.id;
        next.clips.insert(i + 1, right);
        next.validate()?;
        *self = next;
        Ok(id)
    }
    pub fn remove(&mut self, id: Uuid) -> Result<()> {
        let i = self.editable(id)?;
        if self.clips[i].extra.contains_key("groupId") || self.clips[i].extra.contains_key("linkId")
        {
            return Err("群組刪除尚在移植，請先解除群組".into());
        }
        self.clips.remove(i);
        Ok(())
    }
}
