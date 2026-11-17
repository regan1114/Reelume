//! Transactional editing of connected groups and linked audio/video.
use crate::{
    editing,
    project::{Clip, Project, Result},
};
use serde_json::json;
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

pub fn expand(p: &Project, ids: &[Uuid]) -> Vec<Uuid> {
    let mut relations: HashMap<(&str, &str), Vec<Uuid>> = HashMap::new();
    let by_id: HashMap<_, _> = p.clips.iter().map(|c| (c.id, c)).collect();
    for c in &p.clips {
        for key in ["groupId", "linkId"] {
            if let Some(value) = c
                .extra
                .get(key)
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
            {
                relations.entry((key, value)).or_default().push(c.id);
            }
        }
    }
    let mut seen = HashSet::new();
    let mut queue: Vec<_> = ids
        .iter()
        .copied()
        .filter(|id| by_id.contains_key(id) && seen.insert(*id))
        .collect();
    let mut i = 0;
    while i < queue.len() {
        let c = by_id[&queue[i]];
        i += 1;
        for key in ["groupId", "linkId"] {
            if let Some(value) = c.extra.get(key).and_then(|v| v.as_str()) {
                for id in relations.remove(&(key, value)).unwrap_or_default() {
                    if seen.insert(id) {
                        queue.push(id);
                    }
                }
            }
        }
    }
    p.clips
        .iter()
        .filter(|c| seen.contains(&c.id))
        .map(|c| c.id)
        .collect()
}
fn editable(p: &Project, ids: &[Uuid]) -> Result<Vec<Clip>> {
    let selected: HashSet<_> = expand(p, ids).into_iter().collect();
    let clips: Vec<_> = p
        .clips
        .iter()
        .filter(|c| selected.contains(&c.id))
        .cloned()
        .collect();
    if clips.is_empty() {
        return Err("請先選取片段".into());
    }
    if clips.iter().any(|c| {
        p.tracks
            .iter()
            .find(|t| t.id == c.track_id)
            .is_none_or(|t| t.locked)
    }) {
        return Err("選取的群組或連動片段包含鎖定軌道，請先解鎖".into());
    }
    Ok(clips)
}
fn place(p: &mut Project, clips: Vec<Clip>) -> Result<()> {
    let mut next = p.clone();
    let previous: HashMap<_, _> = next
        .clips
        .iter()
        .map(|c| (c.id, c.track_id.clone()))
        .collect();
    let ids: HashSet<_> = clips.iter().map(|c| c.id).collect();
    next.clips.retain(|c| !ids.contains(&c.id));
    for c in clips {
        let track = previous.get(&c.id).map(String::as_str);
        editing::place_clip(&mut next, c, track)?;
    }
    crate::placement::consolidate(&mut next);
    next.validate()?;
    *p = next;
    Ok(())
}
pub fn move_by(p: &mut Project, ids: &[Uuid], delta: i64) -> Result<()> {
    let mut clips = editable(p, ids)?;
    let low = -(clips.iter().map(|c| c.start).min().unwrap() as i64);
    let high =
        (86400 * p.fps as u64 - clips.iter().map(|c| c.start + c.duration).max().unwrap()) as i64;
    let delta = delta.clamp(low, high);
    for c in &mut clips {
        c.start = (c.start as i64 + delta) as u64;
    }
    place(p, clips)
}
pub fn remove(p: &mut Project, ids: &[Uuid]) -> Result<()> {
    let ids: HashSet<_> = editable(p, ids)?.iter().map(|c| c.id).collect();
    p.clips.retain(|c| !ids.contains(&c.id));
    crate::placement::consolidate(p);
    Ok(())
}
fn fresh_relations(c: &mut Clip, map: &mut HashMap<(String, String), Uuid>) {
    for key in ["groupId", "linkId"] {
        if let Some(old) = c.extra.get(key).and_then(|v| v.as_str()) {
            let id = map
                .entry((key.into(), old.into()))
                .or_insert_with(Uuid::new_v4);
            c.extra.insert(key.into(), json!(id));
        }
    }
}
pub fn duplicate(p: &mut Project, ids: &[Uuid]) -> Result<Vec<Uuid>> {
    let mut clips = editable(p, ids)?;
    let delta = clips.iter().map(|c| c.start + c.duration).max().unwrap()
        - clips.iter().map(|c| c.start).min().unwrap();
    let mut relations = HashMap::new();
    for c in &mut clips {
        c.id = Uuid::new_v4();
        c.start += delta;
        c.extra.remove("captionJobId");
        fresh_relations(c, &mut relations);
    }
    let ids = clips.iter().map(|c| c.id).collect();
    place(p, clips)?;
    Ok(ids)
}
pub fn split(p: &mut Project, ids: &[Uuid], at: u64) -> Result<Vec<Uuid>> {
    let clips = editable(p, ids)?;
    let mut next = p.clone();
    let mut relations = HashMap::new();
    let mut right_ids = vec![];
    for c in clips {
        if at <= c.start || at >= c.start + c.duration {
            continue;
        }
        let id = next.split_single(c.id, at)?;
        let right = next.clips.iter_mut().find(|c| c.id == id).unwrap();
        fresh_relations(right, &mut relations);
        let source_in = right.source_in;
        if let Some(markers) = next.extra.get_mut("markers").and_then(|v| v.as_array_mut()) {
            for marker in markers {
                if marker["sourceClipId"] == c.id.to_string()
                    && marker["sourceTime"]
                        .as_f64()
                        .is_some_and(|t| t >= source_in)
                {
                    marker["sourceClipId"] = json!(id);
                }
            }
        }
        right_ids.push(id);
    }
    if right_ids.is_empty() {
        return Err("把播放頭移到選取的片段內，再執行分割".into());
    }
    next.validate()?;
    *p = next;
    Ok(right_ids)
}
pub fn relation(p: &mut Project, ids: &[Uuid], key: &str, enabled: bool) -> Result<()> {
    if !["groupId", "linkId"].contains(&key) {
        return Err("不支援的關聯類型".into());
    }
    let clips = editable(p, ids)?;
    if enabled && clips.len() < 2 {
        return Err("請先選取至少兩個片段".into());
    }
    if enabled
        && key == "linkId"
        && (!clips.iter().any(|c| c.kind == "video")
            || !clips.iter().any(|c| c.kind == "audio")
            || clips
                .iter()
                .any(|c| !["audio", "video"].contains(&c.kind.as_str())))
    {
        return Err("音畫連動需選取影片與音訊片段".into());
    }
    let ids: HashSet<_> = clips.iter().map(|c| c.id).collect();
    let relation = Uuid::new_v4();
    for c in &mut p.clips {
        if ids.contains(&c.id) {
            if enabled {
                c.extra.insert(key.into(), json!(relation));
            } else {
                c.extra.remove(key);
            }
        }
    }
    Ok(())
}
pub fn trim(
    p: &mut Project,
    ids: &[Uuid],
    left: bool,
    delta: i64,
    media: &[crate::storage::MediaRecord],
) -> Result<()> {
    let clips = editable(p, ids)?;
    // Probe each source's allowed delta first, then apply one common delta atomically.
    let mut delta = delta;
    for c in &clips {
        let mut probe = p.clone();
        let value = probe.clips.iter_mut().find(|x| x.id == c.id).unwrap();
        value.extra.remove("groupId");
        value.extra.remove("linkId");
        editing::trim_single(&mut probe, c.id, left, delta, media)?;
        let result = probe.clips.iter().find(|x| x.id == c.id).unwrap();
        delta = if left {
            result.start as i64 - c.start as i64
        } else {
            result.duration as i64 - c.duration as i64
        };
    }
    let mut next = p.clone();
    for c in clips {
        let value = next.clips.iter_mut().find(|x| x.id == c.id).unwrap();
        value.extra.remove("groupId");
        value.extra.remove("linkId");
        editing::trim_single(&mut next, c.id, left, delta, media)?;
        let value = next.clips.iter_mut().find(|x| x.id == c.id).unwrap();
        for key in ["groupId", "linkId"] {
            if let Some(v) = c.extra.get(key) {
                value.extra.insert(key.into(), v.clone());
            }
        }
    }
    next.validate()?;
    *p = next;
    Ok(())
}

pub fn move_to(p: &mut Project, ids: &[Uuid], delta: i64, track: Option<&str>) -> Result<()> {
    let clips = editable(p, ids)?;
    let mut next = p.clone();
    if clips.len() == 1 {
        if let Some(track) = track {
            let t = next
                .tracks
                .iter()
                .find(|t| t.id == track)
                .ok_or("目的軌道不存在")?;
            let kind = match clips[0].kind.as_str() {
                "audio" => "audio",
                "text" => "text",
                "effect" => "effect",
                _ => "video",
            };
            if t.locked || t.kind != kind {
                return Err("此軌道無法放置選取的片段".into());
            }
            next.clips
                .iter_mut()
                .find(|c| c.id == clips[0].id)
                .unwrap()
                .track_id = track.into();
        }
    }
    move_by(&mut next, ids, delta)?;
    *p = next;
    Ok(())
}

pub fn ripple_remove(p: &mut Project, ids: &[Uuid]) -> Result<()> {
    let clips = editable(p, ids)?;
    let selected: HashSet<_> = clips.iter().map(|c| c.id).collect();
    let mut intervals: HashMap<String, Vec<(u64, u64)>> = HashMap::new();
    for t in &p.tracks {
        let mut lane: Vec<_> = clips.iter().filter(|c| c.track_id == t.id).collect();
        lane.sort_by_key(|c| c.start);
        let mut ranges: Vec<(u64, u64)> = vec![];
        for c in lane {
            if let Some(last) = ranges.last_mut().filter(|last| last.1 >= c.start) {
                last.1 = last.1.max(c.start + c.duration);
            } else {
                ranges.push((c.start, c.start + c.duration));
            }
        }
        intervals.insert(t.id.clone(), ranges);
    }
    let mut next = p.clone();
    next.clips.retain(|c| !selected.contains(&c.id));
    let shifts: HashMap<_, _> = next
        .clips
        .iter()
        .map(|c| {
            (
                c.id,
                intervals[&c.track_id]
                    .iter()
                    .filter(|(_, end)| *end <= c.start)
                    .map(|(start, end)| end - start)
                    .sum::<u64>(),
            )
        })
        .collect();
    for c in &next.clips {
        let shift = shifts[&c.id];
        if shift == 0 {
            continue;
        }
        if next.tracks.iter().any(|t| t.id == c.track_id && t.locked) {
            return Err("漣漪刪除會移動鎖定軌道".into());
        }
        if expand(&next, &[c.id]).iter().any(|id| shifts[id] != shift) {
            return Err("漣漪刪除會改變音畫同步，請一般刪除或先解除群組／連動".into());
        }
    }
    for c in &mut next.clips {
        c.start -= shifts[&c.id];
    }
    next.validate()?;
    *p = next;
    Ok(())
}
