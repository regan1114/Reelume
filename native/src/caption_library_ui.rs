use crate::app::Reelume;
use eframe::egui;
use reelume_native::{editing, lyrics_timeline::Timeline, project::Clip};
impl Reelume {
    pub fn caption_exchange_menu(&mut self, ui: &mut egui::Ui) {
        ui.menu_button("字幕資料交換", |ui| {
            if ui.button("匯入 Timeline JSON").clicked() {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("Timeline JSON", &["json"])
                    .pick_file()
                {
                    let result = (|| {
                        let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
                        let timeline: Timeline =
                            serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                        let mut clips = timeline.clips(&self.project)?;
                        if let Some(w) = &self.workspace {
                            for c in &mut clips {
                                editing::apply_text_style(c, &w.preferences.text_style, false);
                            }
                        }
                        Ok::<_, String>((clips, timeline.unmatched))
                    })();
                    match result {
                        Ok((clips, pending)) => {
                            self.caption_review = Some((self.project.id, clips));
                            self.caption_pending = pending;
                            self.caption_signature = None;
                            self.review_batch_ids.clear();
                            self.review_open = true;
                            self.persist_review();
                        }
                        Err(e) => self.fail(e),
                    }
                }
            }
            if ui.button("匯出 Timeline JSON").clicked() {
                let pending: Vec<_> = self
                    .project
                    .extra
                    .get("pendingLyrics")
                    .and_then(|v| v.as_array())
                    .into_iter()
                    .flatten()
                    .filter_map(|b| b["lines"].as_array())
                    .flatten()
                    .cloned()
                    .collect();
                let clips: Vec<_> = self
                    .project
                    .clips
                    .iter()
                    .filter(|c| c.kind == "text" && c.extra.contains_key("captionType"))
                    .cloned()
                    .collect();
                self.export_caption_batch(&clips, &pending, "json");
            }
        });
    }

    pub fn caption_library(&mut self, ui: &mut egui::Ui) {
        self.caption_exchange_menu(ui);
        crate::theme::section(ui, "專案文字");
        let selected = self.selected_ids();
        if ui
            .add_enabled(selected.len() > 1, egui::Button::new("合併選取文字"))
            .clicked()
        {
            self.edit(|p| reelume_native::caption_batch::merge(p, &selected).map(|_| ()));
        }
        let search_id = ui.scope_id().with("caption-list-search");
        let mut query = ui
            .ctx()
            .data_mut(|d| d.get_temp::<String>(search_id))
            .unwrap_or_default();
        ui.add(
            egui::TextEdit::singleline(&mut query)
                .desired_width(ui.available_width())
                .hint_text("搜尋文字與字幕"),
        );
        ui.ctx()
            .data_mut(|d| d.insert_temp(search_id, query.clone()));
        let needle = query.trim().to_lowercase();
        let mut clips: Vec<_> = self
            .project
            .clips
            .iter()
            .filter(|c| c.kind == "text")
            .filter_map(|c| {
                let text = editing::text(c, "text", &c.name);
                (needle.is_empty() || text.to_lowercase().contains(&needle))
                    .then(|| (c.id, c.start, text.to_owned()))
            })
            .collect();
        clips.sort_by_key(|&(_, start, _)| start);
        ui.small(format!("{} 則符合條件", clips.len()));
        if clips.is_empty() {
            ui.label(if query.trim().is_empty() {
                "尚無文字，按「新增字幕」開始。"
            } else {
                "找不到符合的文字，請試試其他關鍵字。"
            });
        }
        egui::ScrollArea::vertical()
            .id_salt("caption-list")
            .max_height(220.0)
            .show(ui, |ui| {
                let row_width = ui.available_width();
                ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
                ui.spacing_mut().button_padding = egui::vec2(4.0, 3.0);
                for (id, start, text) in clips {
                    ui.push_id(id, |ui| {
                        ui.allocate_ui_with_layout(
                            egui::vec2(row_width, 32.0),
                            egui::Layout::right_to_left(egui::Align::Min),
                            |ui| {
                                if self
                                    .icons
                                    .button(ui, "Trash2", "刪除此段文字", true)
                                    .clicked()
                                {
                                    self.edit(|p| reelume_native::selection::remove(p, &[id]));
                                }
                                let label = format!(
                                    "{:.1}s  {text}",
                                    start as f64 / self.project.fps as f64
                                );
                                let row = egui::Button::new(())
                                    .left_text(egui::RichText::new(label).size(12.0))
                                    .gap(0.0)
                                    .wrap()
                                    .min_size(egui::vec2(ui.available_width(), 32.0))
                                    .selected(self.selected == Some(id));
                                if ui.add(row).on_hover_text(&text).clicked() {
                                    self.stop_playback();
                                    self.frame = start;
                                    self.selected = Some(id);
                                    self.selection.clear();
                                }
                            },
                        );
                    });
                }
            });
    }
    pub fn export_caption_batch(
        &mut self,
        clips: &[Clip],
        pending: &[serde_json::Value],
        format: &str,
    ) {
        let result = (|| {
            let timeline = Timeline::from_clips(clips, self.project.fps, pending);
            timeline.validate()?;
            if format == "json" {
                return serde_json::to_string_pretty(&timeline).map_err(|e| e.to_string());
            }
            if format == "lrc" {
                let mut sorted = clips.to_vec();
                sorted.sort_by_key(|c| c.start);
                return sorted
                    .iter()
                    .map(|c| {
                        if reelume_native::raster::has_karaoke(c) {
                            reelume_native::karaoke::lrc(c, self.project.fps)
                        } else {
                            let cs =
                                (c.start as f64 / self.project.fps as f64 * 100.0).round() as u64;
                            Ok(format!(
                                "[{:02}:{:02}.{:02}]{}\n",
                                cs / 6000,
                                cs / 100 % 60,
                                cs % 100,
                                editing::text(c, "text", &c.name).replace('\n', " ")
                            ))
                        }
                    })
                    .collect::<Result<Vec<_>, _>>()
                    .map(|v| v.concat());
            }
            let mut p = self.project.clone();
            p.clips = clips.to_vec();
            Ok(editing::to_srt(&p))
        })();
        match result {
            Ok(content) => {
                if let Some(path) = rfd::FileDialog::new()
                    .set_file_name(format!("字幕.{format}"))
                    .save_file()
                {
                    if let Err(e) = std::fs::write(path, content) {
                        self.fail(e)
                    } else if !pending.is_empty() {
                        self.status = format!(
                            "已匯出；{} 句待校時資料{}",
                            pending.len(),
                            if format == "json" {
                                "已包含於 JSON"
                            } else {
                                "未包含於字幕檔"
                            }
                        );
                    }
                }
            }
            Err(e) => self.fail(e),
        }
    }
}
