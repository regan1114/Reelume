use crate::{
    editing,
    project::{Project, Result},
    raster::Rasterizer,
    spectrum::Rhythm,
};
use image::{
    RgbaImage,
    imageops::{self, FilterType},
};
use serde_json::{Value, json};
use std::f64::consts::{PI, TAU};
pub fn random(seed: u32, index: u32) -> f64 {
    let mut n = seed ^ (index.wrapping_add(1)).wrapping_mul(0x9e3779b9);
    n = (n ^ (n >> 16)).wrapping_mul(0x21f0aaad);
    n = (n ^ (n >> 15)).wrapping_mul(0x735a2d97);
    (n ^ (n >> 15)) as f64 / 4294967296.0
}
fn wrap(x: f64, range: f64) -> f64 {
    x.rem_euclid(range)
}
fn num(v: &Value, key: &str, default: f64) -> f64 {
    v[key].as_f64().unwrap_or(default)
}
fn color(v: &Value) -> &str {
    let s = v["color"].as_str().unwrap_or("#a5e6cf");
    if s.len() == 7 && s.starts_with('#') && s[1..].bytes().all(|b| b.is_ascii_hexdigit()) {
        s
    } else {
        "#a5e6cf"
    }
}
pub fn layers(p: &Project, frame: u64) -> Vec<Value> {
    let mut result = vec![];
    if let Some(e) = p.extra.get("effects") {
        result.push(e.clone());
    }
    for track in p.tracks.iter().rev().filter(|t| !t.hidden) {
        for c in p.clips.iter().filter(|c| {
            c.track_id == track.id
                && c.kind == "effect"
                && c.start <= frame
                && frame < c.start + c.duration
        }) {
            if let Some(effect) = c.extra.get("effects") {
                let mut e = effect.clone();
                let rel = frame - c.start;
                let mut opacity = editing::transform_at(c, rel)[3];
                for (key, elapsed) in [("fadeIn", rel), ("fadeOut", c.duration - rel)] {
                    let fade = editing::number(c, key, 0.0);
                    if fade > 0.0 {
                        opacity *= (elapsed as f64 / fade).clamp(0.0, 1.0);
                    }
                }
                e["intensity"] = json!(num(&e, "intensity", 0.7) * opacity);
                if let Some(per) = e["perEffect"].as_object_mut() {
                    for v in per.values_mut() {
                        v["intensity"] =
                            json!(num(v, "intensity", num(effect, "intensity", 0.7)) * opacity);
                    }
                }
                result.push(e);
            }
        }
    }
    result
}
pub fn has_effects(p: &Project, from: u64, to: u64) -> bool {
    p.extra.get("effects").is_some_and(enabled)
        || p.clips.iter().any(|c| {
            c.kind == "effect"
                && c.start < to
                && c.start + c.duration > from
                && p.tracks.iter().any(|t| t.id == c.track_id && !t.hidden)
                && c.extra.get("effects").is_some_and(enabled)
        })
}
fn enabled(v: &Value) -> bool {
    v["enabled"].as_array().is_some_and(|a| !a.is_empty())
}
fn blend(base: &mut RgbaImage, other: &RgbaImage, a: f64) {
    for (b, s) in base.pixels_mut().zip(other.pixels()) {
        for i in 0..3 {
            b[i] = (b[i] as f64 * (1.0 - a) + s[i] as f64 * a)
                .round()
                .clamp(0.0, 255.0) as u8;
        }
    }
}
struct Svg {
    body: String,
    next: usize,
}
impl Svg {
    fn new() -> Self {
        Self {
            body: String::new(),
            next: 0,
        }
    }
    fn rect(&mut self, x: f64, y: f64, w: f64, h: f64, c: &str, a: f64) {
        self.body += &format!(
            "<rect x='{x}' y='{y}' width='{}' height='{}' fill='{c}' opacity='{}'/>",
            w.max(0.0),
            h.max(0.0),
            a.clamp(0.0, 1.0)
        );
    }
    fn circle(&mut self, x: f64, y: f64, r: f64, c: &str, a: f64) {
        self.body += &format!(
            "<circle cx='{x}' cy='{y}' r='{}' fill='{c}' opacity='{}'/>",
            r.max(0.01),
            a.clamp(0.0, 1.0)
        );
    }
    fn line(&mut self, x: f64, y: f64, x2: f64, y2: f64, width: f64, c: &str, a: f64) {
        self.body += &format!(
            "<path d='M{x} {y} L{x2} {y2}' fill='none' stroke='{c}' stroke-width='{}' stroke-linecap='round' opacity='{}'/>",
            width.max(0.1),
            a.clamp(0.0, 1.0)
        );
    }
    fn path(&mut self, d: &str, c: &str, a: f64, transform: &str) {
        self.body += &format!(
            "<path d='{d}' fill='{c}' opacity='{}' transform='{transform}'/>",
            a.clamp(0.0, 1.0)
        );
    }
    fn glow(&mut self, x: f64, y: f64, r: f64, c: &str, a: f64) {
        let id = self.next;
        self.next += 1;
        self.body += &format!(
            "<defs><radialGradient id='g{id}'><stop offset='0' stop-color='{c}' stop-opacity='{}'/><stop offset='.35' stop-color='{c}' stop-opacity='{}'/><stop offset='1' stop-color='{c}' stop-opacity='0'/></radialGradient></defs>",
            a.clamp(0.0, 1.0),
            (a * 0.3).clamp(0.0, 1.0)
        );
        self.circle(x, y, r, &format!("url(#g{id})"), 1.0);
    }
}
const ORDER: [&str; 40] = [
    "punch",
    "nostalgic",
    "mirror",
    "kaleidoscope",
    "bloom",
    "vhs",
    "raindrops",
    "pixelate",
    "halftone",
    "glitch",
    "fog",
    "aurora",
    "lightLeak",
    "bokeh",
    "rain",
    "snow",
    "fireflies",
    "elven",
    "sakura",
    "fireworks",
    "ambilight",
    "leaves",
    "dandelion",
    "embers",
    "stars",
    "lightSweep",
    "ripple",
    "spectrum",
    "vignette",
    "strobe",
    "bubbles",
    "hearts",
    "butterflies",
    "confetti",
    "ribbons",
    "sunRays",
    "starbursts",
    "filmGrain",
    "beatRays",
    "letterbox",
];
pub fn apply(
    image: &mut RgbaImage,
    e: &Value,
    time: f64,
    rhythm: &Rhythm,
    raster: &Rasterizer,
) -> Result<()> {
    let Some(ids) = e["enabled"].as_array() else {
        return Ok(());
    };
    if ids
        .iter()
        .any(|id| !id.as_str().is_some_and(|id| ORDER.contains(&id)))
    {
        return Err("特效種類不受支援".into());
    }
    let (w, h) = (image.width() as f64, image.height() as f64);
    let u = (w / 1920.0).min(h / 1080.0);
    for id in ORDER {
        if !ids.iter().any(|v| v == id) {
            continue;
        }
        let mut settings = e.clone();
        if let Some(over) = e["perEffect"][id].as_object() {
            for (k, v) in over {
                if k == "spectrum" {
                    if !settings[k].is_object() {
                        settings[k] = json!({});
                    }
                    if let Some(fields) = v.as_object() {
                        for (key, value) in fields {
                            settings[k][key] = value.clone();
                        }
                    }
                } else {
                    settings[k] = v.clone();
                }
            }
        }
        let a = num(&settings, "intensity", 0.7).clamp(0.0, 1.0);
        if a == 0.0 {
            continue;
        }
        let speed = num(&settings, "speed", 1.0).clamp(0.25, 2.0);
        let t = time * speed;
        let density = num(&settings, "density", 1.0).clamp(0.25, 2.0);
        let seed = settings["seed"].as_u64().unwrap_or(42) as u32;
        let ink = color(&settings);
        let rand = |i: usize| random(seed, i as u32);
        let quality = match settings["quality"].as_str().unwrap_or("standard") {
            "draft" => 0.55,
            "high" => 1.5,
            _ => 1.0,
        };
        let count = |n: usize| (n as f64 * density * quality).round() as usize;
        let mut svg = Svg::new();
        let mut screen = false;
        match id {
            "nostalgic" => {
                for p in image.pixels_mut() {
                    let (r, g, b) = (p[0] as f64, p[1] as f64, p[2] as f64);
                    for (i, v) in [
                        0.393 * r + 0.769 * g + 0.189 * b,
                        0.349 * r + 0.686 * g + 0.168 * b,
                        0.272 * r + 0.534 * g + 0.131 * b,
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        let v = p[i] as f64 * (1.0 - 0.5 * a) + v * 0.5 * a;
                        p[i] = (((v - 127.5) * (1.0 + 0.1 * a) + 127.5) * (1.0 - 0.1 * a))
                            .clamp(0.0, 255.0) as u8;
                    }
                }
                svg.rect(0.0, 0.0, w, h, "#964600", 0.12 * a);
                for i in 0..count(52) {
                    let x = wrap(rand(i * 7) + (t * 0.2 + i as f64).sin() * 0.012, 1.0) * w;
                    let y = (1.0
                        - wrap(rand(i * 7 + 1) + t * (0.008 + rand(i * 7 + 2) * 0.024), 1.0))
                        * h;
                    svg.circle(
                        x,
                        y,
                        (0.6 + rand(i * 7 + 3) * 2.4) * u,
                        "#fbbf24",
                        a * (0.15 + 0.4 * (t * 2.0 + i as f64).sin().abs()),
                    );
                }
            }
            "mirror" => {
                let src = image.clone();
                let axis = settings["mirrorAxis"].as_str().unwrap_or("horizontal");
                for (x, y, p) in image.enumerate_pixels_mut() {
                    let sx = if axis != "vertical" && x >= src.width() / 2 {
                        src.width() - 1 - x
                    } else {
                        x
                    };
                    let sy = if axis != "horizontal" && y >= src.height() / 2 {
                        src.height() - 1 - y
                    } else {
                        y
                    };
                    let q = src.get_pixel(sx, sy);
                    for i in 0..3 {
                        p[i] = (p[i] as f64 * (1.0 - a) + q[i] as f64 * a) as u8;
                    }
                }
            }
            "pixelate" | "halftone" => {
                let bound = if id == "pixelate" {
                    (100.0 / density).round()
                } else {
                    (64.0 * density.sqrt()).round().min(96.0)
                };
                let scale = (bound / w.max(h)).min(1.0);
                let sw = (w * scale).round().max(1.0) as u32;
                let sh = (h * scale).round().max(1.0) as u32;
                let small = imageops::resize(image, sw, sh, FilterType::Triangle);
                if id == "pixelate" {
                    blend(
                        image,
                        &imageops::resize(
                            &small,
                            image.width(),
                            image.height(),
                            FilterType::Nearest,
                        ),
                        a,
                    );
                } else {
                    svg.rect(0.0, 0.0, w, h, "#fff3d9", a);
                    let cw = w / sw as f64;
                    let ch = h / sh as f64;
                    for (x, y, p) in small.enumerate_pixels() {
                        let light =
                            (p[0] as f64 * 0.2126 + p[1] as f64 * 0.7152 + p[2] as f64 * 0.0722)
                                / 255.0;
                        svg.circle(
                            (x as f64 + 0.5) * cw,
                            (y as f64 + 0.5) * ch,
                            cw.min(ch) * 0.49 * (1.0 - light).sqrt(),
                            "#172536",
                            a,
                        );
                    }
                }
            }
            "bloom" => {
                let sw = image.width().min(320);
                let sh = (h * sw as f64 / w).round().max(1.0) as u32;
                let mut bright = imageops::resize(image, sw, sh, FilterType::Triangle);
                for p in bright.pixels_mut() {
                    let l = (p[0] as f64 * 0.2126 + p[1] as f64 * 0.7152 + p[2] as f64 * 0.0722)
                        / 255.0;
                    let f = ((l - 0.45) / 0.55).clamp(0.0, 1.0);
                    for i in 0..3 {
                        p[i] = (p[i] as f64 * f) as u8;
                    }
                }
                let blur = imageops::blur(&bright, (sw as f32 / 70.0).max(1.0));
                let glow =
                    imageops::resize(&blur, image.width(), image.height(), FilterType::Triangle);
                for (p, q) in image.pixels_mut().zip(glow.pixels()) {
                    for i in 0..3 {
                        p[i] = (255.0 - (255 - p[i]) as f64 * (1.0 - q[i] as f64 / 255.0 * a * 0.8))
                            .clamp(0.0, 255.0) as u8;
                    }
                }
            }
            "punch" | "kaleidoscope" => {
                let src = image.clone();
                let pulse = rhythm.pulse * a;
                let sectors = num(&settings, "kaleidoscopeSegments", 6.0).clamp(4.0, 12.0);
                for (x, y, p) in image.enumerate_pixels_mut() {
                    let (mut dx, mut dy) = (x as f64 - w / 2.0, y as f64 - h / 2.0);
                    if id == "punch" {
                        dx = (dx - (time * 117.0).sin() * 9.0 * u * pulse) / (1.0 + 0.035 * pulse);
                        dy = (dy - (time * 93.0).cos() * 9.0 * u * pulse) / (1.0 + 0.035 * pulse);
                    } else {
                        let r = dx.hypot(dy);
                        let sector = TAU / sectors;
                        let angle = wrap(dy.atan2(dx), sector * 2.0);
                        let angle = if angle > sector {
                            sector * 2.0 - angle
                        } else {
                            angle
                        };
                        let angle = angle - sector / 2.0 - t * 0.035;
                        let zoom = w.hypot(h) / w.min(h) * 1.15;
                        dx = r * angle.cos() / zoom;
                        dy = r * angle.sin() / zoom;
                    }
                    let sx = (dx + w / 2.0).clamp(0.0, w - 1.0) as u32;
                    let sy = (dy + h / 2.0).clamp(0.0, h - 1.0) as u32;
                    let q = src.get_pixel(sx, sy);
                    for i in 0..3 {
                        p[i] = if id == "punch" {
                            q[i]
                        } else {
                            (p[i] as f64 * (1.0 - a) + q[i] as f64 * a) as u8
                        };
                    }
                }
            }
            "glitch" => {
                let src = image.clone();
                let shift = ((2.0 + 10.0 * a) * u * rhythm.pulse).round() as i64;
                for (x, y, p) in image.enumerate_pixels_mut() {
                    let left = src.get_pixel(
                        (x as i64 - shift).clamp(0, src.width() as i64 - 1) as u32,
                        y,
                    );
                    let right = src.get_pixel(
                        (x as i64 + shift).clamp(0, src.width() as i64 - 1) as u32,
                        y,
                    );
                    p[0] =
                        ((p[0] as f64) + left[0] as f64 * rhythm.pulse * a * 0.5).min(255.0) as u8;
                    for i in 1..3 {
                        p[i] = (p[i] as f64 + right[i] as f64 * rhythm.pulse * a * 0.5).min(255.0)
                            as u8;
                    }
                }
            }
            "vhs" => {
                let src = image.clone();
                let tick = (t * 24.0).floor() as u32;
                for i in 0..3 {
                    let y = (random(seed.wrapping_add(tick), i) * h) as u32;
                    let height =
                        ((2.0 + random(seed.wrapping_add(tick), i + 7) * 12.0) * u).ceil() as u32;
                    let offset =
                        ((random(seed.wrapping_add(tick), i + 13) - 0.5) * 28.0 * u) as i64;
                    for yy in y..(y + height).min(image.height()) {
                        for x in 0..image.width() {
                            let q = src.get_pixel(
                                (x as i64 - offset).clamp(0, image.width() as i64 - 1) as u32,
                                yy,
                            );
                            let p = image.get_pixel_mut(x, yy);
                            for c in 0..3 {
                                p[c] =
                                    (p[c] as f64 * (1.0 - a * 0.7) + q[c] as f64 * a * 0.7) as u8;
                            }
                        }
                    }
                }
                let mut y = 0.0;
                while y < h {
                    svg.rect(0.0, y, w, u.max(1.0), "#0b0920", a * 0.13);
                    y += (4.0 * u).max(2.0);
                }
                svg.rect(
                    0.0,
                    wrap(t * 0.16, 1.0) * h,
                    w,
                    (12.0 * u).max(2.0),
                    "#d1ecff",
                    a * 0.1,
                );
            }
            "raindrops" => {
                let src = image.clone();
                for i in 0..count(45) {
                    let r = (7.0 + rand(i * 8) * 17.0) * u;
                    let x = (0.03 + rand(i * 8 + 1) * 0.94) * w;
                    let y = (wrap(rand(i * 8 + 2) + t * (0.006 + rand(i * 8 + 3) * 0.025), 1.2)
                        - 0.1)
                        * h;
                    for yy in ((y - r * 1.45).max(0.0) as u32)..((y + r * 1.45).min(h) as u32) {
                        for xx in ((x - r).max(0.0) as u32)..((x + r).min(w) as u32) {
                            if ((xx as f64 - x) / r).powi(2)
                                + ((yy as f64 - y) / (r * 1.45)).powi(2)
                                <= 1.0
                            {
                                let sx = (x + (xx as f64 - x) * 0.68).clamp(0.0, w - 1.0) as u32;
                                let sy = (y + (yy as f64 - y) * 0.47).clamp(0.0, h - 1.0) as u32;
                                let q = src.get_pixel(sx, sy);
                                let p = image.get_pixel_mut(xx, yy);
                                for c in 0..3 {
                                    p[c] = (p[c] as f64 * (1.0 - a * 0.9) + q[c] as f64 * a * 0.9)
                                        as u8;
                                }
                            }
                        }
                    }
                    svg.body += &format!(
                        "<ellipse cx='{x}' cy='{y}' rx='{r}' ry='{}' fill='none' stroke='#d5eeff' stroke-width='{}' opacity='{}'/>",
                        r * 1.45,
                        u.max(0.35),
                        a * 0.25
                    );
                }
            }
            "rain" => {
                for i in 0..count(130) {
                    let y =
                        wrap(rand(i * 5 + 1) + t * (0.75 + rand(i * 5) * 0.6), 1.2) * h - h * 0.1;
                    let x = wrap(rand(i * 5 + 2) - t * 0.035, 1.1) * w;
                    let len = (20.0 + rand(i * 5 + 3) * 30.0) * u;
                    svg.line(
                        x,
                        y,
                        x - len * 0.055,
                        y + len,
                        1.5 * u,
                        "#c8dcff",
                        a * (0.2 + rand(i * 5 + 4) * 0.3),
                    );
                }
            }
            "snow" => {
                for i in 0..count(100) {
                    let y = wrap(rand(i * 6) + t * (0.028 + rand(i * 6 + 1) * 0.065), 1.1) * h
                        - h * 0.05;
                    let x = wrap(rand(i * 6 + 2) + (t * 0.3 + i as f64).sin() * 0.03, 1.0) * w;
                    svg.circle(
                        x,
                        y,
                        (1.0 + rand(i * 6 + 4) * 2.5) * u,
                        "#ffffff",
                        a * (0.4 + rand(i * 6 + 3) * 0.5),
                    );
                }
            }
            "bokeh" | "fireflies" | "fog" => {
                screen = true;
                let n = if id == "bokeh" {
                    22
                } else if id == "fireflies" {
                    40
                } else {
                    3
                };
                for i in 0..count(n) {
                    if id == "bokeh" {
                        let depth = rand(i * 8);
                        let x =
                            wrap(rand(i * 8 + 1) - t * (0.007 + depth * 0.018), 1.4) * w - w * 0.2;
                        let y = (rand(i * 8 + 2) + (t * 0.2 + i as f64).sin() * 0.04) * h;
                        let r = if depth < 0.2 {
                            6.0
                        } else if depth < 0.85 {
                            60.0 + depth * 100.0
                        } else {
                            280.0 + depth * 140.0
                        };
                        svg.glow(
                            x,
                            y,
                            r * u,
                            if depth < 0.2 { "#ffffff" } else { ink },
                            a * if depth > 0.85 {
                                0.09
                            } else if depth < 0.2 {
                                0.8
                            } else {
                                0.3
                            },
                        );
                    } else if id == "fireflies" {
                        let x = (rand(i * 6) + (t * 0.35 + i as f64).sin() * 0.035) * w;
                        let y =
                            (0.25 + rand(i * 6 + 1) * 0.65 + (t * 0.26 + i as f64).cos() * 0.025)
                                * h;
                        let alpha = (0.35
                            + 0.65 * ((t * (0.8 + rand(i * 6 + 2)) + i as f64).sin() + 1.0) / 2.0)
                            * a;
                        svg.glow(x, y, (6.0 + rand(i * 6 + 3) * 8.0) * u, "#fff4be", alpha);
                        svg.circle(x, y, 1.3 * u, "#fff9e0", alpha);
                    } else {
                        let x = (0.15 + i as f64 * 0.35 + (t * 0.08 + i as f64).sin() * 0.12) * w;
                        let y = (0.8 + (t * 0.06 + i as f64).sin() * 0.08) * h;
                        svg.body += &format!("<g transform='translate({x} {y}) scale(1 .28)'>");
                        svg.glow(0.0, 0.0, w * (0.35 + rand(i) * 0.1), "#dde6f5", a * 0.22);
                        svg.body += "</g>";
                    }
                }
            }
            "sakura" | "leaves" | "hearts" => {
                let count_base = if id == "sakura" {
                    65
                } else if id == "leaves" {
                    42
                } else {
                    24
                };
                let offset = if id == "leaves" {
                    901
                } else if id == "hearts" {
                    1703
                } else {
                    0
                };
                let rdm = |i: usize| random(seed.wrapping_add(offset), i as u32);
                for i in 0..count(count_base) {
                    let phase = wrap(rdm(i * 8) + t * (0.035 + rdm(i * 8 + 1) * 0.05), 1.0);
                    let x = wrap(
                        rdm(i * 8 + 2) - phase * 0.35 + (t * 0.5 + i as f64).sin() * 0.02,
                        1.2,
                    ) * w
                        - w * 0.1;
                    let y = if id == "hearts" {
                        (1.1 - phase * 1.2) * h
                    } else {
                        (phase * 1.2 - 0.1) * h
                    };
                    let r = (if id == "sakura" { 4.0 } else { 9.0 }
                        + rdm(i * 8 + 3) * if id == "sakura" { 8.0 } else { 20.0 })
                        * u;
                    let angle = rdm(i * 8 + 4) * 360.0 + t * (rdm(i * 8 + 5) - 0.5) * 60.0;
                    let transform = format!("translate({x} {y}) rotate({angle})");
                    let d = if id == "hearts" {
                        format!(
                            "M0 {r} C{} {} {} {} 0 {} C{} {} {} {} 0 {r}",
                            -r * 2.0,
                            -r * 0.25,
                            -r,
                            -r * 1.5,
                            -r * 0.55,
                            r,
                            -r * 1.5,
                            r * 2.0,
                            -r * 0.25
                        )
                    } else {
                        format!(
                            "M0 {} C{} {} {} {} 0 {r} C{} {} {} {} 0 {}",
                            -r,
                            r * 1.4,
                            -r * 0.4,
                            r * 0.7,
                            r * 0.7,
                            -r * 0.7,
                            r * 0.7,
                            -r * 1.4,
                            -r * 0.4,
                            -r
                        )
                    };
                    let c = if id == "sakura" {
                        if i % 2 == 0 { "#ffb7c5" } else { "#ffcce6" }
                    } else if id == "hearts" {
                        "#ff9bb8"
                    } else {
                        ["#df9a3f", "#b96431", "#dbbc65"][i % 3]
                    };
                    svg.path(&d, c, a * (0.55 + rdm(i * 8 + 6) * 0.4), &transform);
                }
            }
            "elven" => {
                let chars: Vec<_> =
                    "ㄅㄆㄇㄈㄉㄊㄋㄌㄍㄎㄏㄐㄑㄒㄓㄔㄕㄖㄗㄘㄙㄧㄨㄩㄚㄛㄜㄝㄞㄟㄠㄡㄢㄣㄤㄥㄦ"
                        .chars()
                        .collect();
                for i in 0..count(10) {
                    let cycle = wrap(t * 0.11 + rand(i * 7), 1.0);
                    let x =
                        w * (0.22 + rand(i * 7 + 1) * 0.56) + (t * 0.5 + i as f64).sin() * 12.0 * u;
                    let y = h * (0.9 - cycle * 0.45);
                    svg.body += &format!(
                        "<text x='{x}' y='{y}' text-anchor='middle' fill='#edfff9' font-family='Noto Sans TC' font-size='{}' opacity='{}'>{}</text>",
                        (30.0 + rand(i * 7 + 2) * 30.0) * u,
                        (cycle * PI).sin() * a * 0.85,
                        chars[(rand(i * 7 + 3) * chars.len() as f64) as usize]
                    );
                }
            }
            "embers" | "stars" | "dandelion" => {
                screen = id != "dandelion";
                let rdm = |i: usize| random(seed.wrapping_add(901), i as u32);
                for i in 0..count(if id == "stars" {
                    130
                } else if id == "embers" {
                    90
                } else {
                    35
                }) {
                    if id == "embers" {
                        let phase = wrap(rdm(i * 5) + t * (0.08 + rdm(i * 5 + 1) * 0.12), 1.0);
                        let x = (rdm(i * 5 + 2) + (t * 0.7 + i as f64).sin() * 0.045) * w;
                        let y = (1.0 - phase) * h;
                        let r = (1.0 + rdm(i * 5 + 3) * 3.5) * u;
                        svg.line(
                            x,
                            y,
                            x - r * 0.3,
                            y + r * (1.0 + rdm(i * 5 + 4) * 3.0),
                            r.max(0.6),
                            if i % 3 == 0 { "#ffe5a2" } else { "#ff9e42" },
                            a * (phase * PI).sin(),
                        );
                    } else if id == "stars" {
                        let x = rdm(i * 5) * w;
                        let y = rdm(i * 5 + 1) * h;
                        let r = (0.5 + rdm(i * 5 + 2) * 1.8) * u;
                        svg.circle(
                            x,
                            y,
                            r,
                            "#e4efff",
                            a * (0.2
                                + 0.8 * ((t * (0.4 + rdm(i * 5 + 3)) + i as f64).sin() + 1.0)
                                    / 2.0),
                        );
                        if i % 12 == 0 {
                            svg.line(x - r * 3.0, y, x + r * 3.0, y, 0.6 * u, "#e4efff", a);
                            svg.line(x, y - r * 3.0, x, y + r * 3.0, 0.6 * u, "#e4efff", a);
                        }
                    } else {
                        let x = (wrap(rdm(i * 5) + t * 0.035, 1.2) - 0.1) * w;
                        let y =
                            (0.1 + rdm(i * 5 + 1) * 0.8 + (t * 0.25 + i as f64).sin() * 0.035) * h;
                        let r = (7.0 + rdm(i * 5 + 2) * 12.0) * u;
                        svg.line(x, y + r, x, y - r * 0.3, u * 0.7, "#f6f5de", a * 0.6);
                        for j in 0..9 {
                            let theta = PI + j as f64 / 8.0 * PI;
                            svg.line(
                                x,
                                y - r * 0.3,
                                x + theta.cos() * r,
                                y + theta.sin() * r - r * 0.3,
                                u * 0.7,
                                "#f6f5de",
                                a * 0.6,
                            );
                        }
                    }
                }
            }
            "confetti" | "butterflies" | "bubbles" => {
                let rdm = |i: usize| random(seed.wrapping_add(1703), i as u32);
                for i in 0..count(if id == "confetti" {
                    95
                } else if id == "butterflies" {
                    14
                } else {
                    26
                }) {
                    let phase = wrap(rdm(i * 7) + t * (0.02 + rdm(i * 7 + 1) * 0.055), 1.0);
                    let x = wrap(rdm(i * 7 + 2) + (t * 0.4 + i as f64).sin() * 0.025, 1.0) * w;
                    let y = if id == "confetti" {
                        (phase * 1.2 - 0.1) * h
                    } else {
                        (1.15 - phase * 1.3) * h
                    };
                    let r = (12.0 + rdm(i * 7 + 3) * 44.0) * u;
                    if id == "bubbles" {
                        svg.body += &format!(
                            "<circle cx='{x}' cy='{y}' r='{r}' fill='{ink}' fill-opacity='.04' stroke='{ink}' stroke-width='{}' opacity='{}'/>",
                            (1.8 * u).max(0.5),
                            a * 0.6
                        );
                        svg.line(
                            x - r * 0.45,
                            y - r * 0.55,
                            x - r * 0.1,
                            y - r * 0.72,
                            u,
                            "#ffffff",
                            a * 0.5,
                        );
                    } else if id == "confetti" {
                        let transform = format!(
                            "translate({x} {y}) rotate({}) scale({} 1)",
                            rdm(i * 7 + 3) * 360.0 + t * (rdm(i * 7 + 4) * 4.0 - 2.0) * 180.0 / PI,
                            0.15 + 0.85 * (t * 2.0 + i as f64).cos().abs()
                        );
                        svg.path(
                            &format!(
                                "M{} {} h{} v{} h{} Z",
                                -4.0 * u,
                                -7.0 * u,
                                10.0 * u,
                                14.0 * u,
                                -10.0 * u
                            ),
                            ["#ffd166", "#ff8fa3", "#8bd3dd", "#c4b5fd", "#f8fafc"][i % 5],
                            a * 0.8,
                            &transform,
                        );
                    } else {
                        let flap =
                            0.18 + 0.82 * (t * (5.0 + rdm(i * 5 + 4) * 3.0) + i as f64).sin().abs();
                        for side in [-1.0, 1.0] {
                            svg.body += &format!(
                                "<ellipse cx='{}' cy='{}' rx='{}' ry='{}' fill='{}' opacity='{}'/>",
                                x + side * r * 0.55 * flap,
                                y - r * 0.25,
                                r * 0.65 * flap,
                                r * 0.8,
                                if i % 2 == 0 { ink } else { "#cfb7ff" },
                                a * 0.75
                            );
                        }
                        svg.rect(x - u, y - r * 0.6, 2.0 * u, r * 1.5, "#fff4d9", a);
                    }
                }
            }
            "fireworks" | "ripple" | "beatRays" => {
                screen = true;
                if id == "beatRays" {
                    let radius = w.hypot(h) * 0.56;
                    for i in 0..count(36) {
                        let angle = i as f64 / count(36) as f64 * TAU + rand(i) * 0.06;
                        let inner = radius * (0.3 + rand(i + 70) * 0.35);
                        let outer = radius * (1.0 + rhythm.pulse * 0.12);
                        svg.line(
                            w / 2.0 + angle.cos() * inner,
                            h / 2.0 + angle.sin() * inner,
                            w / 2.0 + angle.cos() * outer,
                            h / 2.0 + angle.sin() * outer,
                            (1.0 + rand(i + 110) * 3.0) * u,
                            ink,
                            a * rhythm.pulse * 0.75,
                        );
                    }
                } else {
                    for &(at, strength, key) in &rhythm.events {
                        let age = (time - at) * speed;
                        if !(0.0..=1.8).contains(&age) {
                            continue;
                        }
                        if id == "ripple" {
                            svg.body += &format!(
                                "<circle cx='{}' cy='{}' r='{}' fill='none' stroke='{ink}' stroke-width='{}' opacity='{}'/>",
                                w / 2.0,
                                h / 2.0,
                                (age * w.hypot(h) * 0.4).max(1.0),
                                (2.0 + 4.0 * (1.0 - age / 1.8)) * u,
                                a * strength * (1.0 - age / 1.8) * 0.8
                            );
                        } else {
                            let rdm = |i: usize| random(seed.wrapping_add(key), i as u32);
                            let x = w * (0.15 + rdm(1) * 0.7);
                            let y = h * (0.2 + rdm(2) * 0.4);
                            for i in 0..count(48) {
                                let angle = rdm(i * 6 + 3) * TAU;
                                let speed = (180.0 + rdm(i * 6 + 4) * 540.0) * u;
                                svg.circle(
                                    x + angle.cos() * speed * age,
                                    y + angle.sin() * speed * age + 216.0 * u * age * age,
                                    2.5 * u,
                                    [
                                        "#ffffff", "#ffd166", "#ff6b6b", "#4ecdc4", "#c792ea",
                                        "#ff9f43",
                                    ][i % 6],
                                    (1.0 - age / 1.8) * strength * a,
                                );
                            }
                        }
                    }
                }
            }
            "spectrum" => {
                let settings = &settings["spectrum"];
                let x = num(settings, "x", 0.5) * w;
                let y = num(settings, "y", 0.8) * h;
                let scale = num(settings, "scale", 0.8);
                let width = w * scale;
                let height = w.min(h) * 0.25 * scale;
                match settings["mode"].as_str().unwrap_or("bars") {
                    "waveform" => {
                        for i in 1..32 {
                            svg.line(
                                x - width / 2.0 + (i - 1) as f64 / 31.0 * width,
                                y - rhythm.waveform[i - 1] * height,
                                x - width / 2.0 + i as f64 / 31.0 * width,
                                y - rhythm.waveform[i] * height,
                                (2.0 * u).max(1.0),
                                ink,
                                a,
                            );
                        }
                    }
                    "circle" => {
                        let radius = w.min(h) * 0.19 * scale;
                        for i in 0..64 {
                            let level = rhythm.bands[if i < 32 { i } else { 63 - i }];
                            let theta = i as f64 / 64.0 * TAU - PI / 2.0;
                            svg.line(
                                x + theta.cos() * radius,
                                y + theta.sin() * radius,
                                x + theta.cos() * (radius + height * level),
                                y + theta.sin() * (radius + height * level),
                                (3.0 * u).max(1.0),
                                ink,
                                a,
                            );
                        }
                    }
                    _ => {
                        for i in 0..32 {
                            let height = height * rhythm.bands[i];
                            svg.rect(
                                x - width / 2.0 + i as f64 * width / 32.0,
                                y - height,
                                width / 32.0 * 0.65,
                                height,
                                ink,
                                a,
                            );
                        }
                    }
                }
            }
            "ribbons" | "aurora" => {
                screen = true;
                for i in 0..count(if id == "aurora" { 4 } else { 5 }) {
                    let mut d = String::new();
                    for j in 0..=64 {
                        let (x, y) = if id == "aurora" {
                            let y = j as f64 / 64.0 * h * 0.65;
                            (
                                w * (0.12 + i as f64 * 0.25)
                                    + (y / h * 7.0 + t * 0.22 + i as f64 * 1.7).sin() * w * 0.1,
                                y,
                            )
                        } else {
                            (
                                j as f64 / 64.0 * w,
                                h * (0.25 + rand(i + 11) * 0.5)
                                    + (j as f64 / 64.0 * TAU + t * 0.45 + i as f64).sin()
                                        * h
                                        * 0.16,
                            )
                        };
                        d += &format!("{} {x} {y} ", if j == 0 { "M" } else { "L" });
                    }
                    svg.body += &format!(
                        "<path d='{d}' fill='none' stroke='{}' stroke-width='{}' opacity='{}'/>",
                        if i % 2 == 0 { ink } else { "#d8b4fe" },
                        if id == "aurora" {
                            (45.0 + rand(i) * 35.0) * u
                        } else {
                            (5.0 + rand(i) * 12.0) * u
                        },
                        a * 0.27
                    );
                }
            }
            "lightLeak" | "lightSweep" => {
                screen = true;
                let phase = if id == "lightLeak" {
                    wrap(t, 8.0) / 4.0
                } else {
                    wrap(t, 5.0) / 5.0
                };
                if phase < 1.0 {
                    let width = w * if id == "lightLeak" { 0.22 } else { 0.10 };
                    let x = -w * 0.3 + phase * w * 1.6;
                    let c = if id == "lightLeak" { "#ff9a5c" } else { ink };
                    svg.body += &format!(
                        "<defs><linearGradient id='sweep'><stop offset='0' stop-color='{c}' stop-opacity='0'/><stop offset='.5' stop-color='{c}'/><stop offset='1' stop-color='{c}' stop-opacity='0'/></linearGradient></defs><rect x='{}' y='{}' width='{}' height='{}' fill='url(#sweep)' opacity='{}' transform='rotate(16 {x} {})'/>",
                        x - width,
                        -h,
                        width * 2.0,
                        h * 3.0,
                        a * 0.65 * (phase * PI).sin(),
                        h / 2.0
                    );
                }
            }
            "sunRays" => {
                screen = true;
                let length = w.hypot(h) * 1.4;
                for i in 0..count(10) {
                    let angle = (-1.05
                        + i as f64 / count(10).saturating_sub(1).max(1) as f64 * 1.4
                        + (t * 0.14 + i as f64).sin() * 0.06)
                        * 180.0
                        / PI;
                    let spread = length * (0.025 + rand(i + 40) * 0.035);
                    svg.path(
                        &format!("M0 0 L{} {length} L{spread} {length} Z", -spread),
                        "#fff4c7",
                        a * (0.08 + rand(i) * 0.1),
                        &format!("translate({} {}) rotate({angle})", w * 0.18, -h * 0.15),
                    );
                }
            }
            "starbursts" => {
                screen = true;
                for i in 0..count(7) {
                    let x = (0.08 + rand(i * 4) * 0.84) * w;
                    let y = (0.1 + rand(i * 4 + 1) * 0.8) * h;
                    let breath = 0.3 + 0.7 * ((t * 1.1 + i as f64 * 2.0).sin() + 1.0) / 2.0;
                    let r = (45.0 + rand(i * 4 + 2) * 110.0) * u;
                    svg.glow(x, y, r, ink, a * breath * 0.4);
                    svg.path(
                        &format!(
                            "M{} 0 Q{} {} 0 {} Q{} {} {r} 0 Q{} {} 0 {} Q{} {} {} 0",
                            -r,
                            -r * 0.08,
                            -r * 0.04,
                            -r * 0.5,
                            r * 0.08,
                            -r * 0.04,
                            r * 0.08,
                            r * 0.04,
                            r * 0.5,
                            -r * 0.08,
                            r * 0.04,
                            -r
                        ),
                        "#ffffff",
                        a * breath * 0.7,
                        &format!("translate({x} {y})"),
                    );
                }
            }
            "ambilight" => {
                screen = true;
                let alpha = a
                    * (0.16
                        + (1.0 + (t * 0.6).sin()) * 0.06
                        + rhythm.energy * 0.18
                        + rhythm.pulse * 0.2);
                let r = w.min(h) * 0.4;
                for (x, y) in [(0.0, h / 2.0), (w, h / 2.0), (w / 2.0, 0.0), (w / 2.0, h)] {
                    svg.glow(x, y, r, ink, alpha);
                }
            }
            "vignette" => {
                svg.body += &format!(
                    "<defs><radialGradient id='vignette'><stop offset='.25' stop-color='#000000' stop-opacity='0'/><stop offset='1' stop-color='#000000' stop-opacity='{}'/></radialGradient></defs>",
                    (a * (0.65 + rhythm.energy * 0.15)).min(0.9)
                );
                svg.rect(0.0, 0.0, w, h, "url(#vignette)", 1.0);
            }
            "strobe" => {
                screen = true;
                svg.rect(0.0, 0.0, w, h, ink, rhythm.pulse * a * 0.35);
            }
            "filmGrain" => {
                let tick = (t * 24.0).floor() as u32;
                for i in 0..count(1400) {
                    let x = random(seed.wrapping_add(tick), i as u32 * 3) * w;
                    let y = random(seed.wrapping_add(tick), i as u32 * 3 + 1) * h;
                    let size = ((1.0 + random(seed.wrapping_add(tick), i as u32 * 3 + 2) * 2.0)
                        * u)
                        .max(0.6);
                    svg.rect(
                        x,
                        y,
                        size,
                        size,
                        if i % 2 == 0 { "#000000" } else { "#ffffff" },
                        a * 0.22,
                    );
                }
            }
            "letterbox" => {
                svg.rect(0.0, 0.0, w, h * 0.12, "#000000", a);
                svg.rect(0.0, h * 0.88, w, h * 0.12, "#000000", a);
            }
            _ => return Err(format!("尚未實作特效：{id}")),
        }
        if !svg.body.is_empty() {
            let overlay = raster.svg(&svg.body, image.width(), image.height())?;
            let size = resvg::tiny_skia::IntSize::from_wh(image.width(), image.height()).unwrap();
            let mut base = resvg::tiny_skia::Pixmap::from_vec(image.as_raw().clone(), size)
                .ok_or("特效影格格式錯誤")?;
            let paint = resvg::tiny_skia::PixmapPaint {
                blend_mode: if screen {
                    resvg::tiny_skia::BlendMode::Screen
                } else {
                    resvg::tiny_skia::BlendMode::SourceOver
                },
                ..Default::default()
            };
            base.draw_pixmap(
                0,
                0,
                overlay.as_ref(),
                &paint,
                resvg::tiny_skia::Transform::identity(),
                None,
            );
            image.as_mut().copy_from_slice(base.data());
        }
    }
    Ok(())
}

pub fn defaults() -> Value {
    json!({"enabled":[],"intensity":0.7,"speed":1.0,"density":1.0,"color":"#a5e6cf","quality":"standard","spectrum":{"mode":"bars","x":0.5,"y":0.8,"scale":0.8},"mirrorAxis":"horizontal","kaleidoscopeSegments":6,"seed":42,"perEffect":{}})
}
