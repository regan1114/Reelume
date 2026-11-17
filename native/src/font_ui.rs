use crate::app::Reelume;
use eframe::egui;
use serde_json::json;
impl Reelume {
    pub fn font_picker(&mut self, ui: &mut egui::Ui, font: &mut String) -> bool {
        let before = font.clone();
        let mut favorites: Vec<String> = self
            .workspace
            .as_ref()
            .and_then(|w| w.preferences.extra.get("favoriteFontIds"))
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or_default();
        let old = favorites.clone();
        let search_id = ui.scope_id().with("font-search");
        let mut query = ui
            .ctx()
            .data_mut(|d| d.get_temp::<String>(search_id))
            .unwrap_or_default();
        if !self.fonts.iter().any(|f| {
            f["id"] == *font
                && (f["custom"] != true
                    || f["file"]
                        .as_str()
                        .is_some_and(|p| std::path::Path::new(p).is_file()))
        }) {
            ui.colored_label(
                egui::Color32::YELLOW,
                "原字型遺失，暫以 Noto Sans TC 顯示；可重新匯入或選擇字型。",
            );
        }
        egui::ComboBox::from_id_salt("font-family")
            .selected_text(
                self.fonts
                    .iter()
                    .find(|f| f["id"] == *font)
                    .and_then(|f| f["label"].as_str())
                    .unwrap_or(font),
            )
            .show_ui(ui, |ui| {
                ui.add(egui::TextEdit::singleline(&mut query).hint_text("搜尋字型"));
                let filter_id = ui.scope_id().with("favorites-only");
                let mut only = ui
                    .ctx()
                    .data_mut(|d| d.get_temp::<bool>(filter_id))
                    .unwrap_or(false);
                ui.checkbox(&mut only, "只顯示最愛");
                ui.ctx().data_mut(|d| d.insert_temp(filter_id, only));
                for f in &self.fonts {
                    let (Some(id), Some(label)) = (f["id"].as_str(), f["label"].as_str()) else {
                        continue;
                    };
                    if !format!(
                        "{} {} {}",
                        label,
                        f["family"].as_str().unwrap_or(""),
                        f["category"].as_str().unwrap_or("")
                    )
                    .to_lowercase()
                    .contains(&query.trim().to_lowercase())
                        || (only && !favorites.iter().any(|v| v == id))
                    {
                        continue;
                    }
                    ui.horizontal(|ui| {
                        let favorite = favorites.iter().any(|v| v == id);
                        if ui.small_button(if favorite { "★" } else { "☆" }).clicked() {
                            if favorite {
                                favorites.retain(|v| v != id)
                            } else {
                                favorites.push(id.into())
                            }
                        }
                        ui.selectable_value(font, id.into(), label);
                    });
                }
            });
        ui.ctx().data_mut(|d| d.insert_temp(search_id, query));
        if favorites != old {
            if let Some(w) = &mut self.workspace {
                let mut prefs = w.preferences.clone();
                prefs
                    .extra
                    .insert("favoriteFontIds".into(), json!(favorites));
                if !prefs.text_style.contains_key("fontId") {
                    if let Some(id) = favorites.first() {
                        prefs.text_style.insert("fontId".into(), json!(id));
                    }
                }
                if let Err(e) = w.save_preferences(prefs) {
                    self.fail(e);
                }
            }
        }
        if ui.button("匯入 TTF／OTF 字型").clicked() {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("字型", &["ttf", "otf"])
                .pick_file()
            {
                if let Some(w) = &self.workspace {
                    match reelume_native::fonts::import(&w.root, &path) {
                        Ok(record) => {
                            if let Some(id) = record["id"].as_str() {
                                *font = id.into();
                                self.fonts.retain(|f| f["id"] != id);
                            }
                            self.fonts.push(record);
                        }
                        Err(e) => self.fail(e),
                    }
                }
            }
        }
        ui.collapsing("管理自訂字型", |ui| {
            for entry in self
                .fonts
                .clone()
                .into_iter()
                .filter(|f| f["custom"] == true)
            {
                let Some(id) = entry["id"].as_str() else {
                    continue;
                };
                ui.horizontal(|ui| {
                    ui.label(entry["label"].as_str().unwrap_or(id));
                    if ui.small_button("移除").clicked() {
                        if self
                            .project
                            .clips
                            .iter()
                            .any(|c| c.extra.get("fontId").is_some_and(|v| v == id))
                            || self.project.tracks.iter().any(|t| {
                                t.extra.get("textStyle").is_some_and(|v| v["fontId"] == id)
                            })
                        {
                            self.fail("目前專案仍使用此字型，請先更換字型");
                        } else if let Some(w) = &self.workspace {
                            match reelume_native::fonts::remove(w, id) {
                                Ok(()) => self.fonts.retain(|f| f["id"] != id),
                                Err(e) => self.fail(e),
                            }
                        }
                    }
                });
            }
        });
        ui.collapsing("字型授權", |ui| {
            ui.label("內附字型可下載授權文件；自訂字型請確認原始授權範圍。");
            if let Some(license) = self
                .fonts
                .iter()
                .find(|f| f["id"] == *font)
                .and_then(|f| f["license"].as_str())
            {
                if ui.button("下載目前字型授權").clicked() {
                    if let Some(path) = rfd::FileDialog::new()
                        .set_file_name(format!("{font}-OFL.txt"))
                        .save_file()
                    {
                        if let Err(e) =
                            std::fs::copy(reelume_native::render::fonts_root().join(license), path)
                        {
                            self.fail(e);
                        }
                    }
                }
            }
            if ui.button("開啟字型資源資料夾").clicked() {
                crate::platform::reveal(&reelume_native::render::fonts_root());
            }
        });
        *font != before
    }
}
