use crate::app::{Event, Reelume};
use eframe::egui;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
impl Reelume {
    pub fn export_dialog(&mut self, ctx: &egui::Context) {
        if !self.export_open {
            return;
        }
        let mut open = true;
        egui::Window::new(if self.home {
            "匯出佇列"
        } else {
            "匯出影片"
        })
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .default_width(420.0)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            if !self.home {
                ui.heading(&self.project.name);
            }
            if !self.export_warnings.is_empty() {
                ui.collapsing(
                    format!(
                        "{} 筆匯出紀錄無法讀取，其餘工作可正常使用",
                        self.export_warnings.len()
                    ),
                    |ui| {
                        ui.set_max_width(420.0);
                        for warning in &self.export_warnings {
                            ui.label(warning);
                        }
                    },
                );
            }
            if let Some(cancel) = &self.export_cancel {
                if let Some(job) = self.export_jobs.iter().find(|job| job.state == "running") {
                    ui.label(format!("正在匯出「{}」", job.project.name));
                }
                ui.add(egui::ProgressBar::new(self.export_progress as f32).show_percentage());
                ui.label("正在合成影片與音軌，原檔會保留到匯出成功。");
                if cancel.load(Ordering::Relaxed) {
                    ui.label("正在停止處理並保存進度…");
                }
                if ui
                    .add_enabled(
                        !cancel.load(Ordering::Relaxed),
                        egui::Button::new("暫停匯出（保留進度）").min_size(egui::vec2(200.0, 44.0)),
                    )
                    .clicked()
                {
                    cancel.store(true, Ordering::Relaxed);
                }
                if ui
                    .add_enabled(
                        !cancel.load(Ordering::Relaxed),
                        egui::Button::new("取消匯出（移除進度）").min_size(egui::vec2(200.0, 44.0)),
                    )
                    .clicked()
                {
                    self.export_remove_after_stop = self
                        .export_jobs
                        .iter()
                        .find(|j| j.state == "running")
                        .map(|j| j.id);
                    cancel.store(true, Ordering::Relaxed);
                }
            }
            if !self.home {
                if let Some((start, end)) = self.project.work_range() {
                    ui.horizontal_wrapped(|ui| {
                        ui.selectable_value(&mut self.export_work_range, false, "完整影片");
                        ui.selectable_value(
                            &mut self.export_work_range,
                            true,
                            format!(
                                "所選區段 · {:.2} 秒",
                                (end - start) as f64 / self.project.fps as f64
                            ),
                        );
                    });
                }
                ui.horizontal(|ui| {
                    ui.label("解析度");
                    for r in [720, 1080, 2160] {
                        ui.selectable_value(
                            &mut self.export_settings.resolution,
                            r,
                            format!("{r}p"),
                        );
                    }
                });
                ui.checkbox(&mut self.export_settings.high_quality, "高畫質（較大檔案）");
                ui.checkbox(
                    &mut self.export_settings.hardware,
                    "使用 macOS VideoToolbox 編碼",
                );
                if let Ok((width, height)) = reelume_native::render::output_size(
                    &self.project,
                    self.export_settings.resolution,
                ) {
                    ui.label(format!(
                        "{width} × {height} · {} fps · MP4 / H.264 / AAC",
                        self.project.fps
                    ));
                }
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            self.project.end() > 0 && (!self.busy || self.export_cancel.is_some()),
                            egui::Button::new("選擇位置並加入佇列"),
                        )
                        .clicked()
                    {
                        self.start_export();
                    }
                });
            }
            if ui
                .button("關閉視窗")
                .on_hover_text("只關閉視窗，匯出仍會繼續")
                .clicked()
            {
                self.export_open = false;
            }
            if self.export_cancel.is_some() {
                ui.label(if self.home {
                    "關閉視窗後會繼續匯出，可從首頁的匯出佇列查看進度。"
                } else {
                    "關閉此視窗會繼續匯出，可從頂端「匯出進度」重新開啟。"
                });
            }
            ui.separator();
            ui.label(format!("匯出工作（{}）", self.export_jobs.len()));
            if self.export_jobs.is_empty() {
                ui.weak("目前沒有匯出工作");
            }
            egui::ScrollArea::vertical()
                .max_height(230.0)
                .show(ui, |ui| {
                    for job in self.export_jobs.clone() {
                        ui.horizontal_wrapped(|ui| {
                            let state = match job.state.as_str() {
                                "queued" => "排隊中",
                                "running" => "匯出中",
                                "paused" => "已暫停",
                                "failed" => "失敗",
                                _ => "已完成",
                            };
                            let range = job
                                .range
                                .map(|(a, b)| {
                                    format!(
                                        " · {:.2}–{:.2} 秒",
                                        a as f64 / job.project.fps as f64,
                                        b as f64 / job.project.fps as f64
                                    )
                                })
                                .unwrap_or_default();
                            ui.label(format!("{}{range} · {state}", job.project.name));
                            if job.destination.is_file() && job.state == "completed" {
                                if ui.small_button("顯示成品").clicked() {
                                    crate::platform::reveal(&job.destination);
                                }
                                if ui.small_button("另存成品").clicked() {
                                    if let Some(path) = rfd::FileDialog::new()
                                        .set_file_name(
                                            job.destination
                                                .file_name()
                                                .unwrap_or_default()
                                                .to_string_lossy(),
                                        )
                                        .save_file()
                                    {
                                        if path != job.destination {
                                            match std::fs::copy(&job.destination, &path) {
                                                Ok(_) => self.status = "已另存成品".into(),
                                                Err(e) => self.fail(e),
                                            }
                                        }
                                    }
                                }
                            }
                            if job.state != "running" && ui.small_button("移除工作").clicked() {
                                if let Some(w) = &self.workspace {
                                    match job.remove(&w.root) {
                                        Ok(()) => self.export_jobs.retain(|j| j.id != job.id),
                                        Err(e) => self.fail(e),
                                    }
                                }
                            }
                            if ["paused", "failed"].contains(&job.state.as_str())
                                && ui
                                    .add_enabled(!self.busy, egui::Button::new("繼續"))
                                    .clicked()
                            {
                                if let Some(w) = &self.workspace {
                                    let mut next = job.clone();
                                    next.state = "queued".into();
                                    match next.save(&w.root) {
                                        Ok(()) => {
                                            if let Some(j) =
                                                self.export_jobs.iter_mut().find(|j| j.id == job.id)
                                            {
                                                *j = next;
                                            }
                                            self.run_next_export();
                                        }
                                        Err(e) => self.fail(e),
                                    }
                                }
                            }
                        });
                        if let Some(error) = &job.error {
                            ui.small(error);
                        }
                    }
                });
        });
        self.export_open &= open;
    }
    pub(crate) fn pause_export_and_close(&mut self) {
        if self.save() {
            if let Some(cancel) = &self.export_cancel {
                self.close_after_export = true;
                cancel.store(true, Ordering::Relaxed);
            }
        }
    }
    pub(crate) fn close_dialog(&mut self, ctx: &egui::Context) {
        if !self.close_prompt {
            return;
        }
        egui::Window::new("關閉 Reelume")
            .collapsible(false)
            .show(ctx, |ui| {
                if self.close_after_export {
                    ui.label("正在停止匯出並保存進度，完成後會自動關閉…");
                } else if self.export_cancel.is_some() {
                    ui.label("影片正在匯出。可暫停並關閉，下次從匯出佇列繼續。");
                    if ui
                        .add(
                            egui::Button::new("暫停匯出並關閉程式")
                                .min_size(egui::vec2(220.0, 44.0)),
                        )
                        .clicked()
                    {
                        self.pause_export_and_close();
                    }
                } else {
                    ui.label(if self.busy {
                        "素材正在處理，請等候完成再關閉"
                    } else {
                        "尚有未儲存的修改"
                    });
                    if ui
                        .add_enabled(!self.busy, egui::Button::new("儲存並關閉"))
                        .clicked()
                        && self.save()
                    {
                        self.close_prompt = false;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                }
                if !self.close_after_export && ui.button("繼續編輯").clicked() {
                    self.close_prompt = false;
                }
            });
    }
    fn start_export(&mut self) {
        if self.busy && self.export_cancel.is_none() {
            return;
        }
        let media = self.media();
        let range = self.project.work_range().filter(|_| self.export_work_range);
        let (start, end) = range.unwrap_or((0, self.project.end()));
        if let Err(e) =
            reelume_native::render::validate_export_range(&self.project, &media, start, end)
        {
            self.fail(e);
            return;
        }
        let name = self.project.name.replace(['/', ':', '\\'], "-");
        let Some(path) = rfd::FileDialog::new()
            .set_file_name(format!("{name}.mp4"))
            .add_filter("MP4 影片", &["mp4"])
            .save_file()
        else {
            return;
        };
        if self.export_jobs.iter().any(|j| {
            j.destination == path && ["queued", "running", "paused"].contains(&j.state.as_str())
        }) {
            self.fail("此位置已有未完成的匯出工作，請選擇其他檔名");
            return;
        }
        match reelume_native::jobs::Job::new_range(
            self.project.clone(),
            media,
            self.export_settings.clone(),
            path,
            range,
        ) {
            Ok(job) => {
                if let Some(w) = &self.workspace {
                    match job.save(&w.root) {
                        Ok(()) => {
                            self.export_jobs.push(job);
                            self.run_next_export();
                        }
                        Err(e) => self.fail(e),
                    }
                }
            }
            Err(e) => self.fail(e),
        }
    }
    pub fn run_next_export(&mut self) {
        if self.busy || self.close_after_export || self.close_prompt {
            return;
        }
        let Some(index) = self.export_jobs.iter().position(|j| j.state == "queued") else {
            return;
        };
        let Some(w) = &self.workspace else {
            return;
        };
        let root = w.root.clone();
        let mut job = self.export_jobs[index].clone();
        self.export_jobs[index].state = "running".into();
        let rt = self.runtime.clone();
        let tx = self.tx.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        self.export_cancel = Some(cancel.clone());
        self.export_progress = 0.0;
        self.busy = true;
        self.stop_playback();
        std::thread::spawn(move || {
            let result = job.run(&rt, &root, &cancel, |v| {
                let _ = tx.send(Event::ExportProgress(v));
            });
            let _ = tx.send(Event::ExportDone(result));
        });
    }
}
