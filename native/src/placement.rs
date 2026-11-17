use crate::project::{Project, Track};
use std::collections::HashSet;
pub fn shared_text(t: &Track) -> bool {
    t.kind == "text"
        && t.name == "文字與字幕"
        && !t.locked
        && !t.hidden
        && !t.muted
        && t.extra.get("manualTextLane").and_then(|v| v.as_bool()) != Some(true)
        && !t.extra.contains_key("textStyle")
}
pub fn prune(p: &mut Project) {
    let used: HashSet<_> = p.clips.iter().map(|c| c.track_id.clone()).collect();
    let mut keep = HashSet::new();
    for (kind, base) in [
        ("text", "text"),
        ("video", "main"),
        ("audio", "music"),
        ("effect", "effect"),
    ] {
        let tracks: Vec<_> = p.tracks.iter().filter(|t| t.kind == kind).collect();
        if let Some(t) = tracks
            .iter()
            .find(|t| t.id == base)
            .or_else(|| tracks.iter().find(|t| used.contains(&t.id)))
            .or_else(|| tracks.first())
        {
            keep.insert(t.id.clone());
        }
    }
    p.tracks
        .retain(|t| t.locked || used.contains(&t.id) || keep.contains(&t.id));
    let ids: HashSet<_> = p.clips.iter().map(|c| c.id.to_string()).collect();
    if let Some(markers) = p.extra.get_mut("markers").and_then(|v| v.as_array_mut()) {
        markers.retain(|m| m["sourceClipId"].as_str().is_none_or(|id| ids.contains(id)));
    }
}
pub fn consolidate(p: &mut Project) {
    let primary = p
        .tracks
        .iter()
        .find(|t| t.id == "text" && t.kind == "text" && !t.locked && !t.hidden && !t.muted)
        .or_else(|| p.tracks.iter().find(|t| shared_text(t)));
    if let Some(primary) = primary.filter(|t| shared_text(t)) {
        let mut lanes = vec![primary.id.clone()];
        lanes.extend(
            p.tracks
                .iter()
                .filter(|t| t.id != primary.id && shared_text(t))
                .map(|t| t.id.clone()),
        );
        for i in 1..lanes.len() {
            for index in 0..p.clips.len() {
                let c = &p.clips[index];
                if c.track_id != lanes[i] {
                    continue;
                }
                if let Some(target) = lanes[..i].iter().find(|id| {
                    !p.clips.iter().any(|a| {
                        a.track_id == **id
                            && a.start < c.start + c.duration
                            && c.start < a.start + a.duration
                    })
                }) {
                    p.clips[index].track_id = target.clone();
                }
            }
        }
    }
    prune(p);
}
