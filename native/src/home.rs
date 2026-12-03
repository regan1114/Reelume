use crate::{
    app::Reelume,
    theme::{self, *},
};
use eframe::egui::{self, Align2, Color32, FontId, Rect, Sense, Stroke, pos2, vec2};
impl Reelume {
    pub fn home_ui(&mut self, root: &mut egui::Ui) {
        egui::Panel::top("home-header")
            .exact_size(72.0)
            .frame(
                egui::Frame::new()
                    .fill(LOW)
                    .inner_margin(egui::Margin::symmetric(26, 16)),
            )
            .show(root, |ui| {
                ui.horizontal(|ui| {
                    ui.add_space(66.0);
                    self.brand(ui);
                    ui.add_space(22.0);
                    if ui.button(concat!("v", env!("CARGO_PKG_VERSION"))).clicked() {
                        self.info = Some("Reelume\n包含剪輯、字幕、AI 與匯出功能。".into());
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if self
                            .icons
                            .button(ui, "Upload", "匯入專案包", !self.busy)
                            .clicked()
                        {
                            self.import_package()
                        }
                        if self
                            .icons
                            .button(ui, "FolderOpen", "開啟專案檔", !self.busy)
                            .clicked()
                        {
                            self.choose_project()
                        }
                        if self.icons.button(ui, "Layers", "匯出佇列", true).clicked() {
                            self.export_open = true;
                        }
                        if self
                            .icons
                            .button(ui, "Settings2", "暫存管理", true)
                            .clicked()
                        {
                            self.storage_open = true;
                        }
                    });
                });
            });
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(BG))
            .show(root, |ui| {
                let width = (ui.available_width() - 104.0).clamp(700.0, 1176.0);
                let x = ui.max_rect().center().x - width / 2.0;
                let top = ui.min_rect().top();
                let rect = Rect::from_min_size(pos2(x, top), vec2(width, ui.available_height()));
                let mut body = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(rect)
                        .layout(egui::Layout::top_down(egui::Align::Min)),
                );
                body.add_space(32.0);
                body.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(egui::RichText::new("我的專案").font(bold(28.0)));
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add_enabled(
                                !self.busy && self.workspace.is_some(),
                                egui::Button::image_and_text(
                                    self.icons.image("Upload", 16.0, MUTED),
                                    "從影片開始",
                                )
                                .min_size(vec2(124.0, 38.0)),
                            )
                            .clicked()
                        {
                            if let Some(paths) = rfd::FileDialog::new()
                                .set_title("選擇專案素材")
                                .pick_files()
                            {
                                self.name_new_project(paths);
                            }
                        }
                        if ui
                            .add_enabled_ui(!self.busy && self.workspace.is_some(), |ui| {
                                theme::primary(ui, "＋  建立新專案")
                            })
                            .inner
                            .clicked()
                        {
                            self.name_new_project(vec![])
                        }
                    });
                });
                body.add_space(32.0);
                body.horizontal(|ui| {
                    if ui
                        .selectable_label(
                            !self.trash,
                            egui::RichText::new(format!(
                                "最近專案 {}",
                                if self.trash {
                                    String::new()
                                } else {
                                    format!("({})", self.projects.len())
                                }
                            ))
                            .font(bold(12.0)),
                        )
                        .clicked()
                    {
                        self.trash = false;
                        self.refresh();
                    }
                    if ui.selectable_label(self.trash, "回收區").clicked() {
                        self.trash = true;
                        self.refresh();
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if !self.search.is_empty()
                            && self.icons.button(ui, "X", "清除搜尋", true).clicked()
                        {
                            self.search.clear();
                        }
                        let search =
                            self.icons
                                .search_field(ui, &mut self.search, "搜尋專案名稱", 225.0);
                        if self.project_name.is_none()
                            && !self.export_open
                            && !self.storage_open
                            && self.info.is_none()
                            && ui.input_mut(|i| {
                                i.consume_key(egui::Modifiers::COMMAND, egui::Key::F)
                            })
                        {
                            search.request_focus();
                        }
                    });
                });
                body.add_space(14.0);
                body.separator();
                body.add_space(16.0);
                let query = self.search.trim().to_lowercase();
                let projects = self
                    .projects
                    .iter()
                    .filter(|p| p.name.to_lowercase().contains(&query))
                    .cloned()
                    .collect::<Vec<_>>();
                if projects.is_empty() {
                    let (r, _) = body.allocate_exact_size(vec2(width, 240.0), Sense::hover());
                    body.painter().rect_stroke(
                        r,
                        8.0,
                        Stroke::new(1.0, BORDER),
                        egui::StrokeKind::Inside,
                    );
                    self.icons.paint(
                        body.painter(),
                        "FolderPlus",
                        Rect::from_center_size(r.center() - vec2(0.0, 45.0), vec2(32.0, 32.0)),
                        MUTED,
                    );
                    let title = if !query.is_empty() {
                        "找不到符合的專案"
                    } else if self.trash {
                        "回收區目前是空的"
                    } else {
                        "尚未建立專案"
                    };
                    body.painter()
                        .text(r.center(), Align2::CENTER_CENTER, title, bold(14.0), TEXT);
                    body.painter().text(
                        r.center() + vec2(0.0, 38.0),
                        Align2::CENTER_CENTER,
                        if !query.is_empty() {
                            "清除搜尋或換個關鍵字。"
                        } else if self.trash {
                            "移除的專案會暫存在這裡。"
                        } else {
                            "建立新專案，或選取影片開始剪輯。"
                        },
                        FontId::proportional(11.0),
                        MUTED,
                    );
                } else {
                    egui::ScrollArea::vertical()
                        .max_height(body.available_height() - 70.0)
                        .show(&mut body, |ui| {
                            let width = ui.available_width().min(width);
                            let card_spacing = ui.spacing().item_spacing;
                            let columns = ((width + 22.0) / 257.0).floor().max(1.0) as usize;
                            let card_width = (width - (columns - 1) as f32 * 22.0) / columns as f32;
                            for row in projects.chunks(columns) {
                                ui.horizontal_top(|ui| {
                                    ui.spacing_mut().item_spacing.x = 22.0;
                                    for p in row {
                                        ui.allocate_ui_with_layout(
                                            vec2(card_width, 230.0),
                                            egui::Layout::top_down(egui::Align::Min),
                                            |ui| {
                                                ui.set_width(card_width);
                                                ui.spacing_mut().item_spacing = card_spacing;
                                                let card = egui::Frame::new()
                                                    .fill(PANEL)
                                                    .stroke(Stroke::new(1.0, BORDER))
                                                    .corner_radius(12)
                                                    .inner_margin(12)
                                                    .show(ui, |ui| {
                                                        let content_width = card_width - 26.0;
                                                        ui.set_width(content_width);
                                                        let (r, response) = ui.allocate_exact_size(
                                                            vec2(
                                                                content_width,
                                                                (content_width * 9.0 / 16.0)
                                                                    .clamp(118.0, 160.0),
                                                            ),
                                                            Sense::click(),
                                                        );
                                                        ui.painter().rect_filled(r, 8.0, LOW);
                                                        ui.painter().circle_filled(
                                                            r.center(),
                                                            29.0,
                                                            SELECTED.gamma_multiply(0.5),
                                                        );
                                                        self.icons.paint(
                                                            ui.painter(),
                                                            "Film",
                                                            Rect::from_center_size(
                                                                r.center(),
                                                                vec2(27.0, 27.0),
                                                            ),
                                                            ACCENT.gamma_multiply(0.8),
                                                        );
                                                        if let Some(m) = p
                                                            .clips
                                                            .iter()
                                                            .find_map(|c| c.media_id)
                                                            .and_then(|id| {
                                                                self.workspace.as_ref().and_then(
                                                                    |w| {
                                                                        w.media
                                                                            .iter()
                                                                            .find(|m| m.id == id)
                                                                    },
                                                                )
                                                            })
                                                            .cloned()
                                                            .filter(|_| ui.is_rect_visible(r))
                                                        {
                                                            let key = format!("thumb:{}", m.id);
                                                            if let Some(tex) =
                                                                self.textures.get(&key)
                                                            {
                                                                let scale = (r.width()
                                                                    / tex.size_vec2().x)
                                                                    .min(
                                                                        r.height()
                                                                            / tex.size_vec2().y,
                                                                    );
                                                                let image_rect =
                                                                    Rect::from_center_size(
                                                                        r.center(),
                                                                        tex.size_vec2() * scale,
                                                                    );
                                                                egui::Image::new(tex)
                                                                    .corner_radius(8)
                                                                    .paint_at(ui, image_rect);
                                                            } else if m.kind != "audio" {
                                                                self.request_frame(m, key, 0.0);
                                                            }
                                                        }
                                                        let duration_badge = Rect::from_min_size(
                                                            r.right_bottom() - vec2(53.0, 29.0),
                                                            vec2(45.0, 21.0),
                                                        );
                                                        ui.painter().rect_filled(
                                                            duration_badge,
                                                            5.0,
                                                            Color32::from_black_alpha(185),
                                                        );
                                                        ui.painter().text(
                                                            duration_badge.center(),
                                                            Align2::CENTER_CENTER,
                                                            format!(
                                                                "{}:{:02}",
                                                                p.end() / p.fps as u64 / 60,
                                                                p.end() / p.fps as u64 % 60
                                                            ),
                                                            FontId::proportional(10.0),
                                                            TEXT,
                                                        );
                                                        if response.clicked()
                                                            && !self.trash
                                                            && !self.busy
                                                        {
                                                            self.open_id(p.id)
                                                        }
                                                        if ui
                                                            .add_enabled(
                                                                !self.trash && !self.busy,
                                                                egui::Button::new(
                                                                    egui::RichText::new(&p.name)
                                                                        .font(bold(13.0)),
                                                                )
                                                                .frame(false)
                                                                .truncate(),
                                                            )
                                                            .clicked()
                                                        {
                                                            self.open_id(p.id)
                                                        }
                                                        theme::text(
                                                            ui,
                                                            format!(
                                                                "{} × {} · {} fps · {} 個片段",
                                                                p.width,
                                                                p.height,
                                                                p.fps,
                                                                p.clips.len()
                                                            ),
                                                            10.0,
                                                            MUTED,
                                                        );
                                                        self.project_card_actions(ui, p);
                                                    });
                                                if card.response.contains_pointer() {
                                                    ui.painter().rect_stroke(
                                                        card.response.rect,
                                                        12.0,
                                                        Stroke::new(
                                                            1.0,
                                                            ACCENT.gamma_multiply(0.55),
                                                        ),
                                                        egui::StrokeKind::Inside,
                                                    );
                                                }
                                            },
                                        );
                                    }
                                });
                                ui.add_space(14.0);
                            }
                        });
                }
                body.add_space(20.0);
                body.horizontal(|ui| {
                    theme::text(ui, "剪輯專案儲存在本機 · 素材保留於原始位置", 10.0, MUTED);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("開啟示範專案  ↗").clicked() && !self.busy {
                            self.demo()
                        }
                    });
                });
            });
    }
    fn project_card_actions(
        &mut self,
        ui: &mut egui::Ui,
        project: &reelume_native::project::Project,
    ) {
        let id = project.id;
        ui.allocate_ui_with_layout(
            vec2(ui.available_width(), 34.0),
            egui::Layout::right_to_left(egui::Align::Center),
            |ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                ui.spacing_mut().button_padding = vec2(6.0, 4.0);
                if self.trash {
                    if ui
                        .add_enabled(
                            !self.busy,
                            egui::Button::image_and_text(
                                self.icons.image("RotateCcw", 15.0, ACCENT),
                                "還原專案",
                            )
                            .min_size(vec2(ui.available_width(), 34.0)),
                        )
                        .clicked()
                    {
                        if let Some(w) = &self.workspace
                            && let Err(error) = w.move_to_trash(id, true)
                        {
                            self.fail(error);
                        }
                        self.refresh();
                    }
                    return;
                }
                Icons::more_button(ui, "更多專案操作", |ui| {
                    self.project_actions_menu(ui, project)
                });
                if ui
                    .add_enabled(
                        !self.busy,
                        egui::Button::image_and_text(
                            self.icons.image("Pencil", 14.0, MUTED),
                            "重新命名",
                        )
                        .frame_when_inactive(false)
                        .min_size(vec2(82.0, 34.0)),
                    )
                    .clicked()
                {
                    self.name_existing_project(id, project.name.clone());
                }
                if ui
                    .add_enabled(
                        !self.busy,
                        egui::Button::new(
                            egui::RichText::new("開啟專案")
                                .color(ACCENT)
                                .font(bold(12.0)),
                        )
                        .fill(SELECTED)
                        .stroke(Stroke::new(1.0, ACCENT.gamma_multiply(0.25)))
                        .min_size(vec2(ui.available_width(), 34.0)),
                    )
                    .clicked()
                {
                    self.open_id(id);
                }
            },
        );
    }
    fn project_actions_menu(
        &mut self,
        ui: &mut egui::Ui,
        project: &reelume_native::project::Project,
    ) {
        ui.set_min_width(156.0);
        let id = project.id;
        let enabled = !self.busy && self.workspace.is_some();
        if self
            .icons
            .menu_item(ui, "Copy", "複製專案", enabled, TEXT)
            .clicked()
        {
            ui.close();
            if let Some(w) = &self.workspace
                && let Err(error) = w.duplicate(id)
            {
                self.fail(error);
            }
            self.refresh();
        }
        if self
            .icons
            .menu_item(ui, "Upload", "打包專案", enabled, TEXT)
            .clicked()
        {
            ui.close();
            self.export_package(project.clone());
        }
        if self
            .icons
            .menu_item(ui, "History", "建立快照", enabled, TEXT)
            .clicked()
        {
            ui.close();
            if let Some(w) = &self.workspace {
                match w.snapshot(project) {
                    Ok(()) => self.info = Some("已建立專案快照".into()),
                    Err(error) => self.fail(error),
                }
            }
        }
        if self
            .icons
            .menu_item(ui, "RotateCcw", "快照還原", enabled, TEXT)
            .clicked()
        {
            ui.close();
            if let Some(w) = &self.workspace {
                match w.snapshots(id) {
                    Ok(items) => self.snapshot_browser = Some((id, items)),
                    Err(error) => self.fail(error),
                }
            }
        }
        ui.separator();
        if self
            .icons
            .menu_item(ui, "Trash2", "移至回收區", enabled, DANGER)
            .clicked()
        {
            ui.close();
            if let Some(w) = &self.workspace
                && let Err(error) = w.move_to_trash(id, false)
            {
                self.fail(error);
            }
            self.refresh();
        }
    }
    pub fn brand(&self, ui: &mut egui::Ui) {
        let (r, _) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::hover());
        ui.painter().rect_filled(r, 10.0, ACCENT);
        self.icons
            .paint(ui.painter(), "Scissors", r.shrink(5.0), BG);
        ui.label(egui::RichText::new("Reelume.").font(bold(23.0)));
    }
}
