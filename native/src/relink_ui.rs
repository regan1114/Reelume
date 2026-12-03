use crate::{
    app::{Event, Reelume},
    theme::{self, *},
};
use eframe::egui;
impl Reelume {
    pub(crate) fn scan_missing_media(&mut self) {
        if self.busy {
            return;
        }
        let media = self.media();
        if media.iter().all(|m| m.path.is_file()) {
            self.info = Some("專案中所有已登錄素材都能找到。".into());
            return;
        }
        let Some(dir) = rfd::FileDialog::new()
            .set_title("選擇素材的新資料夾")
            .pick_folder()
        else {
            return;
        };
        let rt = self.runtime.clone();
        let tx = self.tx.clone();
        let id = self.project.id;
        self.busy = true;
        self.status = "正在搜尋資料夾內的遺失素材…".into();
        std::thread::spawn(move || {
            let _ = tx.send(Event::RelinkScan(
                id,
                reelume_native::relink::scan(&rt, media, &dir),
            ));
        });
    }
    pub(crate) fn relink_dialog(&mut self, ctx: &egui::Context) {
        let Some(scan) = self.relink_scan.as_mut() else {
            return;
        };
        let modal = theme::dialog("media-relink").show(ctx, |ui| {
            ui.set_width(536.0);
            self.icons
                .dialog_title(ui, "FolderPlus", "批次重新連結素材", ACCENT);
            theme::text(
                ui,
                "核對新位置後套用。共用素材的專案也會使用新位置。",
                12.0,
                MUTED,
            );
            if scan.unreadable > 0 {
                theme::text(
                    ui,
                    format!("有 {} 個項目無法讀取", scan.unreadable),
                    11.0,
                    DANGER,
                );
            }
            egui::ScrollArea::vertical()
                .max_height(300.0)
                .show(ui, |ui| {
                    for item in &mut scan.items {
                        ui.push_id(item.original.id, |ui| {
                            egui::Frame::new()
                                .fill(LOW)
                                .stroke(egui::Stroke::new(1.0, BORDER))
                                .corner_radius(8)
                                .inner_margin(12)
                                .show(ui, |ui| {
                                    ui.set_min_width(ui.available_width());
                                    ui.spacing_mut().item_spacing.y = 6.0;
                                    let original = item.original.path.display().to_string();
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(&item.original.name)
                                                .font(bold(12.0)),
                                        )
                                        .truncate(),
                                    )
                                    .on_hover_text(&item.original.name);
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(&original).size(11.0).color(MUTED),
                                        )
                                        .truncate(),
                                    )
                                    .on_hover_text(&original);
                                    if item.candidates.is_empty() {
                                        theme::text(ui, "找不到相容的同名檔案", 11.0, DANGER);
                                    } else {
                                        let location = item
                                            .selected
                                            .map(|i| item.candidates[i].path.display().to_string())
                                            .unwrap_or_else(|| "選擇新位置…".into());
                                        egui::ComboBox::from_id_salt("candidate")
                                            .selected_text(&location)
                                            .wrap_mode(egui::TextWrapMode::Truncate)
                                            .width(ui.available_width())
                                            .show_ui(ui, |ui| {
                                                ui.selectable_value(
                                                    &mut item.selected,
                                                    None,
                                                    "略過",
                                                );
                                                for (i, m) in item.candidates.iter().enumerate() {
                                                    let path = m.path.display().to_string();
                                                    if ui
                                                        .add(
                                                            egui::Button::selectable(
                                                                item.selected == Some(i),
                                                                &path,
                                                            )
                                                            .truncate(),
                                                        )
                                                        .on_hover_text(&path)
                                                        .clicked()
                                                    {
                                                        item.selected = Some(i);
                                                        ui.close();
                                                    }
                                                }
                                            })
                                            .response
                                            .on_hover_text(&location);
                                    }
                                });
                        });
                    }
                });
            if self.error {
                theme::text(ui, &self.status, 11.0, DANGER);
            }
            let count = scan.items.iter().filter(|m| m.selected.is_some()).count();
            let label = format!("套用 {count} 筆連結");
            theme::dialog_actions(ui, theme::primary_button(&label), count > 0 && !self.busy)
        });
        if modal.should_close() {
            self.relink_scan = None;
        } else if modal.inner {
            let result = self
                .workspace
                .as_mut()
                .ok_or_else(|| "工作區未開啟".to_owned())
                .and_then(|w| w.apply_relinks(scan));
            match result {
                Ok(count) => {
                    self.textures.clear();
                    self.failed_frames.clear();
                    self.stop_playback();
                    self.revision += 1;
                    self.status = format!("已更新 {count} 筆素材連結");
                    self.error = false;
                    self.note_media(self.status.clone());
                    self.relink_scan = None;
                }
                Err(e) => self.fail(e),
            }
        }
    }
}
