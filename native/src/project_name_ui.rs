use crate::{
    app::Reelume,
    theme::{self, *},
};
use eframe::egui;
use reelume_native::project::{MAX_NAME_LENGTH, Result};
use std::path::PathBuf;
use uuid::Uuid;

enum Target {
    Create(Vec<PathBuf>),
    Rename(Uuid),
}

pub(crate) struct ProjectNameDialog {
    target: Target,
    pub(crate) name: String,
    focus_field: bool,
    error: Option<String>,
}

impl Reelume {
    pub(crate) fn rename_project(
        &mut self,
        id: uuid::Uuid,
        name: &str,
    ) -> reelume_native::project::Result<()> {
        let w = self.workspace.as_ref().ok_or("尚未開啟工作區")?;
        if id == self.project.id {
            // Save the live project, including edits not yet autosaved.
            let mut next = self.project.clone();
            next.name = name.trim().to_owned();
            next.validate()?;
            w.save(&next)?;
            self.edit(|p| {
                *p = next;
                Ok(())
            });
            self.dirty = false;
            self.error = false;
            self.status = "專案名稱已儲存".into();
        } else {
            w.rename(id, name)?;
        }
        Ok(())
    }
    pub(crate) fn name_new_project(&mut self, paths: Vec<PathBuf>) {
        let name = paths
            .first()
            .and_then(|path| path.file_stem())
            .and_then(|stem| stem.to_str())
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(|name| name.chars().take(MAX_NAME_LENGTH).collect())
            .unwrap_or_else(|| "新專案".into());
        self.project_name = Some(ProjectNameDialog {
            target: Target::Create(paths),
            name,
            focus_field: true,
            error: None,
        });
    }

    pub(crate) fn name_existing_project(&mut self, id: Uuid, name: String) {
        self.project_name = Some(ProjectNameDialog {
            target: Target::Rename(id),
            name,
            focus_field: true,
            error: None,
        });
    }

    pub(crate) fn project_name_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.project_name.take() else {
            return;
        };
        let (icon, title, action) = match dialog.target {
            Target::Create(_) => ("FolderPlus", "建立新專案", "建立專案"),
            Target::Rename(_) => ("Pencil", "重新命名專案", "儲存名稱"),
        };
        let modal = theme::dialog("project-name").show(ctx, |ui| {
            ui.set_width(416.0);
            self.icons.dialog_title(ui, icon, title, ACCENT);
            if let Target::Create(paths) = &dialog.target
                && !paths.is_empty()
            {
                theme::text(
                    ui,
                    format!("建立後匯入 {} 個素材", paths.len()),
                    12.0,
                    MUTED,
                );
            }
            ui.add_space(8.0);
            let label = ui.label(egui::RichText::new("專案名稱").font(bold(12.0)));
            let char_count = dialog.name.chars().count();
            let mut field = egui::TextEdit::singleline(&mut dialog.name)
                .hint_text("輸入專案名稱")
                .font(egui::FontId::proportional(16.0))
                .desired_width(ui.available_width())
                .margin(egui::Margin::symmetric(12, 10))
                .min_size(egui::vec2(0.0, 44.0))
                .align(egui::Align2::LEFT_CENTER)
                .show(ui);
            let response = field.response.response.labelled_by(label.id);
            if dialog.focus_field && !ui.is_sizing_pass() {
                response.request_focus();
                field
                    .state
                    .cursor
                    .set_char_range(Some(egui::text::CCursorRange::two(
                        egui::text::CCursor::new(0),
                        egui::text::CCursor::new(char_count),
                    )));
                field.state.store(ui.ctx(), response.id);
                dialog.focus_field = false;
            }
            if response.changed() {
                dialog.error = None;
            }
            let len = dialog.name.trim().chars().count();
            let valid = (1..=MAX_NAME_LENGTH).contains(&len);
            ui.horizontal(|ui| {
                let message = match len {
                    0 => Some("請輸入專案名稱"),
                    len if len > MAX_NAME_LENGTH => Some("專案名稱過長"),
                    _ => dialog.error.as_deref(),
                };
                if let Some(message) = message {
                    ui.colored_label(DANGER, message);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    theme::text(
                        ui,
                        format!("{len} / {MAX_NAME_LENGTH}"),
                        11.0,
                        if valid { MUTED } else { DANGER },
                    );
                });
            });
            let enter = response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let enabled = valid && (!self.busy || matches!(dialog.target, Target::Rename(_)));
            theme::dialog_actions(ui, theme::primary_button(action), enabled) || (enabled && enter)
        });
        if modal.should_close() {
            return;
        }
        if modal.inner {
            match self.submit_project_name(&mut dialog) {
                Ok(()) => return,
                Err(error) => dialog.error = Some(error),
            }
        }
        self.project_name = Some(dialog);
    }

    fn submit_project_name(&mut self, dialog: &mut ProjectNameDialog) -> Result<()> {
        match &mut dialog.target {
            Target::Create(paths) => {
                self.create_project(dialog.name.trim().into())?;
                self.import_files(std::mem::take(paths), false);
            }
            Target::Rename(id) => {
                self.rename_project(*id, &dialog.name)?;
                self.refresh();
            }
        }
        Ok(())
    }
}
