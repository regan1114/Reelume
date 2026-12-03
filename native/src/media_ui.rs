use crate::{
    app::{Event, Reelume},
    theme::{self, *},
};
use eframe::egui::{self, Align, Color32, Layout, Rect, Sense, Stroke, pos2, vec2};
use reelume_native::storage::MediaRecord;
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

const FILTERS: [(&str, &str); 5] = [
    ("all", "全部"),
    ("video", "影片"),
    ("image", "圖片"),
    ("audio", "音訊"),
    ("unused", "未使用"),
];

fn media_icon(kind: &str) -> &'static str {
    match kind {
        "image" => "Image",
        "audio" => "Music2",
        _ => "Film",
    }
}

impl Reelume {
    pub(crate) fn media_library(&mut self, ui: &mut egui::Ui) -> usize {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        ui.spacing_mut().button_padding = vec2(7.0, 4.0);
        self.media_import_bar(ui);
        let media = self.media();
        let mut usage = HashMap::new();
        for id in self.project.clips.iter().filter_map(|c| c.media_id) {
            *usage.entry(id).or_insert(0usize) += 1;
        }
        let matches_filter = |filter: &str, m: &MediaRecord| match filter {
            "all" => true,
            "unused" => !usage.contains_key(&m.id),
            kind => m.kind == kind,
        };
        if !media.is_empty() {
            ui.allocate_ui_with_layout(
                vec2(ui.available_width(), 32.0),
                Layout::right_to_left(Align::Center),
                |ui| {
                    let filter = FILTERS
                        .iter()
                        .find(|&&(key, _)| key == self.filter)
                        .map_or("全部", |&(_, label)| label);
                    ui.spacing_mut().interact_size.y = 32.0;
                    egui::ComboBox::from_id_salt("media-filter")
                        .selected_text(filter)
                        .width(66.0)
                        .show_ui(ui, |ui| {
                            ui.set_min_width(124.0);
                            for (key, label) in FILTERS {
                                let count = media.iter().filter(|m| matches_filter(key, m)).count();
                                if ui
                                    .selectable_label(
                                        self.filter == key,
                                        format!("{label} {count}"),
                                    )
                                    .clicked()
                                {
                                    self.filter = key.into();
                                    ui.close();
                                }
                            }
                        })
                        .response
                        .on_hover_text("篩選素材");
                    if !self.media_search.is_empty()
                        && self.icons.button(ui, "X", "清除搜尋", true).clicked()
                    {
                        self.media_search.clear();
                    }
                    self.icons.search_field(
                        ui,
                        &mut self.media_search,
                        "搜尋素材",
                        ui.available_width(),
                    );
                },
            );
            ui.add_space(4.0);
        }
        let query = self.media_search.trim().to_lowercase();
        let visible: Vec<_> = media
            .iter()
            .filter(|m| {
                matches_filter(&self.filter, m)
                    && (query.is_empty() || m.name.to_lowercase().contains(&query))
            })
            .collect();
        if visible.is_empty() {
            egui::Frame::new()
                .fill(LOW)
                .stroke(Stroke::new(1.0, BORDER))
                .corner_radius(10)
                .inner_margin(12)
                .show(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.add(self.icons.image(
                            if media.is_empty() {
                                "FolderOpen"
                            } else {
                                "Search"
                            },
                            24.0,
                            ACCENT,
                        ));
                        ui.label(
                            egui::RichText::new(if media.is_empty() {
                                "尚未匯入素材"
                            } else {
                                "找不到符合的素材"
                            })
                            .font(bold(12.0)),
                        );
                        if media.is_empty() {
                            theme::text(ui, "可拖入影片、圖片或音訊", 11.0, MUTED);
                        } else if ui.button("顯示全部素材").clicked() {
                            self.media_search.clear();
                            self.filter = "all".into();
                        }
                    });
                });
        }
        let grid = ui.available_width() >= 370.0;
        let columns = if grid { 2 } else { 1 };
        let width = (ui.available_width() - ui.spacing().item_spacing.x * (columns - 1) as f32)
            / columns as f32;
        for row in visible.chunks(columns) {
            ui.horizontal_top(|ui| {
                for &m in row {
                    ui.push_id(m.id, |ui| self.media_card(ui, m, width, grid));
                }
            });
        }
        media.len()
    }

    fn media_import_bar(&mut self, ui: &mut egui::Ui) {
        if let Some(rec) = &self.recording {
            theme::text(
                ui,
                format!("● 錄音中 {:.1} 秒", rec.started.elapsed().as_secs_f64()),
                12.0,
                DANGER,
            );
            ui.horizontal_wrapped(|ui| {
                if theme::primary(ui, "停止並儲存").clicked()
                    && let Some(rec) = self.recording.take()
                {
                    let tx = self.tx.clone();
                    let project = self.project.id;
                    std::thread::spawn(move || {
                        let _ = tx.send(Event::Imported(project, vec![rec.finish()], false));
                    });
                }
                if ui.button("取消錄音").clicked() {
                    self.recording = None;
                    self.busy = false;
                }
            });
            return;
        }
        let enabled = !self.busy && self.workspace.is_some();
        ui.allocate_ui_with_layout(
            vec2(ui.available_width(), 34.0),
            Layout::right_to_left(Align::Center),
            |ui| {
                if ui
                    .add_enabled(
                        enabled,
                        egui::Button::image(self.icons.image("Mic", 16.0, MUTED))
                            .frame_when_inactive(false)
                            .min_size(vec2(34.0, 34.0)),
                    )
                    .on_hover_text("錄製旁白")
                    .clicked()
                {
                    self.stop_playback();
                    if let Some(w) = &self.workspace {
                        match reelume_native::recording::Recording::start(&w.root) {
                            Ok(rec) => {
                                self.recording = Some(rec);
                                self.busy = true;
                            }
                            Err(error) => self.fail(error),
                        }
                    }
                }
                if ui
                    .add_enabled(
                        enabled,
                        theme::primary_button("匯入媒體")
                            .min_size(vec2(ui.available_width(), 34.0)),
                    )
                    .clicked()
                {
                    self.choose_media(false);
                }
            },
        );
    }

    fn media_card(&mut self, ui: &mut egui::Ui, m: &MediaRecord, width: f32, grid: bool) {
        let missing = !m.path.is_file();
        let preview_height = if grid { (width * 0.5).min(122.0) } else { 44.0 };
        let height = if grid { preview_height + 43.0 } else { 52.0 };
        let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
        let menu_center = pos2(
            rect.right() - 16.0,
            if grid {
                rect.bottom() - 21.0
            } else {
                rect.center().y
            },
        );
        let menu_rect = Rect::from_center_size(menu_center, vec2(32.0, 32.0));
        // Register the card first so the menu above it receives its own clicks.
        let response = ui.interact(rect, ui.scope_id().with("media"), Sense::click_and_drag());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &m.name));
        if response.hovered() || response.has_focus() {
            ui.painter().rect_filled(rect, 6.0, LOW);
        }
        let thumb = if grid {
            Rect::from_min_size(rect.min, vec2(width, preview_height))
        } else {
            Rect::from_min_size(rect.min + vec2(3.0, 4.0), vec2(54.0, preview_height))
        };
        self.media_thumbnail(ui, m, thumb, missing);
        let left = if grid {
            rect.left() + 4.0
        } else {
            thumb.right() + 8.0
        };
        let center_y = menu_center.y;
        let text_rect = Rect::from_min_max(
            pos2(left, center_y - 18.0),
            pos2(menu_rect.left() - 2.0, center_y + 18.0),
        );
        let seconds = m.duration.max(0.0).round() as u64;
        let detail = if missing {
            "來源遺失 · 點選重連".to_owned()
        } else if m.kind == "image" {
            format!("{} × {}", m.width, m.height)
        } else {
            format!(
                "{} · {}:{:02}",
                if m.kind == "audio" {
                    "音訊"
                } else {
                    "影片"
                },
                seconds / 60,
                seconds % 60
            )
        };
        let mut text_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(text_rect)
                .layout(Layout::top_down(Align::Min)),
        );
        text_ui.spacing_mut().item_spacing.y = 2.0;
        for (label, font, color) in [
            (&m.name, bold(12.0), TEXT),
            (
                &detail,
                egui::FontId::proportional(11.0),
                if missing { DANGER } else { MUTED },
            ),
        ] {
            text_ui.add(
                egui::Label::new(egui::RichText::new(label).font(font).color(color))
                    .truncate()
                    .selectable(false)
                    .sense(Sense::hover()),
            );
        }
        let mut menu_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(menu_rect)
                .layout(Layout::top_down(Align::Center)),
        );
        Icons::more_button(&mut menu_ui, "更多素材操作", |ui| {
            self.media_actions(ui, m)
        });
        if !missing {
            response.dnd_set_drag_payload(m.id);
        }
        if response.clicked() {
            if !missing {
                self.add_media(m.id, false);
            } else if !self.busy {
                self.relink(m.id);
            }
        }
        response.context_menu(|ui| self.media_actions(ui, m));
        response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(format!(
                "{}\n{}",
                m.name,
                if missing {
                    "點一下重新連結素材"
                } else {
                    "點一下加入播放頭位置，或拖曳到時間軸"
                }
            ));
    }

    fn media_thumbnail(&mut self, ui: &egui::Ui, m: &MediaRecord, rect: Rect, missing: bool) {
        if ui.is_rect_visible(rect) {
            let painter = ui.painter().with_clip_rect(rect);
            painter.rect_filled(rect, 6.0, PANEL);
            let key = format!("thumb:{}", m.id);
            if let Some(tex) = self.textures.get(&key).filter(|_| !missing) {
                let size = tex.size_vec2();
                let scale = (rect.width() / size.x).min(rect.height() / size.y);
                painter.image(
                    tex.id(),
                    Rect::from_center_size(rect.center(), size * scale),
                    Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
            } else {
                self.icons.paint(
                    &painter,
                    media_icon(&m.kind),
                    Rect::from_center_size(rect.center(), vec2(24.0, 24.0)),
                    if missing { DANGER } else { MUTED },
                );
                if !missing && m.kind != "audio" {
                    self.request_frame(m.clone(), key, 0.0);
                }
            }
        }
    }

    fn media_actions(&mut self, ui: &mut egui::Ui, m: &MediaRecord) {
        ui.set_min_width(174.0);
        if self
            .icons
            .menu_item(ui, "FolderOpen", "重新連結素材…", !self.busy, TEXT)
            .clicked()
        {
            ui.close();
            self.relink(m.id);
        }
        if self
            .icons
            .menu_item(ui, "FolderPlus", "從資料夾批次重連…", !self.busy, TEXT)
            .clicked()
        {
            ui.close();
            self.scan_missing_media();
        }
        let ready = !self.busy && m.path.is_file();
        if m.kind == "video"
            && self
                .icons
                .menu_item(ui, "Film", "建立 540p 代理檔", ready, TEXT)
                .clicked()
        {
            ui.close();
            self.create_proxy(m.clone());
        }
        if m.has_audio
            && self
                .icons
                .menu_item(ui, "Music2", "分離人聲", ready, TEXT)
                .clicked()
        {
            ui.close();
            self.start_vocals(m.id);
        }
        ui.separator();
        if self
            .icons
            .menu_item(ui, "Trash2", "從專案移除素材…", true, DANGER)
            .clicked()
        {
            ui.close();
            self.media_to_remove = Some(m.id);
        }
    }

    pub(crate) fn media_remove_dialog(&mut self, ctx: &egui::Context) {
        let Some(id) = self.media_to_remove else {
            return;
        };
        let Some(media) = self.media().into_iter().find(|m| m.id == id) else {
            self.media_to_remove = None;
            return;
        };
        let mut count = 0;
        let mut locked = false;
        for c in self.project.clips.iter().filter(|c| c.media_id == Some(id)) {
            count += 1;
            locked |= self
                .project
                .tracks
                .iter()
                .any(|t| t.id == c.track_id && t.locked);
        }
        let modal = theme::dialog("media-remove").show(ctx, |ui| {
            ui.set_width(416.0);
            self.icons
                .dialog_title(ui, "Trash2", "從專案移除素材", DANGER);
            ui.add_space(6.0);
            egui::Frame::new()
                .fill(LOW)
                .stroke(Stroke::new(1.0, BORDER))
                .corner_radius(9)
                .inner_margin(12)
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.add(self.icons.image(media_icon(&media.kind), 18.0, MUTED));
                        ui.add(
                            egui::Label::new(egui::RichText::new(&media.name).font(bold(13.0)))
                                .truncate(),
                        )
                        .on_hover_text(media.path.display().to_string());
                    });
                });
            if locked {
                theme::text(
                    ui,
                    "這個素材正在鎖定的軌道上使用。請先解鎖軌道。",
                    12.0,
                    DANGER,
                );
            } else if count > 0 {
                theme::text(
                    ui,
                    format!("時間軸上使用此素材的 {count} 個片段會一併移除。"),
                    12.0,
                    TEXT,
                );
            }
            theme::text(ui, "移除範圍限於此專案。可按 ⌘ Z 復原。", 12.0, MUTED);
            let action =
                egui::Button::new(egui::RichText::new("移除素材").font(bold(12.0)).color(BG))
                    .fill(DANGER)
                    .stroke(Stroke::NONE);
            theme::dialog_actions(ui, action, !locked)
        });
        if modal.should_close() {
            self.media_to_remove = None;
        } else if modal.inner {
            self.edit(|p| {
                p.media_ids.retain(|&m| m != id);
                p.logo_media_ids.retain(|&m| m != id);
                p.clips.retain(|c| c.media_id != Some(id));
                Ok(())
            });
            if !self.project.media_ids.contains(&id)
                && !self.project.logo_media_ids.contains(&id)
                && !self.project.clips.iter().any(|c| c.media_id == Some(id))
            {
                self.error = false;
                let exists = |id| self.project.clips.iter().any(|c| c.id == id);
                self.selection.retain(|&id| exists(id));
                if self.selected.is_some_and(|id| !exists(id)) {
                    self.selected = self.selection.last().copied();
                }
                if self.logo_choice == Some(id) {
                    self.logo_choice = None;
                }
                self.note_media("已從專案移除素材");
                self.media_to_remove = None;
            }
        }
    }

    pub(crate) fn note_media(&mut self, message: impl Into<String>) {
        self.media_notice = Some((message.into(), Instant::now() + Duration::from_secs(4)));
    }

    pub(crate) fn media_footer(&self, ui: &mut egui::Ui, count: usize) {
        if let Some((message, until)) = &self.media_notice
            && let Some(remaining) = until.checked_duration_since(Instant::now())
        {
            ui.ctx().request_repaint_after(remaining);
            ui.add(self.icons.image("Check", 14.0, ACCENT));
            theme::text(ui, message, 11.0, ACCENT);
        } else {
            theme::text(ui, format!("{count} 個素材"), 11.0, MUTED);
        }
    }
}
