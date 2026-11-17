use crate::{
    app::{Reelume, Tab},
    theme::{self, *},
};
use eframe::egui::{self, Align2, Color32, FontId, Rect, Sense, Stroke, pos2, vec2};
use reelume_native::{editing, project::Clip};
use serde_json::json;

use uuid::Uuid;
fn timecode(frame: u64, fps: u32) -> String {
    let fps = fps as u64;
    format!(
        "{:02}:{:02}:{:02}:{:02}",
        frame / fps / 3600,
        frame / fps / 60 % 60,
        frame / fps % 60,
        frame % fps
    )
}
fn color(s: &str, fallback: Color32) -> Color32 {
    let s = s.trim_start_matches('#');
    u32::from_str_radix(s, 16)
        .ok()
        .filter(|_| s.len() == 6)
        .map(|v| Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8))
        .unwrap_or(fallback)
}
impl Reelume {
    fn media_actions(&mut self, ui: &mut egui::Ui, m: &reelume_native::storage::MediaRecord) {
        if ui
            .add_enabled(!self.busy, egui::Button::new("重新連結素材…"))
            .clicked()
        {
            self.relink(m.id);
            ui.close();
        }
        if m.kind == "video"
            && ui
                .add_enabled(!self.busy, egui::Button::new("建立 540p 代理檔"))
                .clicked()
        {
            self.create_proxy(m.clone());
            ui.close();
        }
        if m.has_audio
            && ui
                .add_enabled(!self.busy, egui::Button::new("分離人聲"))
                .clicked()
        {
            self.start_vocals(m.id);
            ui.close();
        }
        ui.separator();
        if ui.button("從專案移除素材與相關片段").clicked() {
            let id = m.id;
            self.edit(|p| {
                if p.clips.iter().any(|c| {
                    c.media_id == Some(id)
                        && p.tracks.iter().any(|t| t.id == c.track_id && t.locked)
                }) {
                    return Err("素材仍被鎖定軌道使用，請先解鎖".into());
                }
                p.media_ids.retain(|m| *m != id);
                p.clips.retain(|c| c.media_id != Some(id));
                p.logo_media_ids.retain(|m| *m != id);
                Ok(())
            });
            ui.close();
        }
    }
    pub(crate) fn selected_ids(&self) -> Vec<Uuid> {
        let mut ids = self.selection.clone();
        if let Some(id) = self.selected {
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        reelume_native::selection::expand(&self.project, &ids)
    }
    fn select_clip(&mut self, id: Uuid, extend: bool) {
        if let Some(effect) = self
            .project
            .clips
            .iter()
            .find(|c| c.id == id && c.kind == "effect")
            .and_then(|c| c.extra.get("effects"))
            .and_then(|e| e["enabled"].as_array())
            .and_then(|v| v.first())
            .and_then(|v| v.as_str())
        {
            self.effect_selected = effect.into();
        }

        if extend {
            if self.selection.contains(&id) {
                self.selection.retain(|x| *x != id);
            } else {
                if let Some(previous) = self.selected {
                    if !self.selection.contains(&previous) {
                        self.selection.push(previous);
                    }
                }
                self.selection.push(id);
            }
            self.selected = self.selection.last().copied();
        } else {
            self.selection.clear();
            self.selected = Some(id);
        }
    }
    fn split_selected(&mut self) {
        let ids = self.selected_ids();
        let at = self.frame;
        self.edit(|p| reelume_native::selection::split(p, &ids, at).map(|_| ()));
    }
    fn remove_selected(&mut self) {
        let ids = self.selected_ids();
        self.edit(|p| reelume_native::selection::remove(p, &ids));
        if !self.error {
            self.selected = None;
            self.selection.clear();
        }
    }

    pub fn editor_ui(&mut self, root: &mut egui::Ui) {
        let ctx = root.ctx().clone();
        if self.preview_fullscreen {
            if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.preview_fullscreen = false;
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
            }
            if !ctx.egui_wants_keyboard_input() && ctx.input(|i| i.key_pressed(egui::Key::Space)) {
                self.toggle_play();
            }
            self.preview_ui(root);
            return;
        }
        if !ctx.egui_wants_keyboard_input() {
            if self.selected.is_none() {
                if let Some(id) = self.selected_marker.clone() {
                    let modifiers = ctx.input(|i| i.modifiers);
                    let delete = ctx.input_mut(|i| {
                        i.consume_key(modifiers, egui::Key::Delete)
                            || i.consume_key(modifiers, egui::Key::Backspace)
                    });
                    let delta = if ctx.input_mut(|i| i.consume_key(modifiers, egui::Key::ArrowLeft))
                    {
                        -1
                    } else if ctx.input_mut(|i| i.consume_key(modifiers, egui::Key::ArrowRight)) {
                        1
                    } else {
                        0
                    };
                    if delete {
                        self.edit(|p| {
                            if let Some(markers) =
                                p.extra.get_mut("markers").and_then(|v| v.as_array_mut())
                            {
                                markers.retain(|m| m["id"] != id);
                            }
                            Ok(())
                        });
                        self.selected_marker = None;
                    } else if delta != 0 {
                        let step = delta
                            * if modifiers.shift {
                                self.project.fps as i64
                            } else {
                                1
                            };
                        self.edit(|p| reelume_native::editing::move_marker(p, &id, step));
                    }
                }
            }
            let command = ctx.input(|i| i.modifiers.command);
            if ctx.input(|i| i.key_pressed(egui::Key::Space)) {
                self.toggle_play();
            }
            if command && ctx.input(|i| i.key_pressed(egui::Key::B)) {
                self.split_selected();
            }
            if command && ctx.input(|i| i.key_pressed(egui::Key::Z)) {
                self.history(ctx.input(|i| i.modifiers.shift));
            }
            if command && ctx.input(|i| i.key_pressed(egui::Key::A)) {
                self.selection = self.project.clips.iter().map(|c| c.id).collect();
                self.selected = self.selection.last().copied();
            }
            if command && ctx.input(|i| i.key_pressed(egui::Key::D)) {
                let ids = self.selected_ids();
                self.edit(|p| reelume_native::selection::duplicate(p, &ids).map(|_| ()));
            }
            if command && ctx.input(|i| i.key_pressed(egui::Key::G)) {
                let ids = self.selected_ids();
                let enabled = !ctx.input(|i| i.modifiers.shift);
                self.edit(|p| reelume_native::selection::relation(p, &ids, "groupId", enabled));
            }
            if command && ctx.input(|i| i.key_pressed(egui::Key::E)) {
                self.export_open = true;
            }
            if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.drag_origin = None;
                self.trim_origin = None;
            }
            if !command && ctx.input(|i| i.key_pressed(egui::Key::M)) {
                let frame = self.frame;
                self.edit(|p| {
                    let markers = p
                        .extra
                        .entry("markers".into())
                        .or_insert(json!([]))
                        .as_array_mut()
                        .ok_or("標記格式錯誤")?;
                    if markers.len() >= 1000 {
                        return Err("最多 1000 個標記".into());
                    }
                    markers.push(json!({"id":Uuid::new_v4(),"frame":frame,"name":"標記"}));
                    Ok(())
                });
            }
            if command && ctx.input(|i| i.key_pressed(egui::Key::S)) {
                self.save();
            }
            if ctx
                .input(|i| i.key_pressed(egui::Key::Delete) || i.key_pressed(egui::Key::Backspace))
            {
                if ctx.input(|i| i.modifiers.shift) {
                    let ids = self.selected_ids();
                    self.edit(|p| reelume_native::selection::ripple_remove(p, &ids));
                } else {
                    self.remove_selected();
                }
            }
            for (key, forward) in [(egui::Key::ArrowLeft, false), (egui::Key::ArrowRight, true)] {
                if ctx.input(|i| i.key_pressed(key)) {
                    let step = if ctx.input(|i| i.modifiers.shift) {
                        self.project.fps as u64
                    } else {
                        1
                    };
                    self.frame = if forward {
                        (self.frame + step).min(self.project.end())
                    } else {
                        self.frame.saturating_sub(step)
                    };
                    self.stop_playback();
                }
            }
        }
        egui::Panel::top("editor-header").exact_size(64.0).frame(egui::Frame::new().fill(LOW).inner_margin(egui::Margin::symmetric(22,12))).show(root,|ui|{ui.horizontal(|ui|{
            ui.add_space(70.0);self.brand(ui);ui.add_space(8.0);if ui.small_button(concat!("v", env!("CARGO_PKG_VERSION"))).clicked(){self.info=Some(format!("Reelume {}\n程式位置：{}",env!("CARGO_PKG_VERSION"),std::env::current_exe().map(|p|p.display().to_string()).unwrap_or_default()));}ui.separator();
            if self.icons.button(ui,"Home","返回專案首頁",!self.busy).clicked()&&(!self.dirty||self.save()){self.leave_editor();}
            if ui.add_sized([(ui.available_width() - 400.0).clamp(90.0, 220.0), 30.0], egui::Button::image_and_text(self.icons.image("Pencil", 14.0, MUTED), &self.project.name).truncate()).on_hover_text(format!("{}\n重新命名專案", self.project.name)).clicked() { self.rename=Some((self.project.id,self.project.name.clone())); }theme::text(ui,if self.dirty{"正在儲存…"}else{"✓ 已儲存至本機"},10.0,MUTED);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{
                if ui.add_enabled((!self.busy || self.export_cancel.is_some()) && self.project.end()>0,egui::Button::new(egui::RichText::new(if self.export_cancel.is_some() { "匯出進度  ↗" } else { "匯出影片  ↗" }).color(BG)).fill(ACCENT).stroke(Stroke::NONE).min_size(vec2(116.0,36.0))).clicked() { self.export_open=true; }
                if self.icons.button(ui,"Keyboard","快捷鍵",true).clicked(){self.info=Some("播放／暫停：Space\n分割片段：⌘ B\n復原／重做：⌘ Z／⌘ Shift Z\n儲存專案：⌘ S\n逐格移動：←／→\n移動一秒：Shift ←／→\n刪除片段：Delete".into());}
                if self.icons.button(ui,"Redo2","重做",!self.redo.is_empty()).clicked(){self.history(true)}if self.icons.button(ui,"Undo2","復原",!self.undo.is_empty()).clicked(){self.history(false)}
            });
        });});
        egui::Panel::bottom("timeline")
            .default_size(300.0)
            .min_size(190.0)
            .resizable(true)
            .frame(theme::panel())
            .show(root, |ui| self.timeline_ui(ui));
        egui::Panel::left("navigation")
            .exact_size(58.0)
            .frame(
                egui::Frame::new()
                    .fill(LOW)
                    .inner_margin(egui::Margin::symmetric(5, 12)),
            )
            .show(root, |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.spacing_mut().interact_size.y =
                    ((ui.available_height() - 30.0) / 8.0).clamp(28.0, 44.0);
                egui::ScrollArea::vertical()
                    .id_salt("tool-navigation")
                    .show(ui, |ui| {
                        for (tab, icon) in [
                            (Tab::Media, "Film"),
                            (Tab::Logo, "Stamp"),
                            (Tab::Text, "Type"),
                            (Tab::Captions, "Captions"),
                            (Tab::Atmosphere, "Sparkles"),
                            (Tab::Filters, "SlidersHorizontal"),
                            (Tab::Transitions, "Blend"),
                            (Tab::Shapes, "Shapes"),
                        ] {
                            let active = self.tab == tab;
                            if self
                                .icons
                                .navigation(ui, icon, tab.title(), active)
                                .clicked()
                            {
                                self.tab = tab;
                            }
                        }
                    });
            });
        let library_panel = egui::Panel::left("library")
            .default_size(self.library_width)
            .min_size(220.0)
            .max_size(460.0)
            .resizable(true)
            .frame(theme::panel())
            .show(root, |ui| {
                self.library_width = ui.available_width();
                self.library_ui(ui)
            });
        let inspector_panel = egui::Panel::right("inspector")
            .default_size(self.inspector_width)
            .min_size(240.0)
            .max_size(420.0)
            .resizable(true)
            .frame(theme::panel())
            .show(root, |ui| {
                self.inspector_width = ui.available_width();
                self.inspector_ui(ui)
            });
        if !ctx.input(|i| i.pointer.any_down()) {
            let mut widths = [
                library_panel.response.rect.width(),
                inspector_panel.response.rect.width(),
            ];
            if ctx.input(|i| {
                i.pointer
                    .button_double_clicked(egui::PointerButton::Primary)
            }) {
                if let Some(pos) = ctx.input(|i| i.pointer.interact_pos()) {
                    for (i, edge, salt, default) in [
                        (0, library_panel.response.rect.right(), "library", 272.0),
                        (1, inspector_panel.response.rect.left(), "inspector", 270.0),
                    ] {
                        if (pos.x - edge).abs() < 6.0 {
                            ctx.data_mut(|d| {
                                d.remove::<egui::containers::panel::PanelState>(
                                    root.scope_id().with(salt),
                                )
                            });
                            widths[i] = default;
                        }
                    }
                }
            }
            self.library_width = widths[0];
            self.inspector_width = widths[1];
            if let Some(w) = &mut self.workspace {
                let value = json!({"library":widths[0],"inspector":widths[1]});
                if w.preferences.extra.get("panelWidths") != Some(&value) {
                    let mut prefs = w.preferences.clone();
                    prefs.extra.insert("panelWidths".into(), value);
                    if let Err(e) = w.save_preferences(prefs) {
                        self.fail(e);
                    }
                }
            }
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(LOW).inner_margin(0))
            .show(root, |ui| self.preview_ui(ui));
    }
    fn toggle_play(&mut self) {
        if self.playing {
            self.stop_playback();
        } else {
            self.start_playback();
        }
    }
    fn library_ui(&mut self, ui: &mut egui::Ui) {
        theme::header(ui, self.tab.title());
        let bottom = ui.max_rect().bottom() - 46.0;
        let scroll_height = (ui.available_height() - 47.0).max(50.0);
        egui::ScrollArea::vertical()
            .max_height(scroll_height)
            .show(ui, |ui| {
                egui::Frame::new().inner_margin(16).show(ui, |ui| {
                    ui.set_width((self.library_width - 32.0).max(180.0));
                    match self.tab {
                        Tab::Media => {
                            ui.add_enabled_ui(!self.busy, |ui| {
                                if ui
                                    .add_sized(
                                        [ui.available_width(), 44.0],
                                        egui::Button::new(
                                            egui::RichText::new("＋  匯入媒體")
                                                .color(ACCENT)
                                                .font(bold(13.0)),
                                        )
                                        .fill(SELECTED)
                                        .stroke(Stroke::new(1.0, ACCENT.gamma_multiply(0.25))),
                                    )
                                    .clicked()
                                {
                                    self.choose_media(false);
                                }
                            });
                            theme::text(ui, "支援影片、圖片、音訊，也可直接拖入", 10.0, MUTED);
                            if let Some(rec) = &self.recording {
                                ui.label(format!(
                                    "● 錄音中 {:.1} 秒",
                                    rec.started.elapsed().as_secs_f64()
                                ));
                                ui.horizontal(|ui| {
                                    if ui.button("停止並儲存").clicked() {
                                        if let Some(rec) = self.recording.take() {
                                            let tx = self.tx.clone();
                                            let project = self.project.id;
                                            std::thread::spawn(move || {
                                                let _ = tx.send(crate::app::Event::Imported(
                                                    project,
                                                    vec![rec.finish()],
                                                    false,
                                                ));
                                            });
                                        }
                                    }
                                    if ui.button("取消錄音").clicked() {
                                        self.recording = None;
                                        self.busy = false;
                                    }
                                });
                            } else if ui
                                .add_enabled(
                                    !self.busy,
                                    egui::Button::image_and_text(
                                        self.icons.image("Mic", 16.0, MUTED),
                                        "錄製旁白",
                                    )
                                    .min_size(vec2(ui.available_width(), 34.0)),
                                )
                                .clicked()
                            {
                                self.stop_playback();
                                if let Some(w) = &self.workspace {
                                    match reelume_native::recording::Recording::start(&w.root) {
                                        Ok(rec) => {
                                            self.recording = Some(rec);
                                            self.busy = true;
                                        }
                                        Err(e) => self.fail(e),
                                    }
                                }
                            }
                            ui.add_space(8.0);
                            ui.horizontal(|ui| {
                                ui.add_sized(
                                    [ui.available_width() - 38.0, 36.0],
                                    egui::TextEdit::singleline(&mut self.media_search)
                                        .hint_text("搜尋檔案名稱…"),
                                );
                                if ui
                                    .add_enabled(
                                        !self.media_search.is_empty(),
                                        egui::Button::new("×").min_size(vec2(30.0, 36.0)),
                                    )
                                    .on_hover_text("清除搜尋")
                                    .clicked()
                                {
                                    self.media_search.clear();
                                }
                            });
                            let media = self.media();
                            ui.horizontal_wrapped(|ui| {
                                for (id, label) in [
                                    ("all", "全部"),
                                    ("video", "影片"),
                                    ("image", "圖片"),
                                    ("audio", "音訊"),
                                ] {
                                    let count = media
                                        .iter()
                                        .filter(|m| id == "all" || m.kind == id)
                                        .count();
                                    if ui
                                        .selectable_label(
                                            self.filter == id,
                                            format!("{label} {count}"),
                                        )
                                        .clicked()
                                    {
                                        self.filter = id.into();
                                    }
                                }
                            });
                            let query = self.media_search.trim().to_lowercase();
                            let items = media
                                .iter()
                                .filter(|m| {
                                    (self.filter == "all" || self.filter == m.kind)
                                        && m.name.to_lowercase().contains(&query)
                                })
                                .collect::<Vec<_>>();
                            theme::text(
                                ui,
                                format!("{} 個素材 · 可拖曳至時間軸", items.len()),
                                10.0,
                                MUTED,
                            );
                            if items.is_empty() {
                                ui.add_space(26.0);
                                ui.vertical_centered(|ui| {
                                    ui.add(self.icons.image("FolderOpen", 30.0, MUTED));
                                    theme::text(
                                        ui,
                                        if media.is_empty() {
                                            "尚未匯入素材"
                                        } else {
                                            "找不到符合的素材"
                                        },
                                        13.0,
                                        TEXT,
                                    );
                                    theme::text(
                                        ui,
                                        if media.is_empty() {
                                            "拖入影片、圖片或音訊，開始剪輯"
                                        } else {
                                            "試試其他名稱，或清除篩選"
                                        },
                                        11.0,
                                        MUTED,
                                    );
                                    if !media.is_empty() && ui.button("顯示全部素材").clicked()
                                    {
                                        self.media_search.clear();
                                        self.filter = "all".into();
                                    }
                                });
                            }
                            let columns = if ui.available_width() >= 300.0 { 2 } else { 1 };
                            let gap = ui.spacing().item_spacing.x;
                            let card_width = (ui.available_width() - gap * (columns - 1) as f32)
                                / columns as f32;
                            for row in items.chunks(columns) {
                                ui.horizontal_top(|ui| {
                                    for m in row {
                                        ui.push_id(m.id, |ui| {
                                            egui::Frame::new()
                                                .fill(LOW)
                                                .stroke(Stroke::new(1.0, BORDER))
                                                .corner_radius(8)
                                                .inner_margin(10)
                                                .show(ui, |ui| {
                                                    ui.with_layout(
                                                        egui::Layout::top_down(egui::Align::Min),
                                                        |ui| {
                                                            let width =
                                                                (card_width - 22.0).max(80.0);
                                                            ui.set_width(width);
                                                            let (r, response) = ui
                                                                .allocate_exact_size(
                                                                    vec2(width, width * 9.0 / 16.0),
                                                                    Sense::click_and_drag(),
                                                                );
                                                            ui.painter().rect_filled(
                                                                r,
                                                                5.0,
                                                                Color32::from_gray(33),
                                                            );
                                                            if ui.is_rect_visible(r) {
                                                                let key = format!("thumb:{}", m.id);
                                                                if let Some(tex) =
                                                                    self.textures.get(&key)
                                                                {
                                                                    let size = tex.size_vec2();
                                                                    let scale = (r.width()
                                                                        / size.x)
                                                                        .min(r.height() / size.y);
                                                                    let fitted =
                                                                        Rect::from_center_size(
                                                                            r.center(),
                                                                            size * scale,
                                                                        );
                                                                    ui.painter().image(
                                                                        tex.id(),
                                                                        fitted,
                                                                        Rect::from_min_max(
                                                                            pos2(0.0, 0.0),
                                                                            pos2(1.0, 1.0),
                                                                        ),
                                                                        Color32::WHITE,
                                                                    );
                                                                } else {
                                                                    self.icons.paint(
                                                                        ui.painter(),
                                                                        if m.kind == "audio" {
                                                                            "Music2"
                                                                        } else {
                                                                            "Film"
                                                                        },
                                                                        Rect::from_center_size(
                                                                            r.center(),
                                                                            vec2(30.0, 30.0),
                                                                        ),
                                                                        MUTED,
                                                                    );
                                                                    if m.kind != "audio" {
                                                                        self.request_frame(
                                                                            (*m).clone(),
                                                                            key,
                                                                            0.0,
                                                                        );
                                                                    }
                                                                }
                                                                let kind = match m.kind.as_str() {
                                                                    "video" => "影片",
                                                                    "audio" => "音訊",
                                                                    _ => "圖片",
                                                                };
                                                                let badge = Rect::from_min_size(
                                                                    r.min + vec2(6.0, 6.0),
                                                                    vec2(38.0, 22.0),
                                                                );
                                                                ui.painter().rect_filled(
                                                                    badge,
                                                                    4.0,
                                                                    Color32::from_black_alpha(190),
                                                                );
                                                                ui.painter().text(
                                                                    badge.center(),
                                                                    Align2::CENTER_CENTER,
                                                                    kind,
                                                                    FontId::proportional(10.0),
                                                                    TEXT,
                                                                );
                                                                if m.kind != "image" {
                                                                    let seconds =
                                                                        m.duration.max(0.0).round()
                                                                            as u64;
                                                                    let badge = Rect::from_min_size(
                                                                        r.right_bottom()
                                                                            - vec2(60.0, 28.0),
                                                                        vec2(54.0, 22.0),
                                                                    );
                                                                    ui.painter().rect_filled(
                                                                        badge,
                                                                        4.0,
                                                                        Color32::from_black_alpha(
                                                                            190,
                                                                        ),
                                                                    );
                                                                    ui.painter().text(
                                                                        badge.center(),
                                                                        Align2::CENTER_CENTER,
                                                                        format!(
                                                                            "{:02}:{:02}",
                                                                            seconds / 60,
                                                                            seconds % 60
                                                                        ),
                                                                        FontId::proportional(10.0),
                                                                        TEXT,
                                                                    );
                                                                }
                                                            }
                                                            response.dnd_set_drag_payload(m.id);
                                                            if response.clicked() {
                                                                self.add_media(m.id, false);
                                                            }
                                                            response.context_menu(|ui| {
                                                                self.media_actions(ui, m)
                                                            });
                                                            response.on_hover_text(format!(
                                                                "{}\n{}\n點擊加入，或拖曳至時間軸",
                                                                m.name,
                                                                m.path.display()
                                                            ));
                                                            ui.add(
                                                                egui::Label::new(
                                                                    egui::RichText::new(&m.name)
                                                                        .font(bold(12.0)),
                                                                )
                                                                .truncate(),
                                                            )
                                                            .on_hover_text(&m.name);
                                                            let used = self
                                                                .project
                                                                .clips
                                                                .iter()
                                                                .filter(|c| {
                                                                    c.media_id == Some(m.id)
                                                                })
                                                                .count();
                                                            ui.horizontal(|ui| {
                                                                let detail = if m.kind == "audio" {
                                                                    "音訊素材".into()
                                                                } else {
                                                                    format!(
                                                                        "{} × {}",
                                                                        m.width, m.height
                                                                    )
                                                                };
                                                                theme::text(
                                                                    ui, detail, 10.0, MUTED,
                                                                );
                                                                if used > 0 {
                                                                    theme::text(
                                                                        ui,
                                                                        format!("已加入 {used}"),
                                                                        10.0,
                                                                        Color32::from_rgb(
                                                                            154, 205, 177,
                                                                        ),
                                                                    );
                                                                }
                                                            });
                                                            ui.horizontal(|ui| {
                                                                if ui
                                                                    .add_sized(
                                                                        [width - 46.0, 44.0],
                                                                        egui::Button::new(
                                                                            "＋ 加入",
                                                                        ),
                                                                    )
                                                                    .clicked()
                                                                {
                                                                    self.add_media(m.id, false);
                                                                }
                                                                ui.menu_button("⋯", |ui| {
                                                                    self.media_actions(ui, m)
                                                                })
                                                                .response
                                                                .on_hover_text("更多操作");
                                                            });
                                                        },
                                                    );
                                                });
                                        });
                                    }
                                });
                            }
                        }
                        Tab::Logo => self.logo_library(ui),
                        Tab::Text => {
                            if theme::primary(ui, "＋  新增文字").clicked() {
                                self.add_text(false)
                            }
                            theme::section(ui, "文字樣式");

                            for (label, sample) in [
                                ("中文標題", "慢下來，看見更多。"),
                                ("英文標題", "MAKE IT YOURS."),
                            ] {
                                if ui
                                    .add_sized(
                                        [ui.available_width(), 88.0],
                                        egui::Button::new(format!("{sample}\n\n{label}  ＋")),
                                    )
                                    .clicked()
                                {
                                    self.add_text(false);
                                    if let Some(id) = self.selected {
                                        let text = sample.to_string();
                                        self.edit(|p| {
                                            if let Some(c) = p.clips.iter_mut().find(|c| c.id == id)
                                            {
                                                c.extra.insert("text".into(), text.into());
                                            }
                                            Ok(())
                                        });
                                    }
                                }
                            }
                        }
                        Tab::Captions => {
                            theme::text(ui, "建立字幕、校對文字，再調整樣式。", 11.0, MUTED);
                            if self.caption_review.is_some()
                                && ui.button("繼續校對辨識結果").clicked()
                            {
                                self.review_open = true;
                            }
                            if self
                                .project
                                .extra
                                .get("pendingLyrics")
                                .and_then(|v| v.as_array())
                                .is_some_and(|v| !v.is_empty())
                                && ui.button("處理未對齊歌詞").clicked()
                            {
                                self.review_pending_lyrics();
                            }
                            if theme::primary(ui, "＋  新增字幕").clicked() {
                                self.add_text(true)
                            }
                            ui.horizontal_wrapped(|ui| {
                                if ui.button("匯入 SRT 字幕").clicked() {
                                    self.import_srt()
                                }
                                if ui.button("匯出 SRT 字幕").clicked() {
                                    self.export_srt()
                                }
                            });
                            ui.menu_button("更多字幕操作", |ui| {
                                if ui.button("批次編輯字幕").clicked() {
                                    self.caption_batch = Some(crate::caption_batch_ui::Batch {
                                        draft: self.project.clone(),
                                        revision: self.revision,
                                        scope: 0,
                                        query: String::new(),
                                        options: Default::default(),
                                        excluded: Default::default(),
                                        use_style: false,
                                        track: String::new(),
                                        custom_style: false,
                                        style: Default::default(),
                                    });
                                }

                                if ui.button("匯出所選歌詞 LRC").clicked() {
                                    if let Some(c) = self.selected.and_then(|id| {
                                        self.project.clips.iter().find(|c| c.id == id)
                                    }) {
                                        match reelume_native::karaoke::lrc(c, self.project.fps) {
                                            Ok(text) => {
                                                if let Some(path) = rfd::FileDialog::new()
                                                    .set_file_name("歌詞.lrc")
                                                    .save_file()
                                                {
                                                    if let Err(e) = std::fs::write(path, text) {
                                                        self.fail(e);
                                                    }
                                                }
                                            }
                                            Err(e) => self.fail(e),
                                        }
                                    } else {
                                        self.fail("請選取已完成逐字校時的文字片段");
                                    }
                                }
                            });
                            self.caption_library(ui);

                            ui.separator();
                            egui::CollapsingHeader::new("自動辨識與原稿對齊")
                                .default_open(false)
                                .show(ui, |ui| {
                                    let previous_options = self.speech_options.clone();
                                    egui::ComboBox::from_id_salt("speech-language")
                                        .selected_text(&self.speech_options.language)
                                        .show_ui(ui, |ui| {
                                            for (id, label) in [
                                                ("auto", "自動偵測"),
                                                ("zh", "中文"),
                                                ("en", "英文"),
                                                ("ja", "日文"),
                                                ("ko", "韓文"),
                                                ("es", "西班牙文"),
                                                ("fr", "法文"),
                                                ("de", "德文"),
                                            ] {
                                                ui.selectable_value(
                                                    &mut self.speech_options.language,
                                                    id.into(),
                                                    label,
                                                );
                                            }
                                        });
                                    ui.checkbox(
                                        &mut self.speech_options.traditional,
                                        "轉為繁體中文",
                                    );
                                    ui.checkbox(&mut self.speech_options.karaoke, "逐字時間與高亮");
                                    ui.checkbox(&mut self.speech_options.lyrics, "歌詞分句");
                                    ui.add_enabled_ui(self.speech_options.lyrics, |ui| {
                                        ui.checkbox(
                                            &mut self.speech_options.vocal_focus,
                                            "歌詞人聲頻段強化",
                                        );
                                    });
                                    if previous_options != self.speech_options {
                                        self.persist_speech_options();
                                    }
                                    ui.checkbox(
                                        &mut self.speech_selected_only,
                                        "只辨識選取的影片／音訊",
                                    );

                                    if ui
                                        .add_enabled(
                                            !self.busy && reelume_native::ai::speech_available(),
                                            egui::Button::new("辨識字幕／繼續上次工作"),
                                        )
                                        .clicked()
                                    {
                                        self.start_captions();
                                    }
                                    if ui
                                        .add_enabled(
                                            !self.busy && reelume_native::ai::alignment_available(),
                                            egui::Button::new("貼上原稿／歌詞對齊"),
                                        )
                                        .clicked()
                                    {
                                        self.lyrics_open = true;
                                    }
                                    theme::text(
                                        ui,
                                        "已有字幕可匯入 SRT 並在右側調整樣式。",
                                        10.0,
                                        MUTED,
                                    );
                                });
                        }
                        Tab::Filters => {
                            theme::text(ui, "先選取畫面片段，套用後可在右側微調。", 10.0, MUTED);
                            let valid = self
                                .selected
                                .and_then(|id| self.project.clips.iter().find(|c| c.id == id))
                                .is_some_and(|c| {
                                    c.kind != "audio"
                                        && c.kind != "effect"
                                        && self
                                            .project
                                            .tracks
                                            .iter()
                                            .any(|t| t.id == c.track_id && !t.locked)
                                });
                            egui::Grid::new("filter-presets")
                                .num_columns(2)
                                .spacing(vec2(8.0, 12.0))
                                .show(ui, |ui| {
                                    for (i, (name, art, b, contrast, sat, blur)) in [
                                        ("原始", "original", 0.0, 1.0, 1.0, 0.0),
                                        ("電影感", "cinema", -0.04, 1.24, 0.78, 0.0),
                                        ("日常", "everyday", 0.06, 1.05, 1.12, 0.0),
                                        ("黑白", "monochrome", 0.0, 1.2, 0.0, 0.0),
                                        ("淡彩", "soft", 0.08, 0.85, 0.75, 0.0),
                                        ("濃郁", "vivid", 0.0, 1.15, 1.55, 0.0),
                                        ("低光", "night", -0.15, 1.3, 0.65, 0.0),
                                        ("柔焦", "dream", 0.05, 0.95, 0.9, 4.0),
                                    ]
                                    .into_iter()
                                    .enumerate()
                                    {
                                        if self
                                            .icons
                                            .artwork_button(
                                                ui,
                                                &format!("filters-{art}"),
                                                name,
                                                valid,
                                                false,
                                                100.0,
                                            )
                                            .clicked()
                                        {
                                            if let Some(id) = self.selected {
                                                self.edit(|p| {
                                                    let c = p
                                                        .clips
                                                        .iter_mut()
                                                        .find(|c| c.id == id)
                                                        .ok_or("片段不存在")?;
                                                    for (key, value) in [
                                                        ("brightness", b),
                                                        ("contrast", contrast),
                                                        ("saturation", sat),
                                                        ("blur", blur),
                                                    ] {
                                                        c.extra.insert(key.into(), json!(value));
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
                        Tab::Transitions => {
                            let valid = self
                                .selected
                                .and_then(|id| self.project.clips.iter().find(|c| c.id == id))
                                .is_some_and(|c| {
                                    c.kind != "audio"
                                        && c.kind != "effect"
                                        && self
                                            .project
                                            .tracks
                                            .iter()
                                            .any(|t| t.id == c.track_id && !t.locked)
                                });
                            for (kind, label) in [
                                ("fade", "淡入淡出"),
                                ("dissolve", "交叉溶解"),
                                ("in", "淡入"),
                                ("out", "淡出"),
                                ("none", "移除淡化"),
                            ] {
                                if self
                                    .icons
                                    .artwork_button(
                                        ui,
                                        &format!("transitions-{kind}"),
                                        label,
                                        valid,
                                        false,
                                        110.0,
                                    )
                                    .clicked()
                                {
                                    if let Some(id) = self.selected {
                                        self.edit(|p| {
                                            if kind == "dissolve" {
                                                return editing::dissolve(p, id);
                                            }
                                            let fade = p.fps as u64 / 2;
                                            let c = p
                                                .clips
                                                .iter_mut()
                                                .find(|c| c.id == id)
                                                .ok_or("片段不存在")?;
                                            c.extra.insert(
                                                "fadeIn".into(),
                                                json!(if kind == "fade" || kind == "in" {
                                                    fade.min(c.duration)
                                                } else {
                                                    0
                                                }),
                                            );
                                            c.extra.insert(
                                                "fadeOut".into(),
                                                json!(if kind == "fade" || kind == "out" {
                                                    fade.min(c.duration)
                                                } else {
                                                    0
                                                }),
                                            );
                                            Ok(())
                                        });
                                    }
                                }
                            }
                        }
                        Tab::Shapes => {
                            for (label, shape) in [("圓角矩形", "rectangle"), ("圓形", "circle")]
                            {
                                if ui
                                    .add_sized(
                                        [ui.available_width(), 80.0],
                                        egui::Button::new(label),
                                    )
                                    .clicked()
                                {
                                    let track = self
                                        .project
                                        .tracks
                                        .iter()
                                        .find(|t| t.kind == "video" && !t.locked)
                                        .map(|t| t.id.clone());
                                    if let Some(track) = track {
                                        let mut c = editing::new_clip(
                                            "shape",
                                            &track,
                                            self.frame,
                                            self.project.fps as u64 * 3,
                                            label,
                                        );
                                        c.extra.insert("shape".into(), shape.into());
                                        c.extra.insert("color".into(), "#b8e6bd".into());
                                        let id = c.id;
                                        self.edit(|p| editing::insert_clip(p, c).map(|_| ()));
                                        self.selected = Some(id);
                                    }
                                }
                            }
                        }
                        Tab::Atmosphere => self.effects_library(ui),
                    }
                });
            });
        let rect = Rect::from_min_size(
            pos2(ui.max_rect().left(), bottom),
            vec2(ui.available_width(), 46.0),
        );
        ui.painter().line_segment(
            [rect.left_top(), rect.right_top()],
            Stroke::new(1.0, BORDER),
        );
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(rect)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
            |ui| {
                ui.add_space(12.0);
                if ui
                    .add(
                        egui::Button::image_and_text(
                            self.icons.image("Film", 16.0, MUTED),
                            "開啟示範專案",
                        )
                        .frame_when_inactive(false),
                    )
                    .clicked()
                    && !self.busy
                    && (!self.dirty || self.save())
                {
                    self.demo();
                }
            },
        );
    }
    fn preview_ui(&mut self, ui: &mut egui::Ui) {
        let composite_key = self.composite_preview(ui.ctx());
        let compact = ui.available_width() < 600.0;
        ui.allocate_ui(vec2(ui.available_width(), 40.0), |ui| {
            ui.horizontal(|ui| {
                ui.add_space(19.0);
                ui.label(egui::RichText::new("預覽").font(bold(12.0)));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add_space(20.0);
                    theme::text(
                        ui,
                        format!(
                            "{} × {}  ·  {} fps",
                            self.project.width, self.project.height, self.project.fps
                        ),
                        10.0,
                        MUTED,
                    );
                });
            });
        });
        let available = vec2(
            (ui.available_width() - 88.0).max(100.0),
            (ui.available_height() - if compact { 114.0 } else { 90.0 }).max(100.0),
        );
        let ratio = self.project.width as f32 / self.project.height as f32;
        let size = if available.x / available.y > ratio {
            vec2(available.y * ratio, available.y)
        } else {
            vec2(available.x, available.x / ratio)
        };
        let space = Rect::from_min_size(
            ui.cursor().min,
            vec2(
                ui.available_width(),
                (ui.available_height() - if compact { 100.0 } else { 60.0 }).max(80.0),
            ),
        );
        let canvas = Rect::from_center_size(space.center(), size);
        ui.allocate_rect(space, Sense::hover());
        ui.painter().rect_filled(
            canvas.expand(5.0).translate(vec2(0.0, 3.0)),
            7.0,
            Color32::from_black_alpha(70),
        );
        ui.painter().rect_stroke(
            canvas.expand(1.0),
            1.0,
            Stroke::new(1.0, BORDER),
            egui::StrokeKind::Outside,
        );
        let paint = ui.painter().with_clip_rect(canvas);
        paint.rect_filled(
            canvas,
            0.0,
            color(
                self.project
                    .extra
                    .get("background")
                    .and_then(|v| v.as_str())
                    .unwrap_or("#101418"),
                BG,
            ),
        );
        let mut active = vec![];
        for t in self.project.tracks.iter().rev().filter(|t| !t.hidden) {
            active.extend(
                self.project
                    .clips
                    .iter()
                    .filter(|c| {
                        c.track_id == t.id
                            && c.start <= self.frame
                            && self.frame < c.start + c.duration
                    })
                    .cloned(),
            );
        }
        if self.playback_texture.is_some() || self.textures.contains_key(&composite_key) {
            active.clear();
        }
        for c in active {
            let [x, y, scale, alpha] =
                editing::transform_at(&c, self.frame - c.start).map(|v| v as f32);
            let center = canvas.center() + vec2(x * canvas.width(), y * canvas.height());
            let mut opacity = alpha;
            let rel = self.frame - c.start;
            let fade_in = editing::number(&c, "fadeIn", 0.0) as u64;
            let fade_out = editing::number(&c, "fadeOut", 0.0) as u64;
            if fade_in > 0 {
                opacity *= ((rel as f32 / fade_in as f32).min(1.0)).max(0.0)
            }
            if fade_out > 0 {
                opacity *= ((c.duration - rel) as f32 / fade_out as f32)
                    .min(1.0)
                    .max(0.0)
            }
            if c.kind == "text" {
                let size = editing::number(&c, "fontSize", 70.0) as f32 * canvas.width()
                    / self.project.width as f32
                    * scale;
                let value = editing::text(&c, "text", &c.name);
                let ink =
                    color(editing::text(&c, "color", "#ffffff"), TEXT).gamma_multiply(opacity);
                let outline = editing::number(&c, "textOutline", 0.0) as f32 * canvas.width()
                    / self.project.width as f32;
                if outline > 0.0 {
                    for dx in [-outline, 0.0, outline] {
                        for dy in [-outline, 0.0, outline] {
                            if dx != 0.0 || dy != 0.0 {
                                paint.text(
                                    center + vec2(dx, dy),
                                    Align2::CENTER_CENTER,
                                    value,
                                    FontId::proportional(size),
                                    Color32::BLACK.gamma_multiply(opacity),
                                );
                            }
                        }
                    }
                }
                let r = paint.text(
                    center,
                    Align2::CENTER_CENTER,
                    value,
                    FontId::proportional(size),
                    ink,
                );
                if ui
                    .interact(r, ui.scope_id().with(c.id), Sense::click())
                    .clicked()
                {
                    self.select_clip(c.id, false);
                }
            } else if c.kind == "shape" {
                let r = Rect::from_center_size(
                    center,
                    vec2(canvas.width() * 0.4 * scale, canvas.height() * 0.3 * scale),
                );
                let ink =
                    color(editing::text(&c, "color", "#b8e6bd"), TEXT).gamma_multiply(opacity);
                if editing::text(&c, "shape", "rectangle") == "circle" {
                    paint.circle_filled(center, r.width().min(r.height()) / 2.0, ink);
                } else {
                    paint.rect_filled(r, 12.0, ink);
                }
                if ui
                    .interact(r, ui.scope_id().with(c.id), Sense::click())
                    .clicked()
                {
                    self.select_clip(c.id, false);
                }
            } else if ["image", "video"].contains(&c.kind.as_str()) {
                if let Some(m) = c
                    .media_id
                    .and_then(|id| {
                        self.workspace
                            .as_ref()
                            .and_then(|w| w.media.iter().find(|m| m.id == id))
                    })
                    .cloned()
                {
                    let seconds = c.source_in + rel as f64 / self.project.fps as f64 * c.speed;
                    let key = if c.kind == "image" {
                        format!("thumb:{}", m.id)
                    } else {
                        format!("frame:{}:{}", m.id, self.frame)
                    };
                    if let Some(tex) = self.textures.get(&key) {
                        let ratio = (canvas.width() / m.width.max(1) as f32)
                            .min(canvas.height() / m.height.max(1) as f32)
                            * scale;
                        let r = Rect::from_center_size(
                            center,
                            vec2(m.width as f32 * ratio, m.height as f32 * ratio),
                        );
                        let uv = Rect::from_min_max(
                            pos2(
                                if c.extra
                                    .get("flipX")
                                    .and_then(|v| v.as_bool())
                                    .unwrap_or(false)
                                {
                                    1.0
                                } else {
                                    0.0
                                },
                                0.0,
                            ),
                            pos2(
                                if c.extra
                                    .get("flipX")
                                    .and_then(|v| v.as_bool())
                                    .unwrap_or(false)
                                {
                                    0.0
                                } else {
                                    1.0
                                },
                                1.0,
                            ),
                        );
                        paint.image(tex.id(), r, uv, Color32::WHITE.gamma_multiply(opacity));
                        if ui
                            .interact(r, ui.scope_id().with(c.id), Sense::click())
                            .clicked()
                        {
                            self.select_clip(c.id, false);
                        }
                    } else {
                        self.request_frame(m, key, seconds);
                    }
                }
            }
        }
        if self.playback_texture.is_none() {
            if let Some(tex) = self.textures.get(&composite_key) {
                paint.image(
                    tex.id(),
                    canvas,
                    Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
            }
        }
        if let Some(tex) = &self.playback_texture {
            paint.image(
                tex.id(),
                canvas,
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        }
        if self.play_requested || (self.playing && self.playback_texture.is_none()) {
            paint.text(
                canvas.center(),
                Align2::CENTER_CENTER,
                if self.play_requested {
                    "正在準備音訊…（再按播放可取消）"
                } else {
                    "畫面預覽更新中，音訊持續播放"
                },
                FontId::proportional(14.0),
                TEXT,
            );
        }
        ui.separator();
        if compact {
            ui.horizontal(|ui| {
                ui.add_space(12.0);
                theme::text(
                    ui,
                    format!(
                        "{} / {}",
                        timecode(self.frame, self.project.fps),
                        timecode(self.project.end(), self.project.fps)
                    ),
                    10.0,
                    MUTED,
                );
            });
        }
        ui.horizontal(|ui| {
            ui.add_space(if compact { 8.0 } else { 19.0 });
            if !compact {
                ui.add_sized(
                    [82.0, 24.0],
                    egui::Label::new(
                        egui::RichText::new(timecode(self.frame, self.project.fps))
                            .font(egui::FontId::monospace(10.0)),
                    )
                    .truncate(),
                );
                theme::text(
                    ui,
                    format!("/ {}", timecode(self.project.end(), self.project.fps)),
                    10.0,
                    MUTED,
                );
            }
            ui.add_space((ui.available_width() / 2.0 - 145.0).max(5.0));
            if self
                .icons
                .button(ui, "SkipBack", "回到開頭", true)
                .clicked()
            {
                self.frame = 0;
                self.stop_playback();
            }
            let running = self.playing || self.play_requested;
            let play = egui::Button::image_and_text(
                self.icons
                    .image(if running { "Pause" } else { "Play" }, 19.0, BG),
                egui::RichText::new(if self.play_requested {
                    "取消等待"
                } else if self.playing {
                    "暫停"
                } else {
                    "播放"
                })
                .color(BG),
            )
            .fill(ACCENT)
            .stroke(Stroke::NONE)
            .corner_radius(9)
            .min_size(vec2(78.0, 34.0));
            if ui
                .add_enabled_ui(!self.project.clips.is_empty(), |ui| {
                    ui.add_sized([104.0, 34.0], play)
                })
                .inner
                .on_hover_text("空白鍵：播放／暫停")
                .clicked()
            {
                self.toggle_play()
            }
            if self
                .icons
                .button(ui, "SkipForward", "到片尾", true)
                .clicked()
            {
                self.frame = self.project.end().saturating_sub(1);
                self.stop_playback();
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(12.0);
                if self
                    .icons
                    .button(ui, "Maximize", "切換全螢幕", true)
                    .clicked()
                {
                    self.preview_fullscreen = !self.preview_fullscreen;
                    ui.ctx()
                        .send_viewport_cmd(egui::ViewportCommand::Fullscreen(
                            self.preview_fullscreen,
                        ));
                }
                if self
                    .icons
                    .toggle_button(
                        ui,
                        "Volume2",
                        if self.preview_muted {
                            "取消靜音"
                        } else {
                            "靜音"
                        },
                        true,
                        self.preview_muted,
                    )
                    .clicked()
                {
                    self.preview_muted = !self.preview_muted;
                    if let Some(session) = &self.timeline_audio {
                        session.set_volume(if self.preview_muted { 0.0 } else { 1.0 });
                    }
                }
                if !compact {
                    theme::text(ui, "360p 預覽", 9.0, MUTED);
                }
            });
        });
    }
    fn inspector_ui(&mut self, ui: &mut egui::Ui) {
        let clip = self
            .selected
            .and_then(|id| self.project.clips.iter().find(|c| c.id == id))
            .cloned();
        if self.tab == Tab::Atmosphere && clip.is_none() {
            theme::header(ui, "特效屬性");
            egui::ScrollArea::vertical().show(ui, |ui| {
                egui::Frame::new().inner_margin(18).show(ui, |ui| {
                    let mut effects = self
                        .project
                        .extra
                        .get("effects")
                        .cloned()
                        .unwrap_or_else(reelume_native::effects::defaults);
                    if self.effect_controls(ui, &mut effects) {
                        self.edit(|p| {
                            p.extra.insert("effects".into(), effects);
                            Ok(())
                        });
                    }
                });
            });
            return;
        }
        theme::header(
            ui,
            if clip.is_some() {
                "片段屬性"
            } else {
                "專案設定"
            },
        );
        let tab_id = egui::Id::unique("inspector-tab");
        let mut tab = ui
            .ctx()
            .data_mut(|d| d.get_temp::<String>(tab_id))
            .unwrap_or_else(|| "basic".into());
        if let Some(c) = &clip {
            let has_audio = c.kind == "audio"
                || (c.kind == "video"
                    && self
                        .media()
                        .iter()
                        .any(|m| Some(m.id) == c.media_id && m.has_audio));
            if (tab == "captions" && c.kind != "text")
                || (tab == "audio" && !has_audio)
                || (c.kind == "audio" && tab != "basic" && tab != "audio")
            {
                tab = "basic".into();
            }
            ui.horizontal_wrapped(|ui| {
                for (key, label) in [
                    ("captions", "字幕"),
                    ("basic", if c.kind == "text" { "文字" } else { "基本" }),
                    ("motion", "動畫"),
                    ("color", "調色"),
                    ("audio", "音訊"),
                ] {
                    if (key == "captions" && c.kind != "text")
                        || (key == "audio" && !has_audio)
                        || (c.kind == "audio" && key != "basic" && key != "audio")
                    {
                        continue;
                    }
                    ui.selectable_value(&mut tab, key.into(), label);
                }
            });
            ui.ctx().data_mut(|d| d.insert_temp(tab_id, tab.clone()));
            ui.separator();
        }
        egui::ScrollArea::vertical().id_salt(("inspector-scroll", &tab)).show(ui, |ui| {
            egui::Frame::new().inner_margin(18).show(ui, |ui| {
                ui.set_width((self.inspector_width - 36.0).max(190.0));
                if let Some(mut c) = clip {
                    let original = c.clone();
                    let locked = self
                        .project
                        .tracks
                        .iter()
                        .any(|t| t.id == c.track_id && t.locked);
                    ui.label(egui::RichText::new(&c.name).font(bold(13.0)));
                    let mut changed = false;
                    let mut keep_playback = false;
                    ui.add_enabled_ui(!locked, |ui| {
                        if tab == "basic" || tab == "audio" {
                        ui.label("片段名稱");
                        changed |= ui.text_edit_singleline(&mut c.name).changed();
                        }
                        if tab == "basic" && c.kind == "shape" {
                            for (kind, label) in [("rectangle", "圓角矩形"), ("circle", "圓形")]
                            {
                                if ui
                                    .selectable_label(
                                        editing::text(&c, "shape", "rectangle") == kind,
                                        label,
                                    )
                                    .clicked()
                                {
                                    c.extra.insert("shape".into(), json!(kind));
                                    changed = true;
                                }
                            }
                            let mut color = editing::text(&c, "color", "#ffffff").to_string();
                            ui.label("填色（#RRGGBB）");
                            if ui.text_edit_singleline(&mut color).changed() {
                                c.extra.insert("color".into(), json!(color));
                                changed = true;
                            }
                        }
                        if tab == "basic" && c.kind == "effect" {
                            let mut effects = c
                                .extra
                                .get("effects")
                                .cloned()
                                .unwrap_or_else(reelume_native::effects::defaults);
                            if self.effect_controls(ui, &mut effects) {
                                c.extra.insert("effects".into(), effects);
                                changed = true;
                            }
                        }
                        ui.collapsing("儲存／套用片段設定", |ui| {
                            if ui.button("記住這個片段的設定").clicked() {
                                if let Some(w) = &mut self.workspace {
                                    let mut prefs = w.preferences.clone();
                                    let mut record =
                                        reelume_native::presets::capture(&c, self.project.fps);
                                    record["projectId"] = json!(self.project.id);
                                    let values = prefs
                                        .extra
                                        .entry("clipPresets".into())
                                        .or_insert(json!([]));
                                    if let Some(values) = values.as_array_mut() {
                                        values.retain(|v| {
                                            v["id"] != record["id"]
                                                || (!v["projectId"].is_null()
                                                    && v["projectId"] != record["projectId"])
                                        });
                                        values.insert(0, record);
                                        values.truncate(50);
                                        if let Err(e) = w.save_preferences(prefs) {
                                            self.fail(e);
                                        }
                                    }
                                }
                            }
                            let presets = self
                                .workspace
                                .as_ref()
                                .and_then(|w| w.preferences.extra.get("clipPresets"))
                                .and_then(|v| v.as_array())
                                .cloned()
                                .unwrap_or_default();
                            let kind = c.kind.clone();
                            for preset in presets.into_iter().filter(|v| v["kind"] == kind) {
                                if ui
                                    .button(preset["name"].as_str().unwrap_or("片段設定"))
                                    .clicked()
                                {
                                    match reelume_native::presets::apply(
                                        &preset,
                                        &c,
                                        self.project.fps,
                                    ) {
                                        Ok(value) => {
                                            c = value;
                                            changed = true;
                                        }
                                        Err(e) => self.fail(e),
                                    }
                                }
                            }
                        });
                        if tab == "basic" && c.kind == "text" {
                            theme::section(ui, "文字內容");
                            let mut value = editing::text(&c, "text", &c.name).to_string();
                            if ui
                                .add(egui::TextEdit::multiline(&mut value).desired_rows(3))
                                .changed()
                            {
                                c.extra.insert("text".into(), json!(value));
                                changed = true;
                            }
                            theme::section(ui, "文字樣式");
                            let mut font = editing::text(&c, "fontId", "notosanstc").to_string();
                            changed |= self.font_picker(ui, &mut font);
                            c.extra.insert("fontId".into(), json!(font));
                            changed |= property(ui, &mut c, "fontSize", "字級", 12.0..=300.0, 70.0);
                            changed |=
                                property(ui, &mut c, "textOutline", "黑色描邊", 0.0..=12.0, 0.0);
                            let mut ink = color(editing::text(&c, "color", "#ffffff"), TEXT);
                            ui.horizontal(|ui| {
                                ui.label("文字顏色");
                                if ui.color_edit_button_srgba(&mut ink).changed() {
                                    c.extra.insert(
                                        "color".into(),
                                        json!(format!(
                                            "#{:02x}{:02x}{:02x}",
                                            ink.r(),
                                            ink.g(),
                                            ink.b()
                                        )),
                                    );
                                    changed = true;
                                }
                            });
                        }
                        if tab == "basic" && c.kind == "text" {
                            egui::CollapsingHeader::new("逐字字幕與打點").id_salt(("karaoke-controls",c.id)).default_open(c.extra.get("karaoke").is_some_and(|k|k["enabled"]==true)).show(ui,|ui|{
                            ui.horizontal(|ui| {
                                if ui.button("試聽片段").clicked() {
                                    self.stop_playback();
                                    self.frame = c.start;
                                    self.start_playback();
                                    self.audition_end = Some(c.start + c.duration);
                                }
                                if ui.button("重新分字／重設時間").clicked() {
                                    match reelume_native::karaoke::manual(&mut c) {
                                        Ok(()) => changed = true,
                                        Err(e) => self.fail(e),
                                    }
                                }
                            });
                            let tap_id = egui::Id::unique(("karaoke-tap", c.id));
                            let mut tap = ui
                                .ctx()
                                .data_mut(|d| d.get_temp::<usize>(tap_id))
                                .unwrap_or(0);
                            if let Some(words) =
                                c.extra.get("karaoke").and_then(|k| k["words"].as_array())
                            {
                                let len = words.len();
                                ui.horizontal(|ui| {
                                    ui.label(format!("打點 {}/{}", (tap + 1).min(len), len));
                                    if ui.button("從第一字打點").clicked() {
                                        tap = 0;
                                        self.stop_playback();
                                        self.frame = c.start;
                                        self.start_playback();
                                        self.audition_end = Some(c.start + c.duration);
                                    }
                                    if ui
                                        .add_enabled(
                                            tap < len
                                                && self.frame >= c.start
                                                && self.frame < c.start + c.duration,
                                            egui::Button::new("以播放頭標記下一字"),
                                        )
                                        .clicked()
                                    {
                                        match reelume_native::karaoke::tap(&mut c, tap, self.frame)
                                        {
                                            Ok(()) => {
                                                tap += 1;
                                                changed = true;
                                                keep_playback = true
                                            }
                                            Err(e) => self.fail(e),
                                        }
                                    }
                                });
                            }
                            ui.ctx().data_mut(|d| d.insert_temp(tap_id, tap));

                            if ui.button("建立平均逐字時間（手動起點）").clicked() {
                                match reelume_native::karaoke::manual(&mut c) {
                                    Ok(()) => changed = true,
                                    Err(e) => self.fail(e),
                                }
                            }
                            let value = editing::text(&c, "text", &c.name).to_string();
                            if let Some(k) =
                                c.extra.get_mut("karaoke").and_then(|v| v.as_object_mut())
                            {
                                let mut enabled =
                                    k.get("enabled").and_then(|v| v.as_bool()).unwrap_or(false);
                                if ui.checkbox(&mut enabled, "啟用逐字高亮").changed() {
                                    k.insert("enabled".into(), json!(enabled));
                                    changed = true;
                                }
                                let mut ink = color(
                                    k.get("color").and_then(|v| v.as_str()).unwrap_or("#ffe27a"),
                                    TEXT,
                                );
                                if ui.color_edit_button_srgba(&mut ink).changed() {
                                    k.insert(
                                        "color".into(),
                                        json!(format!(
                                            "#{:02x}{:02x}{:02x}",
                                            ink.r(),
                                            ink.g(),
                                            ink.b()
                                        )),
                                    );
                                    changed = true;
                                }
                                ui.collapsing("逐字校時（秒）", |ui| {
                                    if let Some(words) =
                                        k.get_mut("words").and_then(|v| v.as_array_mut())
                                    {
                                        for w in words {
                                            ui.horizontal(|ui| {
                                                ui.label(w["text"].as_str().unwrap_or(""));
                                                for key in ["start", "end"] {
                                                    let mut seconds = w[key].as_i64().unwrap_or(0)
                                                        as f64
                                                        / self.project.fps as f64;
                                                    if ui
                                                        .add(
                                                            egui::DragValue::new(&mut seconds)
                                                                .speed(
                                                                    1.0 / self.project.fps as f64,
                                                                )
                                                                .range(-86400.0..=86400.0),
                                                        )
                                                        .changed()
                                                    {
                                                        w[key] = json!(
                                                            (seconds * self.project.fps as f64)
                                                                .round()
                                                                as i64
                                                        );
                                                        changed = true;
                                                    }
                                                }
                                            });
                                        }
                                    }
                                });
                                if k.get("words").is_some_and(|words| {
                                    !reelume_native::karaoke::valid(words, &value)
                                }) {
                                    theme::text(
                                        ui,
                                        "逐字時間需依序排列且結束晚於開始；內容須與字幕一致。",
                                        10.0,
                                        MUTED,
                                    );
                                }
                            }
                            });
                        }
                        if tab == "captions" { self.caption_library(ui); }
                        if tab == "basic" {
                        theme::section(ui, "時間與位置");
                        ui.horizontal(|ui| {
                            ui.label("開始");
                            let mut seconds = c.start as f64 / self.project.fps as f64;
                            if ui
                                .add(
                                    egui::DragValue::new(&mut seconds)
                                        .range(0.0..=86400.0)
                                        .speed(0.1)
                                        .suffix(" s"),
                                )
                                .changed()
                            {
                                c.start = (seconds * self.project.fps as f64).round() as u64;
                                changed = true;
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.label("長度");
                            let mut seconds = c.duration as f64 / self.project.fps as f64;
                            if ui
                                .add(
                                    egui::DragValue::new(&mut seconds)
                                        .range(1.0 / self.project.fps as f64..=86400.0)
                                        .speed(0.1)
                                        .suffix(" s"),
                                )
                                .changed()
                            {
                                c.duration = (seconds * self.project.fps as f64).round() as u64;
                                changed = true;
                            }
                        });
                        ui.label("所在軌道");
                        egui::ComboBox::from_id_salt("clip-track")
                            .selected_text(
                                self.project
                                    .tracks
                                    .iter()
                                    .find(|t| t.id == c.track_id)
                                    .map(|t| t.name.as_str())
                                    .unwrap_or("軌道"),
                            )
                            .show_ui(ui, |ui| {
                                let kind = match c.kind.as_str() {
                                    "audio" => "audio",
                                    "text" => "text",
                                    "effect" => "effect",
                                    _ => "video",
                                };
                                for t in self
                                    .project
                                    .tracks
                                    .iter()
                                    .filter(|t| !t.locked && t.kind == kind)
                                {
                                    changed |= ui
                                        .selectable_value(&mut c.track_id, t.id.clone(), &t.name)
                                        .changed();
                                }
                            });
                        }
                        if c.kind != "audio" {
                            if tab == "basic" {
                            if c.extra.get("logo").and_then(|v| v.as_bool()) == Some(true) {
                                if let Some(m) =
                                    self.media().iter().find(|m| Some(m.id) == c.media_id)
                                {
                                    changed |= crate::logo_ui::controls(
                                        ui,
                                        &self.project,
                                        m,
                                        &mut c.extra,
                                    );
                                }
                            }
                            theme::section(ui, "變形");
                            if ui.button("重設變形").clicked() {
                                for (key, value) in [
                                    ("x", 0.0),
                                    ("y", 0.0),
                                    ("scale", 1.0),
                                    ("rotation", 0.0),
                                    ("opacity", 1.0),
                                    ("crop", 0.0),
                                ] {
                                    c.extra.insert(key.into(), json!(value));
                                }
                                for key in ["flipX", "flipY"] {
                                    c.extra.insert(key.into(), json!(false));
                                }
                                c.extra.insert("keyframes".into(), json!([]));
                                changed = true;
                            }
                            changed |= property(ui, &mut c, "x", "位置 X", -2.0..=2.0, 0.0);
                            changed |= property(ui, &mut c, "y", "位置 Y", -2.0..=2.0, 0.0);
                            changed |= property(ui, &mut c, "scale", "縮放", 0.05..=4.0, 1.0);
                            changed |= property(ui, &mut c, "opacity", "不透明度", 0.0..=1.0, 1.0);
                            changed |=
                                property(ui, &mut c, "rotation", "旋轉", -180.0..=180.0, 0.0);
                            changed |= property(ui, &mut c, "crop", "裁切", 0.0..=0.45, 0.0);
                            for (key, label) in [("flipX", "水平翻轉"), ("flipY", "垂直翻轉")]
                            {
                                let mut value =
                                    c.extra.get(key).and_then(|v| v.as_bool()).unwrap_or(false);
                                if ui.checkbox(&mut value, label).changed() {
                                    c.extra.insert(key.into(), json!(value));
                                    changed = true;
                                }
                            }
                            let mut cover = editing::text(&c, "fit", "contain") == "cover";
                            if ui.checkbox(&mut cover, "填滿畫面").changed() {
                                c.extra.insert(
                                    "fit".into(),
                                    json!(if cover { "cover" } else { "contain" }),
                                );
                                changed = true;
                            }
                            }
                            if tab == "motion" {
                            egui::CollapsingHeader::new("動畫與關鍵影格").id_salt(("animation-controls",c.id)).default_open(true).show(ui,|ui|{
                            let relative = self.frame.saturating_sub(c.start).min(c.duration);
                            ui.label(format!("片段內第 {relative} 格"));
                            ui.horizontal(|ui| {
                                if ui.button("新增／更新").clicked() {
                                    let pose = editing::transform_at(&c, relative);
                                    editing::upsert_keyframe(&mut c, relative, pose);
                                    changed = true;
                                }
                                if ui.button("移除這格").clicked() {
                                    if let Some(keys) =
                                        c.extra.get_mut("keyframes").and_then(|v| v.as_array_mut())
                                    {
                                        keys.retain(|k| k["frame"].as_u64() != Some(relative));
                                        changed = true;
                                    }
                                }
                            });
                            if let Some(keys) =
                                c.extra.get_mut("keyframes").and_then(|v| v.as_array_mut())
                            {
                                if let Some(k) = keys
                                    .iter_mut()
                                    .find(|k| k["frame"].as_u64() == Some(relative))
                                {
                                    let mut easing =
                                        k["easing"].as_str().unwrap_or("linear").to_string();
                                    egui::ComboBox::from_id_salt("key-easing")
                                        .selected_text(&easing)
                                        .show_ui(ui, |ui| {
                                            for (id, label) in [
                                                ("linear", "線性"),
                                                ("ease-in", "緩入"),
                                                ("ease-out", "緩出"),
                                                ("ease-in-out", "緩入緩出"),
                                            ] {
                                                if ui
                                                    .selectable_value(
                                                        &mut easing,
                                                        id.to_string(),
                                                        label,
                                                    )
                                                    .changed()
                                                {
                                                    changed = true;
                                                    k["easing"] = json!(id);
                                                    if let Some(obj) = k.as_object_mut() {
                                                        obj.remove("easingRange");
                                                    }
                                                }
                                            }
                                        });
                                }
                                let points: Vec<_> =
                                    keys.iter().filter_map(|k| k["frame"].as_u64()).collect();
                                ui.horizontal_wrapped(|ui| {
                                    for f in points {
                                        if ui.small_button(format!("◇ {f}")).clicked() {
                                            self.frame = c.start + f;
                                            self.stop_playback();
                                        }
                                    }
                                });
                            }
                            });
                            }
                            if tab == "color" {
                            if c.kind == "video" || c.kind == "image" {
                                ui.collapsing("色度去背", |ui| {
                                    let mut enabled = c
                                        .extra
                                        .get("chroma")
                                        .and_then(|v| v.as_bool())
                                        .unwrap_or(false);
                                    if ui.checkbox(&mut enabled, "啟用去背").changed() {
                                        c.extra.insert("chroma".into(), json!(enabled));
                                        changed = true;
                                    }
                                    let mut ink = color(
                                        editing::text(&c, "chromaColor", "#00ff00"),
                                        Color32::GREEN,
                                    );
                                    if ui.color_edit_button_srgba(&mut ink).changed() {
                                        c.extra.insert(
                                            "chromaColor".into(),
                                            json!(format!(
                                                "#{:02x}{:02x}{:02x}",
                                                ink.r(),
                                                ink.g(),
                                                ink.b()
                                            )),
                                        );
                                        changed = true;
                                    }
                                    changed |= property(
                                        ui,
                                        &mut c,
                                        "chromaSimilarity",
                                        "相似度",
                                        0.01..=0.5,
                                        0.15,
                                    );
                                });
                            }
                            egui::CollapsingHeader::new("調色").id_salt(("color-controls",c.id)).default_open(true).show(ui,|ui|{
                            if ui.button("重設調色").clicked() {
                                for (key, value) in [
                                    ("brightness", 0.0),
                                    ("contrast", 1.0),
                                    ("saturation", 1.0),
                                    ("blur", 0.0),
                                ] {
                                    c.extra.insert(key.into(), json!(value));
                                }
                                c.extra.insert("chroma".into(), json!(false));
                                changed = true;
                            }
                            for (key, label, min, max, default) in [
                                ("brightness", "亮度", -1.0, 1.0, 0.0),
                                ("contrast", "對比", 0.1, 3.0, 1.0),
                                ("saturation", "飽和度", 0.0, 3.0, 1.0),
                                ("blur", "模糊", 0.0, 20.0, 0.0),
                            ] {
                                changed |= property(ui, &mut c, key, label, min..=max, default);
                            }
                            });
                            }
                            if tab == "motion" {
                            theme::section(ui, "淡入淡出");
                            for (key, label) in [("fadeIn", "淡入"), ("fadeOut", "淡出")] {
                                let mut seconds =
                                    editing::number(&c, key, 0.0) / self.project.fps as f64;
                                if ui
                                    .add(
                                        egui::Slider::new(
                                            &mut seconds,
                                            0.0..=c.duration as f64 / self.project.fps as f64,
                                        )
                                        .text(label)
                                        .suffix(" s"),
                                    )
                                    .changed()
                                {
                                    c.extra.insert(
                                        key.into(),
                                        json!((seconds * self.project.fps as f64).round() as u64),
                                    );
                                    changed = true;
                                }
                            }
                        }
                        }
                        if tab == "basic" && (c.kind == "audio" || c.kind == "video") {
                            theme::section(ui, "播放速度");
                            changed |= ui
                                .add(egui::Slider::new(&mut c.speed, 0.25..=4.0).text("倍速"))
                                .changed();
                        }
                        if tab == "audio" {
                            theme::section(ui, "音訊");
                            ui.menu_button("加入節拍標記", |ui| {
                                for (spacing, label) in [
                                    (1, "所有候選拍點"),
                                    (2, "每 2 個候選拍點"),
                                    (4, "每 4 個候選拍點"),
                                ] {
                                    if ui
                                        .add_enabled(!self.busy, egui::Button::new(label))
                                        .clicked()
                                    {
                                        self.add_beats(c.clone(), spacing);
                                        ui.close();
                                    }
                                }
                            });
                            if ui.small_button("清除此片段節拍").clicked() {
                                let id = c.id.to_string();
                                self.edit(|p| {
                                    if let Some(markers) =
                                        p.extra.get_mut("markers").and_then(|v| v.as_array_mut())
                                    {
                                        markers.retain(|m| m["sourceClipId"] != id);
                                    }
                                    Ok(())
                                });
                            }

                            let target_id = ui.scope_id().with("loudness-target");
                            let mut target = ui
                                .ctx()
                                .data_mut(|d| d.get_temp::<f64>(target_id))
                                .unwrap_or(-16.0);
                            ui.add(egui::Slider::new(&mut target, -30.0..=-9.0).text("目標 LUFS"));
                            ui.ctx().data_mut(|d| d.insert_temp(target_id, target));
                            if ui
                                .add_enabled(!self.busy, egui::Button::new("分析並標準化響度"))
                                .clicked()
                            {
                                self.measure_loudness(c.clone(), target);
                            }
                            if let Some(value) = c.extra.get("loudness") {
                                ui.label(format!(
                                    "響度增益 {:.1} dB",
                                    value["gainDb"].as_f64().unwrap_or(0.0)
                                ));
                                ui.label(format!(
                                    "輸入 {:.1} LUFS · 真峰值 {:.1} dBTP",
                                    value["inputLufs"].as_f64().unwrap_or(0.0),
                                    value["truePeakDb"].as_f64().unwrap_or(0.0)
                                ));
                                if value["peakLimited"].as_bool() == Some(true) {
                                    ui.label("已限制增益以避免峰值失真");
                                }
                                if ui.button("移除響度校正").clicked() {
                                    c.extra.remove("loudness");
                                    changed = true;
                                }
                            }

                            changed |= ui
                                .add(egui::Slider::new(&mut c.volume, 0.0..=2.0).text("音量"))
                                .changed();
                        }
                        if tab == "audio" {
                            for (key, label) in
                                [("audioFadeIn", "聲音淡入"), ("audioFadeOut", "聲音淡出")]
                            {
                                let mut seconds =
                                    editing::number(&c, key, 0.0) / self.project.fps as f64;
                                if ui
                                    .add(
                                        egui::Slider::new(
                                            &mut seconds,
                                            0.0..=c.duration as f64 / self.project.fps as f64,
                                        )
                                        .text(label)
                                        .suffix(" s"),
                                    )
                                    .changed()
                                {
                                    c.extra.insert(
                                        key.into(),
                                        json!((seconds * self.project.fps as f64).round() as u64),
                                    );
                                    changed = true;
                                }
                            }
                            let mut denoise = c
                                .extra
                                .get("denoise")
                                .and_then(|v| v.as_bool())
                                .unwrap_or(false);
                            if ui.checkbox(&mut denoise, "降低背景噪音").changed() {
                                c.extra.insert("denoise".into(), json!(denoise));
                                changed = true;
                            }
                        }
                        ui.separator();
                        if ui.button("分割片段").clicked() {
                            let id = c.id;
                            let at = self.frame;
                            self.edit(|p| p.split(id, at).map(|_| ()));
                        }
                        if c.kind == "video" {
                            let valid = c
                                .media_id
                                .and_then(|id| {
                                    self.workspace
                                        .as_ref()
                                        .and_then(|w| w.media.iter().find(|m| m.id == id))
                                })
                                .is_some_and(|m| m.has_audio && m.path.is_file());
                            if ui
                                .add_enabled(valid, egui::Button::new("分離音訊"))
                                .clicked()
                            {
                                let id = c.id;
                                self.edit(|p| p.detach_audio(id).map(|_| ()));
                            }
                        }
                    });
                    if changed {
                        let value = c.clone();
                        let media = self.media();
                        let frame = self.frame;
                        if keep_playback {
                            self.edit_live_text(|p| editing::patch_clip(p, value, &media, frame));
                        } else {
                            self.edit(|p| editing::patch_clip(p, value, &media, frame));
                        }
                        if !self.error {
                            if let Some(w) = &mut self.workspace {
                                let mut prefs = w.preferences.clone();
                                if c.kind == "text" {
                                    for &key in editing::TEXT_STYLE_KEYS {
                                        if c.extra.get(key) != original.extra.get(key) {
                                            if let Some(value) = c.extra.get(key) {
                                                prefs.text_style.insert(key.into(), value.clone());
                                            }
                                        }
                                    }
                                }
                                if c.extra
                                    .get("logo")
                                    .and_then(|v| v.as_bool())
                                    .unwrap_or(false)
                                {
                                    for key in ["x", "y", "scale"] {
                                        if let Some(v) = c.extra.get(key) {
                                            prefs.logo_style.insert(key.into(), v.clone());
                                        }
                                    }
                                }
                                if let Err(e) = w.save_preferences(prefs) {
                                    self.fail(e)
                                }
                            }
                        }
                    }
                    if locked {
                        theme::text(ui, "請先解鎖此軌道", 11.0, MUTED);
                    }
                } else {
                    ui.label(egui::RichText::new(&self.project.name).font(bold(14.0)));
                    theme::section(ui, "畫布比例");
                    for row in [
                        [
                            ("16:9", 1920, 1080),
                            ("9:16", 1080, 1920),
                            ("1:1", 1080, 1080),
                        ],
                        [
                            ("4:3", 1440, 1080),
                            ("4:5", 1080, 1350),
                            ("21:9", 2520, 1080),
                        ],
                    ] {
                        ui.horizontal(|ui| {
                            for (label, w, h) in row {
                                if ui
                                    .add_sized(
                                        [60.0, 32.0],
                                        egui::Button::new(label).selected(
                                            self.project.width == w && self.project.height == h,
                                        ),
                                    )
                                    .clicked()
                                {
                                    self.edit(|p| {
                                        p.width = w;
                                        p.height = h;
                                        Ok(())
                                    })
                                }
                            }
                        });
                    }
                    ui.add_space(20.0);
                    ui.horizontal(|ui| {
                        ui.label("影格率");
                        let mut fps = self.project.fps;
                        ui.add_enabled_ui(self.project.clips.is_empty(), |ui| {
                            egui::ComboBox::from_id_salt("fps")
                                .selected_text(format!("{fps} fps"))
                                .show_ui(ui, |ui| {
                                    for f in [24, 25, 30, 50, 60] {
                                        ui.selectable_value(&mut fps, f, format!("{f} fps"));
                                    }
                                });
                        });
                        if fps != self.project.fps {
                            self.edit(|p| {
                                p.fps = fps;
                                Ok(())
                            });
                        }
                    });
                    theme::text(
                        ui,
                        "影格率在空白專案中設定，避免改變既有剪輯節奏。",
                        10.0,
                        MUTED,
                    );
                    ui.add_space(20.0);
                    let mut ink = color(
                        self.project
                            .extra
                            .get("background")
                            .and_then(|v| v.as_str())
                            .unwrap_or("#101418"),
                        BG,
                    );
                    ui.horizontal(|ui| {
                        ui.label("背景顏色");
                        if ui.color_edit_button_srgba(&mut ink).changed() {
                            self.edit(|p| {
                                p.extra.insert(
                                    "background".into(),
                                    json!(format!(
                                        "#{:02x}{:02x}{:02x}",
                                        ink.r(),
                                        ink.g(),
                                        ink.b()
                                    )),
                                );
                                Ok(())
                            })
                        }
                    });
                    ui.add_space(30.0);
                    ui.separator();
                    ui.collapsing("專案資訊", |ui| {
                        ui.label(format!(
                            "{} 個片段 · {} 條軌道",
                            self.project.clips.len(),
                            self.project.tracks.len()
                        ));
                    });
                    ui.add_space(20.0);
                    egui::Frame::new()
                        .stroke(Stroke::new(1.0, BORDER))
                        .corner_radius(5)
                        .inner_margin(12)
                        .show(ui, |ui| {
                            theme::text(
                                ui,
                                "選取時間軸上的片段，即可調整畫面、文字與音訊。",
                                11.0,
                                MUTED,
                            );
                        });
                }
            });
        });
    }
    fn timeline_ui(&mut self, ui: &mut egui::Ui) {
        ui.allocate_ui(vec2(ui.available_width(), 40.0), |ui| {
            ui.horizontal(|ui| {
                ui.add_space(14.0);
                if self
                    .icons
                    .button(ui, "Scissors", "分割（⌘ B）", self.selected.is_some())
                    .clicked()
                {
                    self.split_selected();
                }
                if self
                    .icons
                    .button(ui, "Copy", "複製片段", self.selected.is_some())
                    .clicked()
                {
                    let ids = self.selected_ids();
                    self.edit(|p| reelume_native::selection::duplicate(p, &ids).map(|_| ()));
                }
                if self
                    .icons
                    .button(ui, "Trash2", "刪除（Delete）", self.selected.is_some())
                    .clicked()
                {
                    self.remove_selected();
                }
                ui.separator();
                theme::Icons::menu_button(
                    ui,
                    self.icons.image("Layers", 18.0, MUTED),
                    "群組／連動",
                    |ui| {
                        for (label, key, enabled) in [
                            ("建立群組", "groupId", true),
                            ("解除群組", "groupId", false),
                            ("音畫連動", "linkId", true),
                            ("解除音畫連動", "linkId", false),
                        ] {
                            if ui.button(label).clicked() {
                                let ids = self.selected_ids();
                                self.edit(|p| {
                                    reelume_native::selection::relation(p, &ids, key, enabled)
                                });
                                ui.close();
                            }
                        }
                        ui.label("Shift／⌘ 點擊可複選片段");
                    },
                );
                if self
                    .icons
                    .toggle_button(ui, "Magnet", "磁吸對齊", true, self.snap)
                    .clicked()
                {
                    self.snap = !self.snap;
                }
                if self.icons.button(ui, "Flag", "新增標記", true).clicked() {
                    let frame = self.frame;
                    self.edit(|p| {
                        let markers = p
                            .extra
                            .entry("markers".into())
                            .or_insert(json!([]))
                            .as_array_mut()
                            .ok_or("標記格式錯誤")?;
                        markers.push(json!({"id":Uuid::new_v4(),"frame":frame,"name":"標記"}));
                        Ok(())
                    });
                }
                ui.add_enabled_ui(self.project.tracks.len() < 32, |ui| {
                    theme::Icons::menu_button(
                        ui,
                        self.icons.image("Plus", 18.0, MUTED),
                        "新增軌道",
                        |ui| {
                            for (kind, name) in [
                                ("video", "影片與圖片"),
                                ("audio", "人聲與音樂"),
                                ("text", "文字與字幕"),
                                ("effect", "特效"),
                            ] {
                                if ui.button(name).clicked() {
                                    self.edit(|p| editing::add_track(p, kind, name).map(|_| ()));
                                    ui.close();
                                }
                            }
                        },
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if self
                        .icons
                        .button(ui, "ZoomIn", "放大時間軸", true)
                        .clicked()
                    {
                        self.zoom = (self.zoom * 1.5).min(200.0)
                    }
                    ui.add(egui::Slider::new(&mut self.zoom, 5.0..=200.0).show_value(false));
                    if self
                        .icons
                        .button(ui, "Focus", "符合選取", !self.selected_ids().is_empty())
                        .clicked()
                    {
                        let ids = self.selected_ids();
                        let clips: Vec<_> = self
                            .project
                            .clips
                            .iter()
                            .filter(|c| ids.contains(&c.id))
                            .collect();
                        if let (Some(start), Some(end)) = (
                            clips.iter().map(|c| c.start).min(),
                            clips.iter().map(|c| c.start + c.duration).max(),
                        ) {
                            self.zoom = ((ui.clip_rect().width() - 180.0).max(100.0)
                                / ((end - start).max(1) as f32 / self.project.fps as f32))
                                .clamp(5.0, 200.0);
                            self.timeline_focus = Some((start, end));
                        }
                    }

                    if self
                        .icons
                        .button(ui, "ZoomOut", "縮小時間軸", true)
                        .clicked()
                    {
                        self.zoom = (self.zoom / 1.5).max(5.0)
                    }
                    if self
                        .icons
                        .button(ui, "ScanLine", "符合整段影片", true)
                        .clicked()
                    {
                        self.zoom = ((ui.available_width() + 500.0)
                            / (self.project.end().max(1) as f32 / self.project.fps as f32 + 5.0))
                            .clamp(5.0, 200.0);
                    }
                });
            });
        });
        ui.separator();
        let height = (ui.available_height() - 24.0).max(80.0);
        let fps = self.project.fps as f32;
        let px = self.zoom / fps;
        let end = self.project.end();
        let width = (end as f32 * px + 600.0).max(ui.available_width() - 165.0);
        let tracks = self.project.tracks.clone();
        let media_by_id: std::collections::HashMap<_, _> =
            self.media().into_iter().map(|m| (m.id, m)).collect();
        let selected: std::collections::HashSet<_> = self.selected_ids().into_iter().collect();
        egui::ScrollArea::both().max_height(height).show(ui, |ui| {
            let total = vec2(width + 165.0, 29.0 + tracks.len() as f32 * 43.0);
            let (r, _) = ui.allocate_exact_size(total, Sense::hover());
            let painter = ui.painter().with_clip_rect(r);
            let origin = r.min + vec2(165.0, 29.0);
            if let Some((start, end)) = self.timeline_focus.take() {
                ui.scroll_to_rect(
                    Rect::from_min_max(
                        pos2(origin.x + start as f32 * px - 165.0, origin.y),
                        pos2(origin.x + end as f32 * px, origin.y + 10.0),
                    ),
                    Some(egui::Align::Min),
                );
            }

            painter.rect_filled(r, 0.0, LOW);
            painter.rect_filled(Rect::from_min_size(r.min, vec2(total.x, 29.0)), 0.0, PANEL);
            painter.text(
                r.min + vec2(13.0, 14.0),
                Align2::LEFT_CENTER,
                "軌道",
                FontId::proportional(9.0),
                MUTED,
            );
            let step = if self.zoom < 15.0 {
                10
            } else if self.zoom < 40.0 {
                5
            } else {
                2
            };
            let first = ((ui.clip_rect().left() - origin.x).max(0.0) / self.zoom) as u64
                / step as u64
                * step as u64;
            let last = ((ui.clip_rect().right() - origin.x).max(0.0) / self.zoom).ceil() as u64
                + step as u64;
            for s in (first..last).step_by(step) {
                let x = origin.x + s as f32 * self.zoom;
                painter.line_segment(
                    [pos2(x, r.top()), pos2(x, r.bottom())],
                    Stroke::new(1.0, BORDER.gamma_multiply(0.45)),
                );
                painter.text(
                    pos2(x + 5.0, r.top() + 15.0),
                    Align2::LEFT_CENTER,
                    format!("{}:{:02}", s / 60, s % 60),
                    FontId::proportional(9.0),
                    MUTED,
                );
            }
            let ruler = Rect::from_min_max(pos2(origin.x, r.top()), pos2(r.right(), origin.y));
            let seek = ui.interact(ruler, ui.scope_id().with("ruler"), Sense::click_and_drag());
            if seek.clicked() || seek.dragged() {
                if let Some(p) = seek.interact_pointer_pos() {
                    self.frame = ((p.x - origin.x) / px).round().max(0.0) as u64;
                    self.stop_playback();
                }
            }
            let background = ui.interact(
                Rect::from_min_max(origin, r.max),
                ui.scope_id().with("marquee"),
                Sense::click_and_drag(),
            );
            if background.drag_started() {
                self.marquee = ui.input(|i| i.pointer.press_origin());
            }
            if background.clicked() {
                self.selection.clear();
                self.selected = None;
            }
            for (i, t) in tracks.iter().enumerate() {
                let y = origin.y + i as f32 * 43.0;
                painter.line_segment(
                    [pos2(r.left(), y), pos2(r.right(), y)],
                    Stroke::new(1.0, BORDER.gamma_multiply(0.6)),
                );
                painter.rect_filled(
                    Rect::from_min_size(pos2(r.left(), y), vec2(165.0, 43.0)),
                    0.0,
                    PANEL,
                );
                painter.rect_filled(
                    Rect::from_min_size(pos2(r.left(), y + 12.0), vec2(3.0, 19.0)),
                    1.5,
                    theme::clip_color(&t.kind).gamma_multiply(0.8),
                );
                ui.interact(
                    Rect::from_min_size(pos2(r.left(), y), vec2(100.0, 43.0)),
                    ui.scope_id().with((&t.id, "settings")),
                    Sense::click(),
                )
                .context_menu(|ui| {
                    let mut name = t.name.clone();
                    if ui.text_edit_singleline(&mut name).changed() {
                        let id = t.id.clone();
                        self.edit(|p| {
                            p.tracks
                                .iter_mut()
                                .find(|t| t.id == id)
                                .ok_or("軌道不存在")?
                                .name = name;
                            Ok(())
                        });
                    }
                    for (label, delta) in [("上移軌道", -1isize), ("下移軌道", 1)] {
                        if ui.button(label).clicked() {
                            let id = t.id.clone();
                            self.edit(|p| {
                                let index = p
                                    .tracks
                                    .iter()
                                    .position(|t| t.id == id)
                                    .ok_or("軌道不存在")?;
                                let to = (index as isize + delta)
                                    .clamp(0, p.tracks.len() as isize - 1)
                                    as usize;
                                p.tracks.swap(index, to);
                                Ok(())
                            });
                            ui.close();
                        }
                    }
                    if ui
                        .add_enabled(
                            !t.locked
                                && !self.project.clips.iter().any(|c| c.track_id == t.id)
                                && self.project.tracks.len() > 1,
                            egui::Button::new("刪除空白軌道"),
                        )
                        .clicked()
                    {
                        let id = t.id.clone();
                        self.edit(|p| {
                            p.tracks.retain(|t| t.id != id);
                            Ok(())
                        });
                        ui.close();
                    }
                });
                self.icons.paint(
                    &painter,
                    if t.kind == "text" {
                        "Type"
                    } else if t.kind == "audio" {
                        "Music2"
                    } else {
                        "Film"
                    },
                    Rect::from_min_size(pos2(r.left() + 12.0, y + 14.0), vec2(13.0, 13.0)),
                    MUTED,
                );
                painter.text(
                    pos2(r.left() + 33.0, y + 22.0),
                    Align2::LEFT_CENTER,
                    &t.name,
                    FontId::proportional(9.0),
                    TEXT,
                );
                for (j, (icon, label)) in [
                    (if t.hidden { "EyeOff" } else { "Eye" }, "顯示／隱藏軌道"),
                    ("Volume2", "靜音軌道"),
                    (
                        if t.locked {
                            "LockKeyhole"
                        } else {
                            "UnlockKeyhole"
                        },
                        "鎖定軌道",
                    ),
                ]
                .into_iter()
                .enumerate()
                {
                    let rect = Rect::from_min_size(
                        pos2(r.left() + 104.0 + j as f32 * 18.0, y + 15.0),
                        vec2(13.0, 13.0),
                    );
                    self.icons.paint(&painter, icon, rect, MUTED);
                    if ui
                        .interact(rect, ui.scope_id().with((&t.id, j)), Sense::click())
                        .on_hover_text(label)
                        .clicked()
                    {
                        let id = t.id.clone();
                        self.edit(|p| {
                            if let Some(t) = p.tracks.iter_mut().find(|t| t.id == id) {
                                match j {
                                    0 => t.hidden = !t.hidden,
                                    1 => t.muted = !t.muted,
                                    _ => t.locked = !t.locked,
                                }
                            }
                            Ok(())
                        });
                    }
                }
                let clips = self
                    .project
                    .clips
                    .iter()
                    .filter(|c| {
                        c.track_id == t.id
                            && ui.is_rect_visible(Rect::from_min_size(
                                pos2(origin.x + c.start as f32 * px, y + 5.0),
                                vec2((c.duration as f32 * px).max(5.0), 32.0),
                            ))
                    })
                    .cloned()
                    .collect::<Vec<_>>();
                for c in clips {
                    let rect = Rect::from_min_size(
                        pos2(origin.x + c.start as f32 * px, y + 5.0),
                        vec2((c.duration as f32 * px).max(5.0), 32.0),
                    );
                    if !ui.is_rect_visible(rect) {
                        continue;
                    }
                    let tint = theme::clip_color(&c.kind);
                    painter.rect_filled(
                        rect,
                        5.0,
                        tint.gamma_multiply(if selected.contains(&c.id) { 0.32 } else { 0.18 }),
                    );
                    painter.rect_stroke(
                        rect,
                        5.0,
                        Stroke::new(
                            if selected.contains(&c.id) { 2.0 } else { 1.0 },
                            if selected.contains(&c.id) {
                                ACCENT
                            } else {
                                tint.gamma_multiply(0.48)
                            },
                        ),
                        egui::StrokeKind::Inside,
                    );
                    if let Some(media) = c
                        .media_id
                        .and_then(|id| media_by_id.get(&id))
                        .filter(|m| m.has_audio)
                    {
                        let key = format!("wave:{}", media.id);
                        if let Some(texture) = self.textures.get(&key) {
                            let from = (c.source_in / media.duration).clamp(0.0, 1.0) as f32;
                            let to = ((c.source_in
                                + c.duration as f64 / self.project.fps as f64 * c.speed)
                                / media.duration)
                                .clamp(0.0, 1.0) as f32;
                            painter.with_clip_rect(rect).image(
                                texture.id(),
                                rect.shrink(2.0),
                                Rect::from_min_max(pos2(from, 0.0), pos2(to, 1.0)),
                                Color32::from_white_alpha(90),
                            );
                        } else {
                            self.request_waveform(media.clone());
                        }
                    }
                    painter.with_clip_rect(rect.shrink(4.0)).text(
                        rect.left_center() + vec2(8.0, 0.0),
                        Align2::LEFT_CENTER,
                        if c.kind == "text" {
                            editing::text(&c, "text", &c.name)
                        } else {
                            &c.name
                        },
                        FontId::proportional(9.0),
                        TEXT,
                    );
                    let response =
                        ui.interact(rect, ui.scope_id().with(c.id), Sense::click_and_drag());
                    if response.clicked() {
                        self.select_clip(
                            c.id,
                            ui.input(|i| i.modifiers.shift || i.modifiers.command),
                        );
                    }
                    if response.drag_started() && !t.locked {
                        if !selected.contains(&c.id) {
                            self.select_clip(c.id, false);
                        }
                        self.drag_origin = Some((
                            c.id,
                            c.start,
                            ui.input(|i| {
                                i.pointer.press_origin().map(|p| p.x).unwrap_or(rect.left())
                            }),
                        ));
                    }
                    if response.drag_stopped() {
                        if let Some((id, start, origin_x)) = self.drag_origin.take() {
                            let delta = ((ui.input(|i| {
                                i.pointer.latest_pos().map(|p| p.x).unwrap_or(origin_x)
                            }) - origin_x)
                                / px)
                                .round() as i64;
                            let mut next = (start as i64 + delta).max(0) as u64;
                            if self.snap && !ui.input(|i| i.modifiers.alt) {
                                let threshold = (8.0 / px).ceil() as u64;
                                for target in std::iter::once(self.frame).chain(
                                    self.project
                                        .clips
                                        .iter()
                                        .filter(|x| x.id != id)
                                        .flat_map(|x| [x.start, x.start + x.duration]),
                                ) {
                                    if next.abs_diff(target) <= threshold {
                                        next = target;
                                        break;
                                    }
                                }
                            }
                            let ids = self.selected_ids();
                            let target = ui.input(|i| i.pointer.latest_pos()).and_then(|pos| {
                                if pos.y < origin.y {
                                    return None;
                                }
                                let row = ((pos.y - origin.y) / 43.0).floor() as usize;
                                tracks.get(row).map(|t| t.id.clone())
                            });
                            self.edit(|p| {
                                reelume_native::selection::move_to(
                                    p,
                                    &ids,
                                    next as i64 - start as i64,
                                    target.as_deref(),
                                )
                            });
                        }
                    }
                    for (left, x) in [(true, rect.left()), (false, rect.right() - 6.0)] {
                        let handle =
                            Rect::from_min_size(pos2(x, rect.top()), vec2(6.0, rect.height()));
                        let drag = ui
                            .interact(handle, ui.scope_id().with((c.id, left)), Sense::drag())
                            .on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
                        if selected.contains(&c.id) {
                            painter.rect_filled(handle.shrink2(vec2(2.0, 5.0)), 1.0, TEXT);
                        }
                        if drag.drag_started() && !t.locked {
                            self.select_clip(c.id, false);
                            self.drag_origin = None;
                            self.trim_origin = Some((
                                c.id,
                                left,
                                ui.input(|i| i.pointer.press_origin().map(|p| p.x).unwrap_or(x)),
                            ));
                        }
                        if drag.drag_stopped() {
                            if let Some((_id, left, origin)) = self.trim_origin.take() {
                                let delta = ((ui.input(|i| {
                                    i.pointer.latest_pos().map(|p| p.x).unwrap_or(origin)
                                }) - origin)
                                    / px)
                                    .round() as i64;
                                let media = self.media();
                                let ids = self.selected_ids();
                                self.edit(|p| {
                                    reelume_native::selection::trim(p, &ids, left, delta, &media)
                                });
                            }
                        }
                    }
                    response.context_menu(|ui| {
                        if ui
                            .add_enabled(!self.busy, egui::Button::new("匯出所選來源區塊…"))
                            .clicked()
                        {
                            let ids = if self.selected_ids().contains(&c.id) {
                                self.selected_ids()
                            } else {
                                vec![c.id]
                            };
                            self.export_selected_clips(ids);
                            ui.close();
                        }
                        if let Some(id) = c.media_id {
                            if ui
                                .add_enabled(!self.busy, egui::Button::new("重新連結來源素材…"))
                                .clicked()
                            {
                                self.relink(id);
                                ui.close();
                            }
                        }
                        if c.kind == "video"
                            && ui
                                .add_enabled(!self.busy, egui::Button::new("擷取播放頭定格畫面"))
                                .clicked()
                        {
                            self.freeze_frame(c.clone());
                            ui.close();
                        }

                        if c.kind == "audio" {
                            if ui
                                .add_enabled(
                                    !self.busy && reelume_native::ai::vocals_available(),
                                    egui::Button::new("分離人聲"),
                                )
                                .clicked()
                            {
                                if let Some(id) = c.media_id {
                                    self.start_vocals(id);
                                }
                                ui.close();
                            }
                        }
                        if c.kind == "video" {
                            if ui
                                .add_enabled(!self.busy && !t.locked, egui::Button::new("AI 剪輯"))
                                .clicked()
                            {
                                self.open_ai_edit(c.clone());
                                ui.close();
                            }
                            let valid = self
                                .workspace
                                .as_ref()
                                .and_then(|w| w.media.iter().find(|m| Some(m.id) == c.media_id))
                                .is_some_and(|m| m.has_audio && m.path.is_file());
                            if ui
                                .add_enabled(valid && !t.locked, egui::Button::new("分離音訊"))
                                .clicked()
                            {
                                self.edit(|p| p.detach_audio(c.id).map(|_| ()));
                                ui.close();
                            }
                            if ui
                                .add_enabled(
                                    !self.busy && valid && reelume_native::ai::vocals_available(),
                                    egui::Button::new("分離人聲"),
                                )
                                .clicked()
                            {
                                if let Some(id) = c.media_id {
                                    self.start_vocals(id);
                                }
                                ui.close();
                            }
                        }
                        if ui
                            .add_enabled(!t.locked, egui::Button::new("刪除片段"))
                            .clicked()
                        {
                            self.edit(|p| p.remove(c.id));
                            ui.close();
                        }
                    });
                }
            }
            if let Some(start) = self.marquee {
                if let Some(end) = ui.input(|i| i.pointer.latest_pos()) {
                    let rect = Rect::from_two_pos(start, end);
                    painter.rect_stroke(
                        rect,
                        0.0,
                        Stroke::new(1.0, TEXT),
                        egui::StrokeKind::Inside,
                    );
                    if background.drag_stopped() {
                        let ids: Vec<_> =
                            self.project
                                .clips
                                .iter()
                                .filter(|c| {
                                    tracks.iter().position(|t| t.id == c.track_id).is_some_and(
                                        |i| {
                                            rect.intersects(Rect::from_min_size(
                                                pos2(
                                                    origin.x + c.start as f32 * px,
                                                    origin.y + i as f32 * 43.0 + 5.0,
                                                ),
                                                vec2((c.duration as f32 * px).max(5.0), 32.0),
                                            ))
                                        },
                                    )
                                })
                                .map(|c| c.id)
                                .collect();
                        if !ui.input(|i| i.modifiers.shift || i.modifiers.command) {
                            self.selection.clear();
                        }
                        self.selection.extend(ids);
                        self.selection.sort();
                        self.selection.dedup();
                        self.selected = self.selection.last().copied();
                        self.marquee = None;
                    }
                }
                if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    self.marquee = None;
                }
            }
            if ui.input(|i| i.pointer.any_released()) {
                if let Some(pos) = ui
                    .input(|i| i.pointer.latest_pos())
                    .filter(|pos| Rect::from_min_max(origin, r.max).contains(*pos))
                {
                    if let Some(id) = egui::DragAndDrop::take_payload::<Uuid>(ui.ctx()) {
                        let row = ((pos.y - origin.y) / 43.0).floor() as usize;
                        if let Some(track) = tracks.get(row) {
                            let start = ((pos.x - origin.x) / px).round().max(0.0) as u64;
                            self.add_media_at(*id, &track.id, start);
                        }
                    }
                }
            }
            if let Some(markers) = self
                .project
                .extra
                .get("markers")
                .and_then(|v| v.as_array())
                .cloned()
            {
                for marker in markers {
                    let Some(id) = marker["id"].as_str().map(String::from) else {
                        continue;
                    };
                    let frame = if let Some(source) = marker["sourceClipId"].as_str() {
                        let Some(c) = self
                            .project
                            .clips
                            .iter()
                            .find(|c| c.id.to_string() == source)
                        else {
                            continue;
                        };
                        let relative = (marker["sourceTime"].as_f64().unwrap_or(0.0) - c.source_in)
                            / c.speed
                            * self.project.fps as f64;
                        if relative < 0.0 || relative >= c.duration as f64 {
                            continue;
                        }
                        c.start + relative.round() as u64
                    } else {
                        marker["frame"].as_u64().unwrap_or(0)
                    };
                    let x = origin.x + frame as f32 * px;
                    let rect = Rect::from_center_size(pos2(x, r.top() + 22.0), vec2(12.0, 14.0));
                    painter.text(
                        rect.center(),
                        Align2::CENTER_CENTER,
                        "⚑",
                        FontId::proportional(15.0),
                        Color32::from_rgb(225, 196, 127),
                    );
                    let response = ui
                        .interact(rect, ui.scope_id().with(&id), Sense::click_and_drag())
                        .on_hover_text(marker["name"].as_str().unwrap_or("標記"));
                    if response.clicked() {
                        self.stop_playback();
                        self.frame = frame;
                        self.selected_marker = Some(id.clone());
                        self.selected = None;
                        self.selection.clear();
                    }
                    if response.double_clicked() {
                        self.edit(|p| {
                            if let Some(markers) =
                                p.extra.get_mut("markers").and_then(|v| v.as_array_mut())
                            {
                                markers.retain(|m| m["id"] != id);
                            }
                            Ok(())
                        });
                    }
                    if response.drag_stopped() {
                        let frame = ((ui
                            .input(|i| i.pointer.latest_pos())
                            .map(|p| p.x)
                            .unwrap_or(x)
                            - origin.x)
                            / px)
                            .round()
                            .max(0.0) as u64;
                        self.edit(|p| {
                            let mut source_time = None;
                            let mut frame = frame.min(86400 * p.fps as u64);
                            if let Some(source) = marker["sourceClipId"].as_str() {
                                if let Some(c) = p.clips.iter().find(|c| c.id.to_string() == source)
                                {
                                    frame = frame.clamp(c.start, c.start + c.duration - 1);
                                    source_time = Some(
                                        c.source_in
                                            + (frame - c.start) as f64 / p.fps as f64 * c.speed,
                                    );
                                }
                            }
                            if let Some(m) = p
                                .extra
                                .get_mut("markers")
                                .and_then(|v| v.as_array_mut())
                                .and_then(|v| v.iter_mut().find(|m| m["id"] == id))
                            {
                                m["frame"] = json!(frame);
                                if let Some(time) = source_time {
                                    m["sourceTime"] = json!(time);
                                }
                            }
                            Ok(())
                        });
                    }
                }
            }
            let x = origin.x + self.frame as f32 * px;
            painter.line_segment(
                [pos2(x, r.top()), pos2(x, r.bottom())],
                Stroke::new(1.5, TEXT),
            );
            painter.circle_filled(pos2(x, r.top() + 4.0), 3.0, TEXT);
        });
        ui.horizontal(|ui| {
            theme::text(
                ui,
                format!(
                    "● 本機剪輯       {} 個片段  ·  {} 條軌道",
                    self.project.clips.len(),
                    self.project.tracks.len()
                ),
                9.0,
                MUTED,
            );
        });
    }
}
fn property(
    ui: &mut egui::Ui,
    c: &mut Clip,
    key: &str,
    label: &str,
    range: std::ops::RangeInclusive<f64>,
    default: f64,
) -> bool {
    let mut value = editing::number(c, key, default);
    ui.label(egui::RichText::new(label).size(11.0));
    let changed = ui
        .add(
            egui::Slider::new(&mut value, range)
                .max_decimals(4)
                .clamping(egui::SliderClamping::Edits),
        )
        .changed();
    if changed {
        c.extra.insert(key.into(), json!(value));
    }
    changed
}
