//! Relative gain at source times, so editing the clip does not shift automation.
use crate::project::{Clip, Result};

pub type Point = (f64, f64);
pub const MAX_POINTS: usize = 64;

pub fn read(c: &Clip) -> Result<Vec<Point>> {
    let Some(value) = c.extra.get("volumePoints") else {
        return Ok(vec![]);
    };
    if value.as_array().is_none_or(|a| a.len() > MAX_POINTS) {
        return Err("音量控制點格式錯誤或超過 64 點".into());
    }
    let points: Vec<Point> =
        serde_json::from_value(value.clone()).map_err(|_| "音量控制點格式錯誤")?;
    if points.iter().any(|&(t, g)| {
        !t.is_finite() || !(0.0..=432000.0).contains(&t) || !(0.0..=1.0).contains(&g)
    }) || points.windows(2).any(|p| p[1].0 - p[0].0 < 0.000001)
    {
        return Err("音量控制點的時間或音量無效".into());
    }
    Ok(points)
}
pub fn save(c: &mut Clip, points: &[Point]) {
    if points.is_empty() {
        c.extra.remove("volumePoints");
    } else {
        c.extra
            .insert("volumePoints".into(), serde_json::json!(points));
    }
}
pub fn source_time(c: &Clip, frame: f64, fps: u32) -> f64 {
    c.source_in + frame / fps as f64 * c.speed
}
pub fn gain(points: &[Point], t: f64) -> f64 {
    let index = points.partition_point(|p| p.0 <= t);
    match (
        index.checked_sub(1).and_then(|i| points.get(i)),
        points.get(index),
    ) {
        (Some(&(a, v)), Some(&(b, w))) => v + (w - v) * (t - a) / (b - a),
        (Some(&(_, v)), _) | (_, Some(&(_, v))) => v,
        _ => 1.0,
    }
}

// A balanced expression keeps the FFmpeg evaluator shallow even at the point limit.
pub fn expression(points: &[Point], t: &str) -> String {
    match points {
        [] => "1".into(),
        [(_, v)] => format!("{v:.9}"),
        [(a, v), (b, w)] => format!(
            "({v:.9}+({:.9})*clip(({t}-{a:.9})/{:.9},0,1))",
            w - v,
            b - a
        ),
        _ => {
            let mid = points.len() / 2;
            format!(
                "if(lt({t},{:.9}),{},{})",
                points[mid].0,
                expression(&points[..=mid], t),
                expression(&points[mid..], t)
            )
        }
    }
}
