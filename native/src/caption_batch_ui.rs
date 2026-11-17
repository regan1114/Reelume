use crate::app::Reelume;
use eframe::egui;
use reelume_native::{
    caption_batch::{self, Options},
    editing,
    project::Project,
};
use std::collections::HashSet;
use uuid::Uuid;
pub struct Batch {
    pub draft: Project,
    pub revision: u64,
    pub scope: u8,
    pub query: String,
    pub options: Options,
    pub excluded: HashSet<Uuid>,
    pub use_style: bool,
    pub track: String,
    pub custom_style: bool,
    pub style: reelume_native::project::Extra,
}
impl Reelume {
    pub fn caption_windows(&mut self, ctx: &egui::Context) {
        if self.caption_export_open {
            let mut open = true;
            egui::Window::new("匯出 SRT 字幕")
                .open(&mut open)
                .show(ctx, |ui| {
                    if self
                        .project
                        .extra
                        .get("pendingLyrics")
                        .and_then(|v| v.as_array())
                        .is_some_and(|v| !v.is_empty())
                    {
                        ui.colored_label(
                            egui::Color32::YELLOW,
                            "尚有待校時文字，SRT 不會包含；請先完成校時或另外匯出 Timeline JSON。",
                        );
                    }
                    ui.radio_value(&mut self.caption_export_all, false, "字幕與歌詞");
                    ui.radio_value(&mut self.caption_export_all, true, "全部文字，含標題");
                    let mut project = self.project.clone();
                    project.clips.retain(|c| {
                        c.kind == "text"
                            && (self.caption_export_all || c.extra.contains_key("captionType"))
                    });
                    ui.label(format!(
                        "依開始時間匯出 {} 則文字；SRT 不含樣式或逐字高亮。",
                        project.clips.len()
                    ));
                    if ui
                        .add_enabled(
                            !project.clips.is_empty(),
                            egui::Button::new("選擇位置並儲存"),
                        )
                        .clicked()
                    {
                        if let Some(path) =
                            rfd::FileDialog::new().set_file_name("字幕.srt").save_file()
                        {
                            match std::fs::write(path, editing::to_srt(&project)) {
                                Ok(()) => self.caption_export_open = false,
                                Err(e) => self.fail(e),
                            }
                        }
                    }
                });
            if !open {
                self.caption_export_open = false;
            }
        }
        let Some(mut batch) = self.caption_batch.take() else {
            return;
        };
        let mut open = true;
        let mut keep = true;
        egui::Window::new("批次編輯字幕")
            .open(&mut open)
            .default_width(720.0)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    for (id, label) in [
                        (0, "字幕與歌詞"),
                        (1, "目前選取"),
                        (2, "全部文字"),
                        (3, "指定軌道"),
                    ] {
                        ui.selectable_value(&mut batch.scope, id, label);
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("篩選");
                    ui.text_edit_singleline(&mut batch.query);
                });
                ui.horizontal(|ui| {
                    ui.label("尋找");
                    ui.text_edit_singleline(&mut batch.options.find);
                    ui.label("取代為");
                    ui.text_edit_singleline(&mut batch.options.replace);
                });
                ui.horizontal(|ui| {
                    egui::ComboBox::from_id_salt("batch-punctuation")
                        .selected_text(match batch.options.punctuation.as_str() {
                            "remove" => "移除標點",
                            "traditional" => "全形中文標點",
                            _ => "保留標點",
                        })
                        .show_ui(ui, |ui| {
                            for (id, label) in [
                                ("keep", "保留標點"),
                                ("traditional", "全形中文標點"),
                                ("remove", "移除標點"),
                            ] {
                                ui.selectable_value(
                                    &mut batch.options.punctuation,
                                    id.into(),
                                    label,
                                );
                            }
                        });
                    ui.add(
                        egui::DragValue::new(&mut batch.options.line_length)
                            .range(0..=80)
                            .prefix("每行最多 ")
                            .suffix(" 字（0 不換行）"),
                    );
                });
                ui.checkbox(
                    &mut batch.use_style,
                    "套用目前所選片段的文字樣式（同步整條文字軌）",
                );
                if batch.scope == 3 {
                    egui::ComboBox::from_id_salt("batch-track")
                        .selected_text(if batch.track.is_empty() {
                            "選擇軌道"
                        } else {
                            &batch.track
                        })
                        .show_ui(ui, |ui| {
                            for t in self.project.tracks.iter().filter(|t| t.kind == "text") {
                                ui.selectable_value(&mut batch.track, t.id.clone(), &t.name);
                            }
                        });
                }
                ui.checkbox(&mut batch.custom_style, "指定文字樣式（同步整條文字軌）");
                if batch.custom_style {
                    let mut font = batch
                        .style
                        .get("fontId")
                        .and_then(|v| v.as_str())
                        .unwrap_or("notosanstc")
                        .to_string();
                    self.font_picker(ui, &mut font);
                    batch.style.insert("fontId".into(), serde_json::json!(font));
                    let mut size = batch
                        .style
                        .get("fontSize")
                        .and_then(|v| v.as_f64())
                        .unwrap_or(70.0);
                    ui.add(egui::Slider::new(&mut size, 12.0..=300.0).text("字級"));
                    batch
                        .style
                        .insert("fontSize".into(), serde_json::json!(size));
                    let mut color = batch
                        .style
                        .get("color")
                        .and_then(|v| v.as_str())
                        .unwrap_or("#ffffff")
                        .to_string();
                    ui.text_edit_singleline(&mut color);
                    batch.style.insert("color".into(), serde_json::json!(color));
                }
                let selected = self.selected_ids();
                let visible: Vec<_> = batch
                    .draft
                    .clips
                    .iter()
                    .filter(|c| {
                        c.kind == "text"
                            && (batch.scope == 2
                                || batch.scope == 1 && selected.contains(&c.id)
                                || batch.scope == 0 && c.extra.contains_key("captionType")
                                || batch.scope == 3 && c.track_id == batch.track)
                            && editing::text(c, "text", &c.name).contains(&batch.query)
                    })
                    .map(|c| c.id)
                    .collect();
                let overlapping = visible
                    .iter()
                    .filter(|id| {
                        batch
                            .draft
                            .clips
                            .iter()
                            .find(|c| c.id == **id)
                            .is_some_and(|a| {
                                batch.draft.clips.iter().any(|b| {
                                    b.kind == "text"
                                        && a.id != b.id
                                        && a.start < b.start + b.duration
                                        && b.start < a.start + a.duration
                                })
                            })
                    })
                    .count();
                if overlapping > 0 {
                    ui.colored_label(
                        egui::Color32::YELLOW,
                        format!("{overlapping} 則文字與其他字幕時間重疊，請確認畫面位置。"),
                    );
                }
                let targets: Vec<_> = visible
                    .iter()
                    .filter(|id| !batch.excluded.contains(id))
                    .copied()
                    .collect();
                ui.horizontal(|ui| {
                    if ui.button("全選結果").clicked() {
                        batch.excluded.clear();
                    }
                    if ui.button("取消全選").clicked() {
                        batch.excluded.extend(visible.iter());
                    }
                    if ui
                        .button(format!("預覽套用（{} 則）", targets.len()))
                        .clicked()
                    {
                        batch.options.style = if batch.custom_style {
                            Some(batch.style.clone())
                        } else if batch.use_style {
                            self.selected
                                .and_then(|id| self.project.clips.iter().find(|c| c.id == id))
                                .map(|c| {
                                    editing::TEXT_STYLE_KEYS
                                        .iter()
                                        .copied()
                                        .filter_map(|key| {
                                            c.extra.get(key).map(|v| (key.into(), v.clone()))
                                        })
                                        .collect()
                                })
                        } else {
                            None
                        };
                        if let Err(e) =
                            caption_batch::apply(&mut batch.draft, &targets, &batch.options)
                        {
                            self.fail(e);
                        }
                    }
                });
                egui::ScrollArea::vertical()
                    .max_height(320.0)
                    .show(ui, |ui| {
                        for id in &visible {
                            let c = batch.draft.clips.iter().find(|c| c.id == *id).unwrap();
                            let locked = batch
                                .draft
                                .tracks
                                .iter()
                                .any(|t| t.id == c.track_id && t.locked);
                            ui.horizontal(|ui| {
                                let mut selected = !batch.excluded.contains(id);
                                if ui
                                    .add_enabled(!locked, egui::Checkbox::new(&mut selected, ""))
                                    .changed()
                                {
                                    if selected {
                                        batch.excluded.remove(id);
                                    } else {
                                        batch.excluded.insert(*id);
                                    }
                                }
                                ui.label(format!(
                                    "{:.2}–{:.2}s",
                                    c.start as f64 / batch.draft.fps as f64,
                                    (c.start + c.duration) as f64 / batch.draft.fps as f64
                                ));
                                ui.add(
                                    egui::Label::new(editing::text(c, "text", &c.name)).truncate(),
                                );
                                if locked {
                                    ui.label("已鎖定");
                                }
                                if ui.small_button("定位").clicked() {
                                    self.frame = c.start;
                                    self.stop_playback();
                                }
                            });
                        }
                    });
                if ui.button("儲存批次變更").clicked() {
                    if self.revision != batch.revision {
                        self.fail("編輯器內容已變更，請重新開啟批次編輯");
                    } else {
                        self.edit(|p| {
                            *p = batch.draft.clone();
                            Ok(())
                        });
                        if !self.error {
                            keep = false;
                        }
                    }
                }
            });
        if open && keep {
            self.caption_batch = Some(batch);
        }
    }
}
