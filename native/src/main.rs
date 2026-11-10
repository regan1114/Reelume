use eframe::egui;
use reelume_native::{project::Project, storage};
use std::path::PathBuf;
use uuid::Uuid;

struct Reelume {
    media: Vec<storage::MediaRecord>,
    project: Project,
    selected: Option<Uuid>,
    frame: u64,
    undo: Vec<Project>,
    redo: Vec<Project>,
    dirty: bool,
    status: String,
    close_prompt: bool,
    opened: Option<PathBuf>,
}
impl Default for Reelume {
    fn default() -> Self {
        Self {
            media: vec![],
            project: Project::default(),
            selected: None,
            frame: 0,
            undo: vec![],
            redo: vec![],
            dirty: false,
            status: "開啟專案 JSON，或將檔案拖入視窗。此移植版尚未提供影片播放與匯出。".into(),
            close_prompt: false,
            opened: None,
        }
    }
}
impl Reelume {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        cc.egui_ctx.set_visuals(egui::Visuals::dark());
        // The bundled font remains available when launched outside the source directory.
        let mut fonts = egui::FontDefinitions::default();
        fonts.font_data.insert(
            "reelume-cjk".into(),
            egui::FontData::from_static(include_bytes!(
                "../../public/fonts/notosanstc/NotoSansTC[wght].ttf"
            ))
            .into(),
        );
        fonts
            .families
            .entry(egui::FontFamily::Proportional)
            .or_default()
            .insert(0, "reelume-cjk".into());
        cc.egui_ctx.set_fonts(fonts);
        let mut app = Self::default();
        if let Some(path) = std::env::args_os().nth(1) {
            app.open(PathBuf::from(path));
        }
        app
    }
    fn edit(&mut self, op: impl FnOnce(&mut Project) -> Result<(), String>) {
        let before = self.project.clone();
        match op(&mut self.project).and_then(|_| self.project.validate()) {
            Ok(()) => {
                self.undo.push(before);
                if self.undo.len() > 80 {
                    self.undo.remove(0);
                }
                self.redo.clear();
                self.dirty = true;
                self.status = "尚未儲存；請另存副本".into();
            }
            Err(e) => {
                self.project = before;
                self.status = e;
            }
        }
    }
    fn open(&mut self, path: PathBuf) {
        if self.dirty {
            self.status = "請先儲存目前修改，再開啟另一個專案".into();
            return;
        }
        match storage::load(&path) {
            Ok(p) => {
                self.project = p;
                self.media = storage::linked_library(&path).unwrap_or_default();
                self.opened = Some(path);
                self.selected = None;
                self.frame = 0;
                self.undo.clear();
                self.redo.clear();
                self.status = "已載入；修改請另存新檔，保留原專案".into();
            }
            Err(e) => self.status = e,
        }
    }
    fn save_copy(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .set_file_name("Reelume-native.mycut.json")
            .add_filter("Reelume 專案", &["json"])
            .save_file()
        {
            if self.opened.as_ref().is_some_and(|p| {
                p == &path
                    || std::fs::canonicalize(p)
                        .ok()
                        .zip(std::fs::canonicalize(&path).ok())
                        .is_some_and(|(a, b)| a == b)
            }) {
                self.status = "請選擇不同檔名，保留來源專案".into();
                return;
            }
            match storage::save(&path, &self.project) {
                Ok(()) => {
                    self.dirty = false;
                    self.status = format!("已儲存副本：{}", path.display());
                }
                Err(e) => self.status = e,
            }
        }
    }
    fn history(&mut self, redo: bool) {
        let next = if redo {
            self.redo.pop()
        } else {
            self.undo.pop()
        };
        if let Some(next) = next {
            let old = std::mem::replace(&mut self.project, next);
            if redo {
                self.undo.push(old)
            } else {
                self.redo.push(old)
            }
            self.dirty = true;
        }
    }
}
impl eframe::App for Reelume {
    fn ui(&mut self, root: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = root.ctx().clone();
        if ctx.input(|i| i.viewport().close_requested()) && self.dirty {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.close_prompt = true;
        }
        let dropped = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .collect::<Vec<_>>()
        });
        if let Some(path) = dropped.first() {
            self.open(path.clone());
        }
        egui::Panel::top("toolbar")
            .exact_size(64.0)
            .show(root, |ui| {
                ui.horizontal(|ui| {
                    ui.heading("Reelume Native");
                    ui.label("移植開發版");
                    if ui.button("開啟專案").clicked() {
                        if let Some(p) = rfd::FileDialog::new()
                            .add_filter("Reelume 專案", &["json"])
                            .pick_file()
                        {
                            self.open(p)
                        }
                    }
                    if ui.button("另存副本").clicked() {
                        self.save_copy()
                    }
                    if ui
                        .add_enabled(!self.undo.is_empty(), egui::Button::new("復原"))
                        .clicked()
                    {
                        self.history(false)
                    }
                    if ui
                        .add_enabled(!self.redo.is_empty(), egui::Button::new("重做"))
                        .clicked()
                    {
                        self.history(true)
                    }
                });
                ui.horizontal(|ui| {
                    ui.label(&self.project.name);
                    ui.label(format!(
                        "{} × {} · {} fps",
                        self.project.width, self.project.height, self.project.fps
                    ));
                    if self.dirty {
                        ui.label("● 未儲存");
                    }
                });
            });
        egui::Panel::bottom("status").show(root, |ui| {
            ui.label(&self.status);
        });
        egui::Panel::right("properties")
            .default_size(260.0)
            .show(root, |ui| {
                ui.heading("片段屬性");
                if let Some(c) = self
                    .selected
                    .and_then(|id| self.project.clips.iter().find(|c| c.id == id))
                    .cloned()
                {
                    ui.label(&c.name);
                    ui.label(format!("類型：{}", c.kind));
                    ui.label(format!("起點：{} 格  長度：{} 格", c.start, c.duration));
                    ui.label(format!("來源：{:.3} 秒  速度：{}×", c.source_in, c.speed));
                    ui.separator();
                    let enabled = !self
                        .project
                        .tracks
                        .iter()
                        .any(|t| t.id == c.track_id && t.locked);
                    ui.add_enabled_ui(enabled, |ui| {
                        if ui.button("在播放頭分割").clicked() {
                            let at = self.frame;
                            self.edit(|p| p.split(c.id, at).map(|_| ()));
                        }
                        if c.kind == "video" {
                            let audio = self.media.iter().any(|m| {
                                Some(m.id) == c.media_id && m.has_audio && m.path.is_file()
                            });
                            if ui
                                .add_enabled(audio, egui::Button::new("分離音訊"))
                                .on_disabled_hover_text("需要原工作區中可讀取且含聲音的影片")
                                .clicked()
                            {
                                self.edit(|p| p.detach_audio(c.id).map(|_| ()));
                            }
                        }
                        if ui.button("刪除片段").clicked() {
                            self.edit(|p| p.remove(c.id));
                        }
                    });
                    if !enabled {
                        ui.label("此軌道已鎖定");
                    }
                } else {
                    ui.label("點選時間軸上的片段");
                }
            });
        egui::CentralPanel::default().show(root, |ui| {
            ui.heading("時間軸");
            let end = self.project.end().max(1);
            ui.add(egui::Slider::new(&mut self.frame, 0..=end).text("播放頭（影格）"));
            let tracks = self.project.tracks.clone();
            egui::ScrollArea::both().show(ui, |ui| {
                for track in tracks {
                    ui.label(format!(
                        "{}{}",
                        if track.locked { "🔒 " } else { "" },
                        track.name
                    ));
                    let (rect, response) = ui.allocate_exact_size(
                        egui::vec2(ui.available_width().max(700.0), 52.0),
                        egui::Sense::click(),
                    );
                    ui.painter()
                        .rect_filled(rect, 5.0, egui::Color32::from_rgb(27, 32, 38));
                    let px = rect.width() / end as f32;
                    for c in self.project.clips.iter().filter(|c| c.track_id == track.id) {
                        let r = egui::Rect::from_min_size(
                            egui::pos2(rect.left() + c.start as f32 * px, rect.top() + 5.0),
                            egui::vec2((c.duration as f32 * px).max(3.0), 42.0),
                        );
                        let color = if self.selected == Some(c.id) {
                            egui::Color32::from_rgb(86, 150, 120)
                        } else {
                            egui::Color32::from_rgb(56, 77, 100)
                        };
                        ui.painter().rect_filled(r, 3.0, color);
                        ui.painter().with_clip_rect(r).text(
                            r.left_center() + egui::vec2(5.0, 0.0),
                            egui::Align2::LEFT_CENTER,
                            &c.name,
                            egui::FontId::proportional(13.0),
                            egui::Color32::WHITE,
                        );
                        if response.clicked()
                            && response
                                .interact_pointer_pos()
                                .is_some_and(|p| r.contains(p))
                        {
                            self.selected = Some(c.id);
                        }
                    }
                    let x = rect.left() + self.frame as f32 * px;
                    ui.painter().line_segment(
                        [egui::pos2(x, rect.top()), egui::pos2(x, rect.bottom())],
                        egui::Stroke::new(2.0, egui::Color32::YELLOW),
                    );
                }
            });
        });
        if self.close_prompt {
            egui::Window::new("尚有未儲存的修改")
                .collapsible(false)
                .resizable(false)
                .show(&ctx, |ui| {
                    ui.label("要保留這次的修改嗎？");
                    if ui.button("另存副本").clicked() {
                        self.save_copy();
                        if !self.dirty {
                            self.close_prompt = false;
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                    }
                    if ui.button("繼續編輯").clicked() {
                        self.close_prompt = false;
                    }
                    if ui.button("捨棄修改並關閉").clicked() {
                        self.dirty = false;
                        self.close_prompt = false;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });
        }
    }
}
fn main() -> eframe::Result {
    eframe::run_native(
        "Reelume Native — 移植開發版",
        eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default().with_inner_size([1280.0, 800.0]),
            ..Default::default()
        },
        Box::new(|cc| Ok(Box::new(Reelume::new(cc)))),
    )
}
