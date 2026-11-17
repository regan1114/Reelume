use crate::{
    editing,
    project::{Extra, Project, Result},
    storage::MediaRecord,
};
use serde_json::json;
use uuid::Uuid;

pub const POSITIONS: [(&str, &str); 5] = [
    ("top-left", "左上"),
    ("top-right", "右上"),
    ("bottom-left", "左下"),
    ("bottom-right", "右下"),
    ("custom", "自訂"),
];
pub fn placement(p: &Project, m: &MediaRecord, position: &str, scale: f64) -> Extra {
    let fit =
        (p.width as f64 / m.width.max(1) as f64).min(p.height as f64 / m.height.max(1) as f64);
    let x = (0.47 - m.width as f64 * fit * scale / p.width as f64 / 2.0).max(0.0);
    let y = (0.47 - m.height as f64 * fit * scale / p.height as f64 / 2.0).max(0.0);
    Extra::from([
        (
            "x".into(),
            json!(if position.ends_with("left") { -x } else { x }),
        ),
        (
            "y".into(),
            json!(if position.starts_with("top") { -y } else { y }),
        ),
        ("scale".into(), json!(scale)),
        ("position".into(), json!(position)),
    ])
}
pub fn position(p: &Project, m: &MediaRecord, style: &Extra) -> &'static str {
    for (id, _) in POSITIONS.iter().take(4) {
        let candidate = placement(
            p,
            m,
            id,
            style.get("scale").and_then(|v| v.as_f64()).unwrap_or(0.15),
        );
        if ["x", "y"].iter().all(|key| {
            (style.get(*key).and_then(|v| v.as_f64()).unwrap_or(0.0)
                - candidate[*key].as_f64().unwrap())
            .abs()
                < 0.00001
        }) {
            return id;
        }
    }
    "custom"
}
pub fn insert(p: &mut Project, m: &MediaRecord, defaults: &Extra) -> Result<Uuid> {
    if m.kind != "image" || !m.path.is_file() {
        return Err("請先匯入可讀取的 Logo 圖片".into());
    }
    let mut next = p.clone();
    let track = if let Some(t) = next
        .tracks
        .iter()
        .find(|t| t.name == "Logo" && t.kind == "video" && !t.locked && !t.hidden)
    {
        t.id.clone()
    } else {
        editing::add_track(&mut next, "video", "Logo")?
    };
    let index = next.tracks.iter().position(|t| t.id == track).unwrap();
    let t = next.tracks.remove(index);
    next.tracks.insert(0, t);
    let duration = if p.end() > 0 {
        p.end()
    } else {
        p.fps as u64 * 5
    };
    let mut c = editing::new_clip("image", &track, 0, duration, &format!("Logo · {}", m.name));
    c.media_id = Some(m.id);
    c.extra.insert("logo".into(), json!(true));
    let pos = defaults.get("position").and_then(|v| v.as_str()).unwrap_or(
        if defaults.contains_key("x") {
            "custom"
        } else {
            "top-right"
        },
    );
    let scale = defaults
        .get("scale")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.15);
    c.extra.extend(if pos == "custom" {
        defaults.clone()
    } else {
        placement(p, m, pos, scale)
    });
    c.extra.entry("scale".into()).or_insert(json!(scale));
    if !next.logo_media_ids.contains(&m.id) {
        next.logo_media_ids.push(m.id);
    }
    let id = editing::insert_clip(&mut next, c)?;
    *p = next;
    Ok(id)
}
