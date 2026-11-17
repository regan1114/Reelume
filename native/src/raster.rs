use crate::{
    editing::{number, text},
    project::{Clip, Result},
};
use resvg::{
    tiny_skia::{Mask, PathBuilder, Pixmap, PixmapPaint, Transform},
    usvg,
};
use serde_json::Value;
use skrifa::{MetadataProvider, prelude::Size};
use std::{fs, path::Path};
fn xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}
fn color(s: &str) -> Result<&str> {
    if s.len() == 7 && s.starts_with('#') && s[1..].bytes().all(|b| b.is_ascii_hexdigit()) {
        Ok(s)
    } else {
        Err("無效色彩".into())
    }
}
pub fn has_karaoke(c: &Clip) -> bool {
    let Some(k) = c.extra.get("karaoke") else {
        return false;
    };
    if c.kind != "text" || k["enabled"] != true {
        return false;
    }
    let Some(words) = k["words"].as_array() else {
        return false;
    };
    if words.is_empty() {
        return false;
    }
    let mut previous = i64::MIN;
    let mut joined = String::new();
    for w in words {
        let (Some(a), Some(b), Some(t)) =
            (w["start"].as_i64(), w["end"].as_i64(), w["text"].as_str())
        else {
            return false;
        };
        if b <= a || a < previous {
            return false;
        }
        previous = b;
        joined += t;
    }
    joined == text(c, "text", &c.name)
}
struct Region {
    from: f64,
    to: f64,
    left: f32,
    right: f32,
    top: f32,
    bottom: f32,
}
pub struct RasterFrame {
    base: Pixmap,
    highlight: Option<Pixmap>,
    regions: Vec<Region>,
    offset: f64,
}
impl RasterFrame {
    pub fn save(&self, path: &Path, relative: u64) -> Result<()> {
        let mut output = self.base.clone();
        if let Some(highlight) = &self.highlight {
            let mut builder = PathBuilder::new();
            let at = relative as f64 + self.offset;
            let mut any = false;
            for r in &self.regions {
                let progress = ((at - r.from) / (r.to - r.from)).clamp(0.0, 1.0) as f32;
                if progress > 0.0 {
                    if let Some(rect) = resvg::tiny_skia::Rect::from_ltrb(
                        r.left,
                        r.top,
                        r.left + (r.right - r.left) * progress,
                        r.bottom,
                    ) {
                        builder.push_rect(rect);
                        any = true;
                    }
                }
            }
            if any {
                if let Some(path) = builder.finish() {
                    let mut mask =
                        Mask::new(output.width(), output.height()).ok_or("無法配置字幕遮罩")?;
                    mask.fill_path(
                        &path,
                        resvg::tiny_skia::FillRule::Winding,
                        true,
                        Transform::identity(),
                    );
                    output.draw_pixmap(
                        0,
                        0,
                        highlight.as_ref(),
                        &PixmapPaint::default(),
                        Transform::identity(),
                        Some(&mask),
                    );
                }
            }
        }
        output.save_png(path).map_err(|e| e.to_string())
    }
}
pub struct Rasterizer {
    options: usvg::Options<'static>,
    manifest: Vec<Value>,
}
impl Rasterizer {
    pub fn shared() -> Result<std::sync::Arc<Self>> {
        type Entry = (Option<std::time::SystemTime>, std::sync::Arc<Rasterizer>);
        static CACHE: std::sync::Mutex<Option<Entry>> = std::sync::Mutex::new(None);
        let stamp =
            fs::metadata(crate::workspace::Workspace::default_root().join("fonts/manifest.json"))
                .and_then(|m| m.modified())
                .ok();
        let mut cache = CACHE.lock().map_err(|_| "字型快取無法開啟")?;
        if let Some((old, value)) = &*cache {
            if *old == stamp {
                return Ok(value.clone());
            }
        }
        let value = std::sync::Arc::new(Self::new()?);
        *cache = Some((stamp, value.clone()));
        Ok(value)
    }

    pub fn new() -> Result<Self> {
        let root = crate::render::fonts_root();
        let mut manifest = crate::fonts::list()?;
        manifest.retain(|f| {
            f["custom"] != true
                || f["file"]
                    .as_str()
                    .is_some_and(|file| std::path::Path::new(file).is_file())
        });
        let mut options = usvg::Options::default();
        for f in &manifest {
            if let Some(file) = f["file"].as_str() {
                options
                    .fontdb_mut()
                    .load_font_data(fs::read(root.join(file)).map_err(|e| e.to_string())?);
            }
        }
        Ok(Self { options, manifest })
    }
    pub fn svg(&self, body: &str, w: u32, h: u32) -> Result<Pixmap> {
        let data = format!(
            "<svg xmlns='http://www.w3.org/2000/svg' width='{w}' height='{h}'>{body}</svg>"
        );
        let tree = usvg::Tree::from_str(&data, &self.options).map_err(|e| e.to_string())?;
        let mut pixmap = Pixmap::new(w, h).ok_or("無法配置特效圖層")?;
        resvg::render(&tree, Transform::identity(), &mut pixmap.as_mut());
        Ok(pixmap)
    }
    pub fn prepare(&self, c: &Clip, w: u32, h: u32, project_width: u32) -> Result<RasterFrame> {
        let ink = color(text(c, "color", "#ffffff"))?;
        let (wf, hf) = (w as f64, h as f64);
        let size = number(c, "fontSize", 70.0) * wf / project_width as f64;
        let value = text(c, "text", &c.name);
        let lines: Vec<_> = value.split('\n').collect();
        let top = hf / 2.0 - (lines.len() - 1) as f64 * size * 1.4 / 2.0;
        let family = self
            .manifest
            .iter()
            .find(|f| f["id"] == text(c, "fontId", "notosanstc"))
            .and_then(|f| f["family"].as_str());
        let svg = |ink: &str, outline: f64| -> String {
            let body = if c.kind == "shape" {
                if text(c, "shape", "rectangle") == "circle" {
                    format!(
                        "<ellipse cx='{}' cy='{}' rx='{}' ry='{}' fill='{ink}'/>",
                        wf / 2.0,
                        hf / 2.0,
                        hf * 0.24,
                        hf * 0.24
                    )
                } else {
                    format!(
                        "<rect x='{}' y='{}' width='{}' height='{}' rx='{}' fill='{ink}'/>",
                        wf * 0.2,
                        hf * 0.3,
                        wf * 0.6,
                        hf * 0.4,
                        hf * 0.02
                    )
                }
            } else {
                lines.iter().enumerate().map(|(i,line)|format!("<text id='line-{i}' xml:space='preserve' x='{}' y='{}' text-anchor='middle' fill='{ink}' font-family='{}, Noto Sans TC' font-weight='400' font-size='{size}' stroke='black' stroke-width='{outline}' stroke-linejoin='round' paint-order='stroke fill'>{}</text>",wf/2.0,top+i as f64*size*1.4+size*0.35,xml(family.unwrap_or("Noto Sans TC")),xml(line))).collect()
            };
            format!("<svg xmlns='http://www.w3.org/2000/svg' width='{w}' height='{h}'>{body}</svg>")
        };
        let tree = usvg::Tree::from_str(
            &svg(
                ink,
                number(c, "textOutline", 0.0) * 2.0 * wf / project_width as f64,
            ),
            &self.options,
        )
        .map_err(|e| e.to_string())?;
        let mut base = Pixmap::new(w, h).ok_or("無法配置文字圖層")?;
        resvg::render(&tree, Transform::identity(), &mut base.as_mut());
        let mut regions = vec![];
        let mut highlight = None;
        let offset = c
            .extra
            .get("karaoke")
            .and_then(|v| v["offset"].as_f64())
            .unwrap_or(0.0);
        if has_karaoke(c) {
            let k = &c.extra["karaoke"];
            let tree = usvg::Tree::from_str(
                &svg(color(k["color"].as_str().unwrap_or("#ffe27a"))?, 0.0),
                &self.options,
            )
            .map_err(|e| e.to_string())?;
            let mut pixmap = Pixmap::new(w, h).ok_or("無法配置逐字圖層")?;
            resvg::render(&tree, Transform::identity(), &mut pixmap.as_mut());
            highlight = Some(pixmap);
            let mut words = vec![];
            let mut byte = 0;
            for word in k["words"].as_array().unwrap() {
                let end = byte + word["text"].as_str().unwrap().len();
                words.push((
                    byte,
                    end,
                    word["start"].as_f64().unwrap(),
                    word["end"].as_f64().unwrap(),
                ));
                byte = end;
            }
            let mut line_offset = 0;
            for (line_index, line) in lines.iter().enumerate() {
                if let Some(usvg::Node::Text(node)) = tree.node_by_id(&format!("line-{line_index}"))
                {
                    let mut glyph_ranges = vec![];
                    let mut byte = line_offset;
                    for span in node.layouted() {
                        for glyph in &span.positioned_glyphs {
                            let x = glyph.transform().tx;
                            let advance =
                                tree.fontdb()
                                    .with_face_data(glyph.font, |data, index| {
                                        let font = skrifa::FontRef::from_index(data, index).ok()?;
                                        let location =
                                            font.axes().location(span.variations.iter().map(|v| {
                                                (skrifa::Tag::from_be_bytes(v.tag), v.value)
                                            }));
                                        font.glyph_metrics(Size::new(glyph.font_size()), &location)
                                            .advance_width(skrifa::GlyphId::new(glyph.id.0))
                                    })
                                    .flatten()
                                    .unwrap_or(glyph.font_size());
                            glyph_ranges.push((byte, byte + glyph.text.len(), x, x + advance));
                            byte += glyph.text.len();
                        }
                    }
                    for &(from, to, a, b) in &words {
                        let selected: Vec<_> = glyph_ranges
                            .iter()
                            .filter(|(lo, hi, _, _)| *lo < to && *hi > from)
                            .collect();
                        if selected.is_empty() {
                            continue;
                        }
                        let left = selected.iter().map(|v| v.2).fold(f32::INFINITY, f32::min);
                        let right = selected
                            .iter()
                            .map(|v| v.3)
                            .fold(f32::NEG_INFINITY, f32::max);
                        let y = top + line_index as f64 * size * 1.4 + size * 0.35;
                        regions.push(Region {
                            from: a,
                            to: b,
                            left,
                            right,
                            top: (y - size * 1.1) as f32,
                            bottom: (y + size * 0.4) as f32,
                        });
                    }
                }
                line_offset += line.len() + 1;
            }
        }
        Ok(RasterFrame {
            base,
            highlight,
            regions,
            offset,
        })
    }
    pub fn render(&self, c: &Clip, w: u32, h: u32, project_width: u32, path: &Path) -> Result<()> {
        self.prepare(c, w, h, project_width)?.save(path, 0)
    }
}
