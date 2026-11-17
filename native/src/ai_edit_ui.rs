use crate::app::{Event, Reelume};
use eframe::egui;
use reelume_native::{
    ai_edit::{self, Config, Plan},
    project::Clip,
};
use std::sync::{Arc, atomic::AtomicBool};
pub struct Dialog {
    pub original: Clip,
    pub config: Config,
    pub args: String,
    pub instruction: String,
    pub plan: Option<Plan>,
}
impl Reelume {
    pub fn open_ai_edit(&mut self, clip: Clip) {
        let config = self
            .workspace
            .as_ref()
            .and_then(|w| w.preferences.extra.get("aiEdit"))
            .and_then(|v| serde_json::from_value::<Config>(v.clone()).ok())
            .unwrap_or_default();
        self.ai_edit_dialog = Some(Dialog {
            original: clip,
            args: serde_json::to_string_pretty(&config.args).unwrap(),
            config,
            instruction: String::new(),
            plan: None,
        });
    }
    pub fn ai_edit_ui(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.ai_edit_dialog.take() else {
            return;
        };
        let mut open = true;
        let mut keep = true;
        egui::Window::new("AI 剪輯")
            .open(&mut open)
            .default_width(570.0)
            .show(ctx, |ui| {
                ui.label(&d.original.name);
                ui.label("抽樣畫面會送到您選擇的 AI 工具；先產生草稿，確認後才套用到時間軸。");
                ui.add_enabled_ui(!self.busy, |ui| {
                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut d.config.mode, "cli".into(), "本機 CLI");
                        ui.selectable_value(&mut d.config.mode, "api".into(), "API");
                    });
                    if d.config.mode == "api" {
                        ui.label("Chat Completions 網址");
                        ui.text_edit_singleline(&mut d.config.endpoint);
                        ui.label("模型");
                        ui.text_edit_singleline(&mut d.config.model);
                        ui.label("API 金鑰（只保留於本次視窗）");
                        ui.add(egui::TextEdit::singleline(&mut d.config.api_key).password(true));
                    } else {
                        if let Some(w) = &self.workspace {
                            ui.horizontal_wrapped(|ui| {
                                for (name, path, args) in ai_edit::cli_presets(&w.root) {
                                    if ui
                                        .add_enabled(
                                            path.is_some(),
                                            egui::Button::new(format!(
                                                "{}{}",
                                                name,
                                                if path.is_some() {
                                                    ""
                                                } else {
                                                    "（未找到）"
                                                }
                                            )),
                                        )
                                        .clicked()
                                    {
                                        d.config.executable =
                                            path.unwrap().to_string_lossy().into_owned();
                                        d.config.args = args;
                                        d.args =
                                            serde_json::to_string_pretty(&d.config.args).unwrap();
                                    }
                                }
                            });
                        }
                        ui.label("已登入的 CLI 執行檔完整路徑");
                        ui.horizontal(|ui| {
                            ui.text_edit_singleline(&mut d.config.executable);
                            if ui.button("選擇").clicked() {
                                if let Some(path) = rfd::FileDialog::new().pick_file() {
                                    d.config.executable = path.to_string_lossy().into_owned();
                                }
                            }
                        });
                        ui.label(
                            "參數（JSON 字串陣列，{prompt} 會替換成需求；未指定時使用標準輸入）",
                        );
                        ui.add(egui::TextEdit::multiline(&mut d.args).desired_rows(3));
                    }
                    if ui.button("測試連線").clicked() {
                        match serde_json::from_str::<Vec<String>>(&d.args) {
                            Ok(args) => {
                                d.config.args = args;
                                if let Some(w) = &self.workspace {
                                    let root = w.root.clone();
                                    let config = d.config.clone();
                                    let tx = self.tx.clone();
                                    let cancel = Arc::new(AtomicBool::new(false));
                                    self.ai_cancel = Some(cancel.clone());
                                    self.busy = true;
                                    self.ai_stage = "測試 AI 連線".into();
                                    std::thread::spawn(move || {
                                        let _ = tx.send(Event::AiConnectionDone(
                                            ai_edit::test_connection(&config, &root, cancel),
                                        ));
                                    });
                                }
                            }
                            Err(e) => self.fail(e),
                        }
                    }
                    ui.label("剪輯需求");
                    ui.add(egui::TextEdit::multiline(&mut d.instruction).desired_rows(3));
                    if ui.button("產生剪輯草稿").clicked() {
                        let parsed = serde_json::from_str::<Vec<String>>(&d.args);
                        if d.config.mode == "cli" && parsed.is_err() {
                            self.fail("CLI 參數需為 JSON 字串陣列");
                        } else if let Some(media) = self
                            .media()
                            .into_iter()
                            .find(|m| Some(m.id) == d.original.media_id)
                        {
                            d.config.args = parsed.unwrap_or_default();
                            if let Some(w) = &mut self.workspace {
                                let mut prefs = w.preferences.clone();
                                prefs.extra.insert(
                                    "aiEdit".into(),
                                    serde_json::to_value(&d.config).unwrap(),
                                );
                                match w.save_preferences(prefs) {
                                    Err(e) => self.fail(e),
                                    Ok(()) => {
                                        let root = w.root.clone();
                                        let rt = self.runtime.clone();
                                        let c = d.original.clone();
                                        let config = d.config.clone();
                                        let instruction = d.instruction.clone();
                                        let fps = self.project.fps;
                                        let tx = self.tx.clone();
                                        let cancel = Arc::new(AtomicBool::new(false));
                                        self.ai_cancel = Some(cancel.clone());
                                        self.busy = true;
                                        self.ai_progress = 0.0;
                                        self.ai_stage = "AI 分析抽樣畫面".into();
                                        d.plan = None;
                                        std::thread::spawn(move || {
                                            let result = ai_edit::generate(
                                                &rt,
                                                &root,
                                                &media,
                                                &c,
                                                fps,
                                                &instruction,
                                                &config,
                                                cancel,
                                            );
                                            let _ = tx.send(Event::AiEditDone(c.id, result));
                                        });
                                    }
                                }
                            }
                        } else {
                            self.fail("找不到影片素材");
                        }
                    }
                });
                if let Some(plan) = &d.plan {
                    ui.separator();
                    ui.label("剪輯草稿");
                    egui::ScrollArea::vertical()
                        .max_height(230.0)
                        .show(ui, |ui| {
                            for s in &plan.segments {
                                ui.label(format!("{:.2}–{:.2} 秒 · {}", s.start, s.end, s.reason));
                            }
                        });
                    if ui
                        .add_enabled(!self.busy, egui::Button::new("確認套用剪輯"))
                        .clicked()
                    {
                        if let Some(media) = self
                            .media()
                            .into_iter()
                            .find(|m| Some(m.id) == d.original.media_id)
                        {
                            self.edit(|p| ai_edit::apply(p, &d.original, &media, plan));
                            if !self.error {
                                keep = false;
                            }
                        }
                    }
                }
            });
        if self.busy || open && keep {
            self.ai_edit_dialog = Some(d);
        }
    }
}
