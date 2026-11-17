use crate::{app::Reelume, theme};
use eframe::egui;
use reelume_native::{
    editing, effects,
    project::{Extra, Track},
};
use serde_json::{Value, json};
use uuid::Uuid;
impl Reelume {
    pub fn effects_library(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if ui
                .selectable_value(&mut self.effects_timed, false, "全片效果")
                .clicked()
            {
                self.selected = None;
                self.selection.clear();
            }
            ui.selectable_value(&mut self.effects_timed, true, "時段特效");
        });
        ui.label(if self.effects_timed {
            "點選加入特效片段，右側調整屬性。"
        } else {
            "點選套用到全片，右側調整屬性。"
        });
        if !self.effects_timed && ui.button("全部關閉").clicked() {
            self.edit(|p| {
                let e = p
                    .extra
                    .entry("effects".into())
                    .or_insert_with(effects::defaults);
                e["enabled"] = json!([]);
                Ok(())
            });
        }
        ui.horizontal_wrapped(|ui| {
            for group in ["全部", "氛圍", "光影", "節奏", "畫面"] {
                ui.selectable_value(&mut self.effect_group, group.into(), group);
            }
        });
        let catalog: Vec<_> = self
            .effects_catalog
            .iter()
            .filter(|e| self.effect_group == "全部" || e["group"] == self.effect_group)
            .cloned()
            .collect();
        let width = ((self.library_width - 44.0) / 2.0).max(80.0);
        egui::Grid::new("effect-catalog")
            .num_columns(2)
            .spacing(egui::vec2(8.0, 12.0))
            .show(ui, |ui| {
                for (i, e) in catalog.iter().enumerate() {
                    let id = e["id"].as_str().unwrap();
                    let active = self
                        .project
                        .extra
                        .get("effects")
                        .and_then(|e| e["enabled"].as_array())
                        .is_some_and(|v| v.iter().any(|v| v == id));
                    if self
                        .icons
                        .artwork_button(
                            ui,
                            &format!("effect-{id}"),
                            e["name"].as_str().unwrap(),
                            true,
                            !self.effects_timed && active,
                            width,
                        )
                        .on_hover_text(e["detail"].as_str().unwrap_or(""))
                        .clicked()
                    {
                        self.effect_selected = id.into();
                        let id = id.to_string();
                        if self.effects_timed {
                            let start = self.frame;
                            let duration = self
                                .project
                                .end()
                                .saturating_sub(start)
                                .max(self.project.fps as u64 * 3);
                            let clip_id = Uuid::new_v4();
                            let name = e["name"].as_str().unwrap().to_string();
                            self.edit(|p| {
                                let track = if let Some(t) =
                                    p.tracks.iter().find(|t| t.kind == "effect" && !t.locked)
                                {
                                    t.id.clone()
                                } else {
                                    let id = Uuid::new_v4().to_string();
                                    p.tracks.insert(
                                        0,
                                        Track {
                                            id: id.clone(),
                                            name: "特效".into(),
                                            kind: "effect".into(),
                                            locked: false,
                                            hidden: false,
                                            muted: false,
                                            extra: Extra::new(),
                                        },
                                    );
                                    id
                                };
                                let mut c =
                                    editing::new_clip("effect", &track, start, duration, &name);
                                c.id = clip_id;
                                let mut e = effects::defaults();
                                e["enabled"] = json!([id]);
                                c.extra.insert("effects".into(), e);
                                editing::insert_clip(p, c).map(|_| ())
                            });
                            self.selected = Some(clip_id);
                        } else {
                            self.selected = None;
                            self.edit(|p| {
                                let e = p
                                    .extra
                                    .entry("effects".into())
                                    .or_insert_with(effects::defaults);
                                let ids = e["enabled"].as_array_mut().ok_or("特效格式錯誤")?;
                                if ids.iter().any(|v| v == &id) {
                                    ids.retain(|v| v != &id);
                                } else {
                                    ids.push(json!(id));
                                }
                                Ok(())
                            });
                        }
                    }
                    if i % 2 == 1 {
                        ui.end_row();
                    }
                }
            });
    }
    pub fn effect_controls(&mut self, ui: &mut egui::Ui, e: &mut Value) -> bool {
        let mut changed = false;
        egui::ComboBox::from_id_salt("effect-choice")
            .selected_text(
                self.effects_catalog
                    .iter()
                    .find(|e| e["id"] == self.effect_selected)
                    .and_then(|e| e["name"].as_str())
                    .unwrap_or(&self.effect_selected),
            )
            .show_ui(ui, |ui| {
                for item in &self.effects_catalog {
                    ui.selectable_value(
                        &mut self.effect_selected,
                        item["id"].as_str().unwrap().into(),
                        item["name"].as_str().unwrap(),
                    );
                }
            });
        let id = self.effect_selected.clone();
        let mut settings = e.clone();
        if let Some(over) = e["perEffect"][&id].as_object() {
            for (k, v) in over {
                settings[k] = v.clone();
            }
        }
        theme::section(ui, "特效參數");
        for (key, label, min, max, default) in [
            ("intensity", "特效強度", 0.0, 1.0, 0.7),
            ("speed", "動畫速度", 0.25, 2.0, 1.0),
            ("density", "粒子密度", 0.25, 2.0, 1.0),
        ] {
            let mut v = settings[key].as_f64().unwrap_or(default);
            if ui
                .add(egui::Slider::new(&mut v, min..=max).text(label))
                .changed()
            {
                settings[key] = json!(v);
                changed = true;
            }
        }
        let mut quality = settings["quality"]
            .as_str()
            .unwrap_or("standard")
            .to_string();
        egui::ComboBox::from_id_salt("effect-quality")
            .selected_text(&quality)
            .show_ui(ui, |ui| {
                for (value, label) in [("draft", "輕量"), ("standard", "標準"), ("high", "精細")]
                {
                    changed |= ui
                        .selectable_value(&mut quality, value.into(), label)
                        .changed();
                }
            });
        settings["quality"] = json!(quality);
        let hex = settings["color"].as_str().unwrap_or("#a5e6cf");
        let rgb = u32::from_str_radix(hex.trim_start_matches('#'), 16).unwrap_or(0xa5e6cf);
        let mut color = egui::Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8);
        if ui.color_edit_button_srgba(&mut color).changed() {
            settings["color"] = json!(format!(
                "#{:02x}{:02x}{:02x}",
                color.r(),
                color.g(),
                color.b()
            ));
            changed = true;
        }
        if id == "mirror" {
            let mut axis = settings["mirrorAxis"]
                .as_str()
                .unwrap_or("horizontal")
                .to_string();
            egui::ComboBox::from_id_salt("mirror-axis")
                .selected_text(&axis)
                .show_ui(ui, |ui| {
                    for (value, label) in [
                        ("horizontal", "左右"),
                        ("vertical", "上下"),
                        ("both", "四向"),
                    ] {
                        changed |= ui
                            .selectable_value(&mut axis, value.into(), label)
                            .changed();
                    }
                });
            settings["mirrorAxis"] = json!(axis);
        }
        if id == "kaleidoscope" {
            let mut n = settings["kaleidoscopeSegments"].as_u64().unwrap_or(6);
            ui.horizontal(|ui| {
                for value in [4, 6, 8, 12] {
                    changed |= ui
                        .selectable_value(&mut n, value, format!("{value} 瓣"))
                        .changed();
                }
            });
            settings["kaleidoscopeSegments"] = json!(n);
        }
        if id == "spectrum" {
            if !settings["spectrum"].is_object() {
                settings["spectrum"] = effects::defaults()["spectrum"].clone();
            }
            let mut mode = settings["spectrum"]["mode"]
                .as_str()
                .unwrap_or("bars")
                .to_string();
            egui::ComboBox::from_id_salt("spectrum-mode")
                .selected_text(&mode)
                .show_ui(ui, |ui| {
                    for (value, label) in
                        [("bars", "直條"), ("circle", "環形"), ("waveform", "波形")]
                    {
                        changed |= ui
                            .selectable_value(&mut mode, value.into(), label)
                            .changed();
                    }
                });
            settings["spectrum"]["mode"] = json!(mode);
            for (key, label, min, max, default) in [
                ("x", "水平位置", 0.0, 1.0, 0.5),
                ("y", "垂直位置", 0.0, 1.0, 0.8),
                ("scale", "大小", 0.2, 1.5, 0.8),
            ] {
                let mut value = settings["spectrum"][key].as_f64().unwrap_or(default);
                if ui
                    .add(egui::Slider::new(&mut value, min..=max).text(label))
                    .changed()
                {
                    settings["spectrum"][key] = json!(value);
                    changed = true;
                }
            }
        }
        if ui.button("重設此特效").clicked() {
            settings = effects::defaults();
            changed = true;
        }
        if changed {
            if !e["perEffect"].is_object() {
                e["perEffect"] = json!({});
            }
            let mut patch = json!({});
            for key in [
                "intensity",
                "speed",
                "density",
                "color",
                "quality",
                "spectrum",
                "mirrorAxis",
                "kaleidoscopeSegments",
                "seed",
            ] {
                if !settings[key].is_null() {
                    patch[key] = settings[key].clone();
                }
            }
            e["perEffect"][&id] = patch;
        }
        ui.label("節奏效果跟隨未靜音音軌；沒有音訊時不觸發。");
        changed
    }
}
