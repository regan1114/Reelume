use crate::{app::Reelume, theme};
use eframe::egui;
use reelume_native::{
    editing, logos,
    project::{Extra, Project},
    storage::MediaRecord,
};
use serde_json::json;

pub(crate) fn controls(ui: &mut egui::Ui, p: &Project, m: &MediaRecord, style: &mut Extra) -> bool {
    theme::section(ui, "Logo 位置");
    let mut current = if style.get("position").and_then(|v| v.as_str()) == Some("custom") {
        "custom"
    } else {
        logos::position(p, m, style)
    };
    let mut changed = false;
    for row in logos::POSITIONS.chunks(2) {
        ui.horizontal(|ui| {
            for &(id, label) in row {
                if ui
                    .add_sized(
                        [80.0, 40.0],
                        egui::Button::new(label).selected(id == current),
                    )
                    .clicked()
                {
                    let scale = style.get("scale").and_then(|v| v.as_f64()).unwrap_or(0.15);
                    if id != "custom" {
                        style.extend(logos::placement(p, m, id, scale));
                    } else {
                        style.insert("position".into(), json!(id));
                    }
                    current = id;
                    changed = true;
                }
            }
        });
    }
    let mut size = style.get("scale").and_then(|v| v.as_f64()).unwrap_or(0.15) * 100.0;
    if ui
        .add(
            egui::Slider::new(&mut size, 5.0..=50.0)
                .text("Logo 大小")
                .suffix("%"),
        )
        .changed()
    {
        style.insert("scale".into(), json!(size / 100.0));
        if current != "custom" {
            style.extend(logos::placement(p, m, current, size / 100.0));
        }
        changed = true;
    }
    if current == "custom" {
        for (key, label, dimension) in [("x", "位置 X", p.width), ("y", "位置 Y", p.height)] {
            let mut value =
                style.get(key).and_then(|v| v.as_f64()).unwrap_or(0.0) * dimension as f64;
            if ui
                .add(
                    egui::DragValue::new(&mut value)
                        .range(-(dimension as f64) * 2.0..=dimension as f64 * 2.0)
                        .prefix(format!("{label} "))
                        .suffix(" px"),
                )
                .changed()
            {
                style.insert(key.into(), json!(value / dimension as f64));
                changed = true;
            }
        }
    }
    changed
}
impl Reelume {
    pub(crate) fn logo_library(&mut self, ui: &mut egui::Ui) {
        if ui
            .add_enabled(!self.busy, egui::Button::new("＋ 匯入 Logo"))
            .clicked()
        {
            self.choose_media(true);
        }
        ui.small("PNG、JPG、WebP；匯入一次可在其他專案選用。");
        let selected = self
            .project
            .clips
            .iter()
            .find(|c| Some(c.id) == self.selected && c.extra.get("logo") == Some(&json!(true)))
            .cloned();
        let items = self
            .workspace
            .as_ref()
            .map(|w| {
                w.media
                    .iter()
                    .filter(|m| {
                        !w.preferences.removed_logo_ids.contains(&m.id)
                            && (w.preferences.shared_logo_ids.contains(&m.id)
                                || self.project.logo_media_ids.contains(&m.id))
                    })
                    .cloned()
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        if let Some(c) = &selected {
            self.logo_choice = c.media_id;
        }
        if self.logo_choice.is_none() {
            self.logo_choice = selected
                .as_ref()
                .and_then(|c| c.media_id)
                .or_else(|| items.first().map(|m| m.id));
        }
        for m in &items {
            ui.horizontal(|ui| {
                if ui
                    .selectable_label(self.logo_choice == Some(m.id), &m.name)
                    .clicked()
                {
                    self.logo_choice = Some(m.id);
                }
                if ui
                    .small_button("移除")
                    .on_hover_text("從共用 Logo 清單移除；舊影片保留")
                    .clicked()
                {
                    if let Some(w) = &mut self.workspace {
                        if let Err(e) = w.remove_shared_logo(m.id) {
                            self.fail(e);
                        } else {
                            self.logo_choice = None;
                        }
                    }
                }
            });
        }
        let Some(m) = self
            .logo_choice
            .and_then(|id| items.iter().find(|m| m.id == id))
            .or_else(|| items.first())
        else {
            ui.label("匯入 Logo 後即可設定位置與大小。");
            return;
        };
        let clip = selected.filter(|c| c.media_id == Some(m.id));
        let mut style = clip.as_ref().map(|c| c.extra.clone()).unwrap_or_else(|| {
            self.workspace
                .as_ref()
                .map(|w| w.preferences.logo_style.clone())
                .unwrap_or_default()
        });
        if !style.contains_key("x") {
            style.extend(logos::placement(&self.project, m, "top-right", 0.15));
        }
        let locked = clip.as_ref().is_some_and(|c| {
            self.project
                .tracks
                .iter()
                .any(|t| t.id == c.track_id && t.locked)
        });
        if ui
            .add_enabled_ui(!locked, |ui| controls(ui, &self.project, m, &mut style))
            .inner
        {
            if let Some(mut c) = clip.clone() {
                for key in ["x", "y", "scale", "position"] {
                    if let Some(v) = style.get(key) {
                        c.extra.insert(key.into(), v.clone());
                    }
                }
                let media = self.media();
                let frame = self.frame;
                self.edit(|p| editing::patch_clip(p, c, &media, frame));
                if self.error {
                    return;
                }
            }
            if let Some(w) = &mut self.workspace {
                let mut prefs = w.preferences.clone();
                for key in ["x", "y", "scale", "position"] {
                    if let Some(v) = style.get(key) {
                        prefs.logo_style.insert(key.into(), v.clone());
                    }
                }
                if let Err(e) = w.save_preferences(prefs) {
                    self.fail(e);
                }
            }
        }
        if locked {
            ui.label("請先解鎖 Logo 所在軌道。");
        }
        if ui
            .add_enabled(
                !self.busy && m.path.is_file(),
                egui::Button::new(if clip.is_some() {
                    "再加入一個 Logo"
                } else {
                    "加入影片"
                }),
            )
            .clicked()
        {
            if let Some(w) = &mut self.workspace {
                let mut prefs = w.preferences.clone();
                prefs.logo_style = style
                    .into_iter()
                    .filter(|(k, _)| ["x", "y", "scale", "position"].contains(&k.as_str()))
                    .collect();
                if let Err(e) = w.save_preferences(prefs) {
                    self.fail(e);
                    return;
                }
            }
            self.add_media(m.id, true);
        }
        ui.small("位置、大小會記住；角落依 Logo 比例保留 3% 邊距。");
    }
}
