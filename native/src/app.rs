use crate::theme::{self, Icons};
use eframe::egui;
use reelume_native::{
    editing,
    media::Runtime,
    project::{Project, Result},
    storage::MediaRecord,
    workspace::Workspace,
};
use std::{
    path::PathBuf,
    sync::mpsc::{self, Receiver, Sender},
    time::{Duration, Instant},
};
use uuid::Uuid;
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Media,
    Logo,
    Text,
    Captions,
    Atmosphere,
    Filters,
    Transitions,
    Shapes,
}
impl Tab {
    pub fn title(self) -> &'static str {
        match self {
            Self::Media => "素材",
            Self::Logo => "Logo",
            Self::Text => "文字",
            Self::Captions => "字幕",
            Self::Atmosphere => "特效",
            Self::Filters => "濾鏡",
            Self::Transitions => "轉場",
            Self::Shapes => "圖形",
        }
    }
}
pub enum Event {
    AiConnectionDone(Result<()>),
    SelectionExported(Result<Vec<PathBuf>>),
    CacheDone(Result<()>),
    ProxyDone(Result<MediaRecord>),
    BeatsDone(reelume_native::project::Clip, u32, Result<Vec<f64>>),
    LoudnessDone(reelume_native::project::Clip, Result<serde_json::Value>),
    RelinkScan(Uuid, Result<reelume_native::relink::Scan>),
    Relinked(Uuid, Result<MediaRecord>),
    PortableImported(Result<reelume_native::portable::Prepared>),
    PortableExported(Result<PathBuf>),
    AiEditDone(Uuid, Result<reelume_native::ai_edit::Plan>),
    Imported(Uuid, Vec<Result<MediaRecord>>, bool),
    Frame(String, Result<Vec<u8>>),
    AlignmentDone(
        Uuid,
        Result<(Vec<reelume_native::project::Clip>, Vec<serde_json::Value>)>,
    ),
    AiProgress(f64, String),
    CaptionsDone(Uuid, Result<Vec<reelume_native::project::Clip>>),
    VocalsDone(Uuid, Result<MediaRecord>),
    CompositeDone(
        std::sync::Arc<std::sync::atomic::AtomicBool>,
        String,
        Result<Vec<u8>>,
    ),
    AudioPreviewDone(
        std::sync::Arc<std::sync::atomic::AtomicBool>,
        Result<(PathBuf, reelume_native::playback::PreparedAudio)>,
    ),
    PreviewProgress(f64),
    PreviewDone(
        std::sync::Arc<std::sync::atomic::AtomicBool>,
        Result<PathBuf>,
    ),
    ExportProgress(f64),
    ExportDone(Result<PathBuf>),
}
pub struct Reelume {
    pub speech_options: reelume_native::ai::SpeechOptions,
    pub speech_selected_only: bool,
    pub marquee: Option<egui::Pos2>,
    pub caption_batch: Option<crate::caption_batch_ui::Batch>,
    pub caption_export_open: bool,
    pub caption_export_all: bool,
    pub storage_open: bool,
    pub export_jobs: Vec<reelume_native::jobs::Job>,
    pub playback_base: u64,
    pub playback_end: u64,
    pub running_audio_signature: Option<String>,
    pub caption_signature: Option<String>,
    pub ai_edit_dialog: Option<crate::ai_edit_ui::Dialog>,
    pub snapshot_browser: Option<(Uuid, Vec<(PathBuf, Project)>)>,
    pub recording: Option<reelume_native::recording::Recording>,
    pub effects_timed: bool,
    pub effect_selected: String,
    pub effect_group: String,
    pub effects_catalog: Vec<serde_json::Value>,
    pub review_open: bool,
    pub review_batch_ids: Vec<String>,
    pub lyrics_mode: bool,
    pub lyrics_preserve_lines: bool,
    pub lyrics_open: bool,
    pub lyrics_input: String,
    pub caption_pending: Vec<serde_json::Value>,
    pub fonts: Vec<serde_json::Value>,
    pub trim_origin: Option<(Uuid, bool, f32)>,
    pub audio_fade_drag: Option<crate::editor::AudioFadeDrag>,
    pub revision: u64,
    pub composite_target: Option<(u64, u64, Instant)>,
    pub composite_cancel: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    pub ai_cancel: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    pub ai_progress: f64,
    pub ai_stage: String,
    pub caption_review: Option<(Uuid, Vec<reelume_native::project::Clip>)>,
    pub playback: Option<reelume_native::playback::VideoPreview>,
    pub playback_slow: bool,
    pub export_warnings: Vec<String>,
    pub playback_activity: Option<crate::platform::PlaybackActivity>,
    pub timeline_audio: Option<reelume_native::playback::TimelineAudio>,
    pub audio_preview_cancel: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    pub playback_texture: Option<egui::TextureHandle>,
    pub preview_cancel: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    pub preview_progress: f64,
    pub play_requested: bool,
    pub preview_start: Option<u64>,
    pub preview_warmed: Option<(u64, u64)>,
    pub export_open: bool,
    pub export_settings: reelume_native::render::ExportSettings,
    pub export_progress: f64,
    pub export_cancel: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    pub workspace: Option<Workspace>,
    pub project: Project,
    pub home: bool,
    pub projects: Vec<Project>,
    pub trash: bool,
    pub search: String,
    pub tab: Tab,
    pub media_search: String,
    pub filter: String,
    pub(crate) media_to_remove: Option<Uuid>,
    pub(crate) media_notice: Option<(String, Instant)>,
    pub logo_choice: Option<Uuid>,
    pub selected_marker: Option<String>,
    pub timeline_focus: Option<(u64, u64)>,
    pub selected: Option<Uuid>,
    pub selection: Vec<Uuid>,
    pub frame: u64,
    pub undo: Vec<Project>,
    pub redo: Vec<Project>,
    pub dirty: bool,
    pub status: String,
    pub error: bool,
    pub close_prompt: bool,
    pub close_after_export: bool,
    pub export_remove_after_stop: Option<Uuid>,
    pub(crate) project_name: Option<crate::project_name_ui::ProjectNameDialog>,
    pub info: Option<String>,
    pub icons: Icons,
    pub textures: crate::texture_cache::TextureCache,
    pub zoom: f32,
    pub snap: bool,
    pub relink_scan: Option<reelume_native::relink::Scan>,
    pub looping_range: bool,
    pub export_work_range: bool,
    pub audition_end: Option<u64>,
    pub preview_muted: bool,
    pub preview_fullscreen: bool,
    pub playing: bool,
    pub library_width: f32,
    pub inspector_width: f32,
    pub runtime: Runtime,
    pub busy: bool,
    pub pending_frame: bool,
    pub tx: Sender<Event>,
    pub rx: Receiver<Event>,
    pub last_edit: Instant,
    pub drag_origin: Option<(Uuid, u64, f32)>,
    pub failed_frames: std::collections::HashSet<String>,
}
impl Reelume {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        Self::with_workspace(&cc.egui_ctx, Workspace::default_root(), true)
    }
    pub(crate) fn with_workspace(ctx: &egui::Context, root: PathBuf, launch: bool) -> Self {
        theme::install(ctx);
        let (tx, rx) = mpsc::channel();
        let opened = Workspace::open(root);
        let error = opened.as_ref().err().cloned();
        let speech_options = opened
            .as_ref()
            .ok()
            .and_then(|w| w.preferences.extra.get("speechOptions"))
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or_default();
        let panel_width = |key: &str, default: f32| {
            opened
                .as_ref()
                .ok()
                .and_then(|w| w.preferences.extra.get("panelWidths"))
                .and_then(|v| v[key].as_f64())
                .filter(|v| v.is_finite())
                .map(|v| v as f32)
                .unwrap_or(default)
        };
        let library_width = panel_width("library", 272.0).clamp(220.0, 460.0);
        let inspector_width = panel_width("inspector", 270.0).clamp(240.0, 420.0);
        let mut app = Self {
            speech_options,
            speech_selected_only: false,
            marquee: None,
            caption_batch: None,
            caption_export_open: false,
            caption_export_all: false,
            storage_open: false,
            export_jobs: vec![],
            playback_base: 0,
            playback_end: 0,
            running_audio_signature: None,
            caption_signature: None,
            ai_edit_dialog: None,
            snapshot_browser: None,
            recording: None,
            effects_timed: false,
            effect_selected: "nostalgic".into(),
            effect_group: "全部".into(),
            effects_catalog: serde_json::from_slice(include_bytes!("../assets/effects.json"))
                .unwrap(),
            review_open: true,
            review_batch_ids: vec![],
            lyrics_mode: true,
            lyrics_preserve_lines: true,
            lyrics_open: false,
            lyrics_input: String::new(),
            caption_pending: vec![],
            fonts: reelume_native::fonts::list().unwrap_or_else(|_| {
                serde_json::from_slice(include_bytes!("../../resources/fonts/manifest.json"))
                    .unwrap()
            }),
            trim_origin: None,
            audio_fade_drag: None,
            revision: 0,
            composite_target: None,
            composite_cancel: None,
            ai_cancel: None,
            ai_progress: 0.0,
            ai_stage: String::new(),
            caption_review: None,
            playback: None,
            timeline_audio: None,
            audio_preview_cancel: None,
            playback_activity: None,
            playback_slow: false,
            export_warnings: vec![],
            playback_texture: None,
            preview_cancel: None,
            preview_progress: 0.0,
            play_requested: false,
            preview_start: None,
            preview_warmed: None,
            export_open: false,
            export_settings: Default::default(),
            export_progress: 0.0,
            export_cancel: None,
            workspace: opened.ok(),
            project: Project::default(),
            home: true,
            projects: vec![],
            trash: false,
            search: String::new(),
            tab: Tab::Media,
            media_search: String::new(),
            logo_choice: None,
            filter: "all".into(),
            media_to_remove: None,
            media_notice: None,
            selected_marker: None,
            timeline_focus: None,
            selected: None,
            selection: vec![],
            frame: 0,
            undo: vec![],
            redo: vec![],
            dirty: false,
            status: error.clone().unwrap_or_default(),
            error: error.is_some(),
            close_prompt: false,
            close_after_export: false,
            export_remove_after_stop: None,
            project_name: None,
            info: None,
            icons: Icons::new(ctx),
            textures: Default::default(),
            zoom: 55.0,
            snap: true,
            relink_scan: None,
            looping_range: false,
            export_work_range: false,
            audition_end: None,
            preview_muted: false,
            preview_fullscreen: false,
            playing: false,
            library_width,
            inspector_width,
            runtime: Runtime::discover(),
            busy: false,
            pending_frame: false,
            tx,
            rx,
            last_edit: Instant::now(),
            drag_origin: None,
            failed_frames: Default::default(),
        };
        app.refresh();
        if let Some(w) = &app.workspace {
            match reelume_native::jobs::list_with_warnings(&w.root, true) {
                Ok((jobs, warnings)) => {
                    app.export_jobs = jobs;
                    if !warnings.is_empty() {
                        app.info = Some(
                            "部分匯出紀錄無法讀取，其餘工作仍可使用。請到匯出佇列查看詳細資訊。"
                                .into(),
                        );
                    }
                    app.export_warnings = warnings;
                }
                Err(e) => app.fail(e),
            }
        }
        if let Some(path) = std::env::args_os().nth(1).filter(|_| launch) {
            if path == "--demo" {
                app.demo()
            } else {
                app.import_project(PathBuf::from(path))
            }
        }
        if launch && std::env::args_os().nth(1).is_some_and(|a| a == "--demo") {
            let data = image::load_from_memory(include_bytes!("../assets/demo.png"))
                .unwrap()
                .to_rgba8();
            if let Some(id) = app.project.media_ids.first() {
                let key = format!("thumb:{id}");
                let tex = ctx.load_texture(
                    &key,
                    egui::ColorImage::from_rgba_unmultiplied(
                        [data.width() as usize, data.height() as usize],
                        data.as_raw(),
                    ),
                    Default::default(),
                );
                app.textures.insert(key, tex);
                app.frame = 90;
            }
        }
        #[cfg(feature = "ui-smoke")]
        {
            if std::env::var_os("REELUME_SMOKE_BACKGROUND").is_some() {
                app.preview_muted = true;
                app.frame = 0;
                app.start_playback();
                let wake = ctx.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_secs(25));
                    wake.send_viewport_cmd(egui::ViewportCommand::Close);
                    wake.request_repaint();
                });
            }
            if let Ok(tab) = std::env::var("REELUME_SMOKE_TAB") {
                app.tab = match tab.as_str() {
                    "effects" => Tab::Atmosphere,
                    "filters" => Tab::Filters,
                    "captions" => Tab::Captions,
                    "text" => Tab::Text,
                    "transitions" => Tab::Transitions,
                    _ => Tab::Media,
                };
            }
            if let Ok(kind) = std::env::var("REELUME_SMOKE_SELECTED") {
                app.selected = app
                    .project
                    .clips
                    .iter()
                    .find(|c| c.kind == kind)
                    .map(|c| c.id);
            }
        }
        app
    }
    pub fn fail(&mut self, e: impl ToString) {
        self.status = e.to_string();
        self.error = true;
    }
    pub fn refresh(&mut self) {
        if let Some(w) = &self.workspace {
            match w.list(self.trash) {
                Ok(p) => self.projects = p,
                Err(e) => self.fail(e),
            }
        }
    }
    pub fn activate(&mut self, p: Project) {
        self.project_name = None;
        self.media_to_remove = None;
        self.media_notice = None;
        self.relink_scan = None;
        self.export_work_range = false;
        self.audio_fade_drag = None;
        self.fonts = reelume_native::fonts::list().unwrap_or_else(|_| self.fonts.clone());
        self.persist_review();
        self.selection.clear();
        self.stop_playback();
        self.revision += 1;
        self.project = p;
        self.restore_review();
        self.home = false;
        self.selected = None;
        self.frame = 0;
        self.undo.clear();
        self.redo.clear();
        self.dirty = false;
        self.error = false;
        self.playing = false;
        self.status = "已儲存至本機".into();
    }
    pub(crate) fn create_project(&mut self, name: String) -> Result<()> {
        let p = Project {
            name,
            ..Project::default()
        };
        self.workspace.as_ref().ok_or("尚未開啟工作區")?.save(&p)?;
        self.activate(p);
        self.tab = Tab::Media;
        self.media_search.clear();
        self.filter = "all".into();
        Ok(())
    }
    pub fn open_id(&mut self, id: Uuid) {
        if let Some(w) = &self.workspace {
            let recovered = w.recovered_from(id);
            match w.load(id) {
                Ok(p) => {
                    self.activate(p);
                    if let Some(source) = recovered {
                        self.info = Some(format!(
                            "專案主檔無法讀取，已從{source}復原。請確認內容後儲存。"
                        ));
                    }
                }
                Err(e) => self.fail(e),
            }
        }
    }
    pub fn import_project(&mut self, path: PathBuf) {
        if let Some(w) = &mut self.workspace {
            match w.import_project(&path) {
                Ok(p) => self.activate(p),
                Err(e) => self.fail(e),
            }
        }
    }
    pub fn import_package(&mut self) {
        if self.busy {
            return;
        }
        let Some(path) = rfd::FileDialog::new()
            .add_filter("Reelume 專案包", &["mycutpack"])
            .pick_file()
        else {
            return;
        };
        let Some(w) = &self.workspace else {
            return;
        };
        let root = w.root.clone();
        let rt = self.runtime.clone();
        let tx = self.tx.clone();
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.ai_cancel = Some(cancel.clone());
        self.ai_progress = 0.0;
        self.ai_stage = "匯入完整專案包".into();
        self.busy = true;
        std::thread::spawn(move || {
            let result =
                reelume_native::portable::prepare_import(&rt, &root, &path, &cancel, |v| {
                    let _ = tx.send(Event::AiProgress(v, "匯入完整專案包".into()));
                });
            let _ = tx.send(Event::PortableImported(result));
        });
    }
    pub fn export_package(&mut self, p: Project) {
        if self.busy {
            return;
        }
        let Some(path) = rfd::FileDialog::new()
            .set_file_name(format!("{}.mycutpack", p.name))
            .save_file()
        else {
            return;
        };
        let media = self
            .workspace
            .as_ref()
            .map(|w| w.media.clone())
            .unwrap_or_default();
        let tx = self.tx.clone();
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.ai_cancel = Some(cancel.clone());
        self.ai_progress = 0.0;
        self.ai_stage = "打包完整專案".into();
        self.busy = true;
        std::thread::spawn(move || {
            let result = reelume_native::portable::export(&p, &media, &path, &cancel, |v| {
                let _ = tx.send(Event::AiProgress(v, "打包完整專案".into()));
            })
            .map(|_| path);
            let _ = tx.send(Event::PortableExported(result));
        });
    }
    pub fn choose_project(&mut self) {
        if let Some(p) = rfd::FileDialog::new()
            .add_filter("Reelume 專案", &["json"])
            .pick_file()
        {
            self.import_project(p);
        }
    }
    pub fn demo(&mut self) {
        if let Some(w) = &mut self.workspace {
            match w.demo() {
                Ok(p) => self.activate(p),
                Err(e) => self.fail(e),
            }
        }
    }
    pub fn save(&mut self) -> bool {
        if let Some(w) = &mut self.workspace {
            match w
                .save(&self.project)
                .and_then(|_| w.save_preferences(w.preferences.clone()))
            {
                Ok(()) => {
                    self.dirty = false;
                    self.status = "已儲存至本機".into();
                    self.error = false;
                    return true;
                }
                Err(e) => self.fail(e),
            }
        }
        false
    }
    pub fn edit(&mut self, op: impl FnOnce(&mut Project) -> Result<()>) {
        let before = self.project.clone();
        match op(&mut self.project).and_then(|_| self.project.validate()) {
            Ok(()) => {
                if let Some(w) = &mut self.workspace {
                    reelume_native::presets::remember(
                        &before,
                        &self.project,
                        &w.media,
                        &mut w.preferences,
                    );
                }
                self.undo.push(before);
                if self.undo.len() > 80 {
                    self.undo.remove(0);
                }
                self.redo.clear();
                self.changed();
            }
            Err(e) => {
                self.project = before;
                self.fail(e)
            }
        }
    }
    pub fn edit_live_text(&mut self, op: impl FnOnce(&mut Project) -> Result<()>) {
        let audio = self.timeline_audio.take();
        let activity = self.playback_activity.take();
        let audition = self.audition_end;
        let looping = self.looping_range;
        let playing = self.playing;
        self.edit(op);
        self.timeline_audio = audio;
        self.playback_activity = activity;
        self.playing = playing;
        self.audition_end = audition;
        self.looping_range = playing && looping;
        // Live timing edits keep the audio clock and refresh the changed text at the current time.
        self.playback_slow = playing;
    }
    pub(crate) fn leave_editor(&mut self) {
        self.project_name = None;
        self.media_to_remove = None;
        self.audio_fade_drag = None;
        self.stop_playback();
        self.relink_scan = None;
        self.home = true;
        self.refresh();
    }

    pub fn changed(&mut self) {
        self.media_notice = None;
        self.revision += 1;
        self.stop_playback();
        self.dirty = true;
        self.last_edit = Instant::now();
        self.status = "正在儲存…".into();
        self.playing = false;
    }
    pub fn history(&mut self, redo: bool) {
        self.audio_fade_drag = None;
        let next = if redo {
            self.redo.pop()
        } else {
            self.undo.pop()
        };
        if let Some(p) = next {
            let old = std::mem::replace(&mut self.project, p);
            if redo {
                self.undo.push(old)
            } else {
                self.redo.push(old)
            }
            self.changed();
        }
    }
    pub fn media(&self) -> Vec<MediaRecord> {
        let ids: std::collections::HashSet<_> = self
            .project
            .media_ids
            .iter()
            .chain(&self.project.logo_media_ids)
            .copied()
            .chain(self.project.clips.iter().filter_map(|c| c.media_id))
            .collect();
        self.workspace
            .as_ref()
            .map(|w| {
                w.media
                    .iter()
                    .filter(|m| ids.contains(&m.id))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    }
    pub fn add_media_at(&mut self, id: Uuid, track: &str, start: u64) {
        let Some(m) = self.media().into_iter().find(|m| m.id == id) else {
            return;
        };
        if !m.path.is_file() {
            self.fail("找不到來源檔案，請先重新連結素材");
            return;
        }
        let kind = if m.kind == "audio" { "audio" } else { "video" };
        if self
            .project
            .tracks
            .iter()
            .find(|t| t.id == track)
            .is_none_or(|t| t.locked || t.kind != kind)
        {
            self.fail("此軌道無法放置素材");
            return;
        }
        let mut c = editing::new_clip(
            &m.kind,
            track,
            start,
            (m.duration * self.project.fps as f64).round().max(1.0) as u64,
            &m.name,
        );
        c.media_id = Some(id);
        let selected = c.id;
        self.edit(|p| editing::insert_clip(p, c).map(|_| ()));
        if self.project.clips.iter().any(|c| c.id == selected) {
            self.error = false;
            self.selection.clear();
            self.selected = Some(selected);
            self.note_media("已加入時間軸");
        }
    }
    pub fn add_media(&mut self, id: Uuid, logo: bool) {
        let Some(m) = self
            .workspace
            .as_ref()
            .and_then(|w| w.media.iter().find(|m| m.id == id))
            .cloned()
        else {
            return;
        };
        if logo {
            let defaults = self
                .workspace
                .as_ref()
                .map(|w| w.preferences.logo_style.clone())
                .unwrap_or_default();
            let mut added = None;
            self.edit(|p| {
                added = Some(reelume_native::logos::insert(p, &m, &defaults)?);
                Ok(())
            });
            if let Some(id) = added {
                self.selection.clear();
                self.selected = Some(id);
                self.logo_choice = Some(m.id);
            }
            return;
        }
        let kind = if m.kind == "audio" { "audio" } else { "video" };
        let Some(track) = self
            .project
            .tracks
            .iter()
            .find(|t| t.kind == kind && !t.locked)
            .map(|t| t.id.clone())
        else {
            self.fail("請先建立或解鎖適合的軌道");
            return;
        };
        self.add_media_at(id, &track, self.frame);
    }
    pub fn add_text(&mut self, subtitle: bool) {
        let Some(track) = self
            .project
            .tracks
            .iter()
            .find(|t| t.kind == "text" && !t.locked)
            .map(|t| t.id.clone())
        else {
            self.fail("請先解鎖文字軌");
            return;
        };
        let mut c = editing::new_clip(
            "text",
            &track,
            self.frame,
            self.project.fps as u64 * 3,
            if subtitle {
                "新增字幕"
            } else {
                "新增文字"
            },
        );
        c.extra.insert(
            "text".into(),
            serde_json::json!(if subtitle {
                "輸入你的字幕"
            } else {
                "讓故事，自由發生。"
            }),
        );
        c.extra.insert(
            "y".into(),
            serde_json::json!(if subtitle { 0.35 } else { 0.0 }),
        );
        if let Some(w) = &self.workspace {
            c.extra.extend(w.preferences.text_style.clone());
        }
        if subtitle {
            c.extra.insert("captionType".into(), "captions".into());
        }
        let id = c.id;
        self.edit(|p| editing::insert_clip(p, c).map(|_| ()));
        self.selection.clear();
        self.selected = Some(id);
    }
    pub fn export_selected_clips(&mut self, ids: Vec<Uuid>) {
        if self.busy {
            return;
        }
        let clips: Vec<_> = self
            .project
            .clips
            .iter()
            .filter(|c| ids.contains(&c.id))
            .cloned()
            .collect();
        if clips.is_empty()
            || clips
                .iter()
                .any(|c| !["video", "image", "audio"].contains(&c.kind.as_str()))
        {
            self.fail("只能匯出影片、圖片或聲音來源區塊");
            return;
        }
        let destination = if clips.len() == 1 {
            let extension = match clips[0].kind.as_str() {
                "audio" => "wav",
                "image" => "png",
                _ => "mp4",
            };
            rfd::FileDialog::new()
                .set_file_name(format!(
                    "{}.{}",
                    clips[0].name.replace(['/', ':', '\\'], "-"),
                    extension
                ))
                .save_file()
        } else {
            rfd::FileDialog::new().pick_folder()
        };
        let Some(destination) = destination else {
            return;
        };
        let media = self.media();
        let fps = self.project.fps;
        let rt = self.runtime.clone();
        let tx = self.tx.clone();
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.ai_cancel = Some(cancel.clone());
        self.busy = true;
        self.ai_stage = "匯出來源區塊".into();
        self.ai_progress = 0.0;
        std::thread::spawn(move || {
            let result = reelume_native::media_tools::export_selection(
                &rt,
                &clips,
                &media,
                fps,
                &destination,
                &cancel,
                |v| {
                    let _ = tx.send(Event::AiProgress(v, "匯出來源區塊".into()));
                },
            );
            let _ = tx.send(Event::SelectionExported(result));
        });
    }
    pub fn create_proxy(&mut self, m: MediaRecord) {
        if self.busy {
            return;
        }
        let Some(w) = &self.workspace else {
            return;
        };
        let root = w.root.clone();
        let rt = self.runtime.clone();
        let tx = self.tx.clone();
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.ai_cancel = Some(cancel.clone());
        self.busy = true;
        self.ai_progress = 0.0;
        self.ai_stage = "建立 540p 預覽代理檔".into();
        std::thread::spawn(move || {
            let result = reelume_native::media_tools::proxy(&rt, &m, &root, &cancel);
            let _ = tx.send(Event::ProxyDone(result));
        });
    }
    pub fn add_beats(&mut self, c: reelume_native::project::Clip, spacing: u32) {
        if self.busy {
            return;
        }
        let Some(m) = self.media().into_iter().find(|m| Some(m.id) == c.media_id) else {
            return;
        };
        let Some(w) = &self.workspace else {
            return;
        };
        let root = w.root.clone();
        let rt = self.runtime.clone();
        let tx = self.tx.clone();
        let fps = self.project.fps;
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.ai_cancel = Some(cancel.clone());
        self.busy = true;
        self.ai_progress = 0.0;
        self.ai_stage = "分析節拍候選".into();
        std::thread::spawn(move || {
            let result = reelume_native::media_tools::beats(&rt, &m, &c, fps, &root, &cancel);
            let _ = tx.send(Event::BeatsDone(c, spacing, result));
        });
    }
    pub fn relink(&mut self, id: Uuid) {
        if self.busy {
            return;
        }
        if let Some(path) = rfd::FileDialog::new().pick_file() {
            let tx = self.tx.clone();
            let rt = self.runtime.clone();
            self.busy = true;
            std::thread::spawn(move || {
                let _ = tx.send(Event::Relinked(id, rt.probe(&path)));
            });
        }
    }
    pub fn measure_loudness(&mut self, c: reelume_native::project::Clip, target: f64) {
        if self.busy {
            return;
        }
        let Some(m) = self.media().into_iter().find(|m| Some(m.id) == c.media_id) else {
            return;
        };
        let Some(w) = &self.workspace else {
            return;
        };
        let root = w.root.clone();
        let rt = self.runtime.clone();
        let tx = self.tx.clone();
        let fps = self.project.fps;
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.ai_cancel = Some(cancel.clone());
        self.busy = true;
        self.ai_progress = 0.0;
        self.ai_stage = "分析並標準化響度".into();
        std::thread::spawn(move || {
            let result =
                reelume_native::media_tools::loudness(&rt, &m, &c, fps, target, &root, &cancel);
            let _ = tx.send(Event::LoudnessDone(c, result));
        });
    }
    pub fn freeze_frame(&mut self, c: reelume_native::project::Clip) {
        if self.busy {
            return;
        }
        let Some(m) = self.media().into_iter().find(|m| Some(m.id) == c.media_id) else {
            return;
        };
        let Some(w) = &self.workspace else {
            return;
        };
        let time = c.source_in
            + self
                .frame
                .saturating_sub(c.start)
                .min(c.duration.saturating_sub(1)) as f64
                / self.project.fps as f64
                * c.speed;
        let root = w.root.clone();
        let rt = self.runtime.clone();
        let tx = self.tx.clone();
        let project = self.project.id;
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.ai_cancel = Some(cancel.clone());
        self.busy = true;
        self.ai_stage = "擷取定格畫面".into();
        std::thread::spawn(move || {
            let result = reelume_native::media_tools::freeze(&rt, &m, time, &root, &cancel);
            let _ = tx.send(Event::Imported(project, vec![result], false));
        });
    }
    pub fn import_files(&mut self, paths: Vec<PathBuf>, logo: bool) {
        if paths.is_empty() || self.busy {
            return;
        }
        let tx = self.tx.clone();
        let runtime = self.runtime.clone();
        let project = self.project.id;
        self.busy = true;
        std::thread::spawn(move || {
            let results = paths.into_iter().map(|p| runtime.probe(&p)).collect();
            let _ = tx.send(Event::Imported(project, results, logo));
        });
    }
    pub fn choose_media(&mut self, logo: bool) {
        let mut dialog = rfd::FileDialog::new().set_title("選擇要匯入的素材");
        if logo {
            dialog = dialog.add_filter("Logo 圖片", &["png", "jpg", "jpeg", "webp"]);
        }
        if let Some(p) = dialog.pick_files() {
            self.import_files(p, logo)
        }
    }
    pub fn import_srt(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("SRT 字幕", &["srt"])
            .pick_file()
        {
            match std::fs::read_to_string(path)
                .map_err(|e| e.to_string())
                .and_then(|s| {
                    editing::srt_clips(
                        &s,
                        &self.project,
                        &self
                            .workspace
                            .as_ref()
                            .map(|w| w.preferences.text_style.clone())
                            .unwrap_or_default(),
                    )
                }) {
                Ok(clips) => self.edit(|p| {
                    for c in clips {
                        editing::insert_clip(p, c)?;
                    }
                    Ok(())
                }),
                Err(e) => self.fail(e),
            }
        }
    }
    pub fn export_srt(&mut self) {
        self.caption_export_open = true;
    }
    pub fn request_waveform(&mut self, m: MediaRecord) {
        let key = format!("wave:{}", m.id);
        if self.pending_frame
            || self.textures.contains_key(&key)
            || self.failed_frames.contains(&key)
        {
            return;
        }
        self.pending_frame = true;
        let tx = self.tx.clone();
        let rt = self.runtime.clone();
        std::thread::spawn(move || {
            let data = rt.waveform(&m);
            let _ = tx.send(Event::Frame(key, data));
        });
    }
    pub fn request_frame(&mut self, m: MediaRecord, key: String, seconds: f64) {
        if self.pending_frame
            || self.textures.contains_key(&key)
            || self.failed_frames.contains(&key)
        {
            return;
        }
        self.pending_frame = true;
        let tx = self.tx.clone();
        let rt = self.runtime.clone();
        std::thread::spawn(move || {
            let data = rt.frame(&m, seconds, 960, 540);
            let _ = tx.send(Event::Frame(key, data));
        });
    }
    fn load_texture(&mut self, ctx: &egui::Context, key: String, result: Result<Vec<u8>>) {
        match result.and_then(|data| image::load_from_memory(&data).map_err(|e| e.to_string())) {
            Ok(img) => {
                let rgba = img.to_rgba8();
                let tex = ctx.load_texture(
                    &key,
                    egui::ColorImage::from_rgba_unmultiplied(
                        [rgba.width() as usize, rgba.height() as usize],
                        rgba.as_raw(),
                    ),
                    Default::default(),
                );
                self.textures.insert(key, tex);
            }
            Err(e) => {
                self.failed_frames.insert(key);
                self.fail(e)
            }
        }
    }
    pub(crate) fn poll(&mut self, ctx: &egui::Context) {
        while let Ok(event) = self.rx.try_recv() {
            match event {
                Event::SelectionExported(result) => {
                    self.busy = false;
                    self.ai_cancel = None;
                    match result {
                        Ok(paths) => {
                            self.info = Some(format!(
                                "來源區塊匯出完成：\n{}",
                                paths
                                    .iter()
                                    .map(|p| p.display().to_string())
                                    .collect::<Vec<_>>()
                                    .join("\n")
                            ))
                        }
                        Err(e) => self.fail(e),
                    }
                }

                Event::CacheDone(result) => {
                    self.busy = false;
                    self.ai_cancel = None;
                    self.textures.clear();
                    self.failed_frames.clear();
                    self.revision += 1;
                    match result {
                        Ok(()) => self.status = "已清除預覽與處理快取".into(),
                        Err(e) => self.fail(e),
                    }
                }

                Event::ProxyDone(result) => {
                    self.busy = false;
                    self.ai_cancel = None;
                    match result {
                        Ok(m) => {
                            if let Some(w) = &mut self.workspace {
                                match w.register_media(m) {
                                    Ok(()) => {
                                        self.revision += 1;
                                        self.stop_playback();
                                        self.status = "代理檔已建立，匯出仍使用原始影片".into();
                                    }
                                    Err(e) => self.fail(e),
                                }
                            }
                        }
                        Err(e) => self.fail(e),
                    }
                }
                Event::BeatsDone(original, spacing, result) => {
                    self.busy = false;
                    self.ai_cancel = None;
                    match result{Ok(times)=>self.edit(|p|{
                    let c=p.clips.iter().find(|c|c.id==original.id).ok_or("片段已移除")?;
                    if c.media_id!=original.media_id{return Err("片段來源已變更".into());}
                    if p.tracks.iter().any(|t|t.id==c.track_id&&t.locked){return Err("請先解鎖軌道".into());}
                    let mut additions=vec![];
                    for time in times.into_iter().step_by(spacing as usize){let relative=((time-c.source_in)/c.speed*p.fps as f64).round();if relative<0.0||relative>=c.duration as f64{continue;}
                        additions.push(serde_json::json!({"id":Uuid::new_v4(),"frame":c.start+relative as u64,"name":"節拍","sourceClipId":c.id,"sourceTime":time}));}
                    let markers=p.extra.entry("markers".into()).or_insert(serde_json::json!([])).as_array_mut().ok_or("標記格式錯誤")?;
                    additions.retain(|a|!markers.iter().any(|m|m["sourceClipId"]==a["sourceClipId"]&&m["sourceTime"]==a["sourceTime"]));
                    if markers.len()+additions.len()>1000{return Err("標記超過 1000 個，請降低密度".into());}markers.extend(additions);Ok(())
                }),Err(e)=>self.fail(e)}
                }

                Event::LoudnessDone(original, result) => {
                    self.busy = false;
                    self.ai_cancel = None;
                    match result {
                        Ok(value) => self.edit(|p| {
                            let c = p
                                .clips
                                .iter_mut()
                                .find(|c| c.id == original.id)
                                .ok_or("片段已移除")?;
                            if serde_json::to_value(&*c).unwrap()
                                != serde_json::to_value(&original).unwrap()
                            {
                                return Err("分析期間片段已變更，請重新分析".into());
                            }
                            if p.tracks.iter().any(|t| t.id == c.track_id && t.locked) {
                                return Err("請先解鎖軌道".into());
                            }
                            c.extra.insert("loudness".into(), value);
                            Ok(())
                        }),
                        Err(e) => self.fail(e),
                    }
                }
                Event::RelinkScan(id, result) => {
                    self.busy = false;
                    if !self.home && self.project.id == id {
                        match result {
                            Ok(scan) => {
                                self.error = false;
                                self.status =
                                    format!("搜尋完成，共 {} 筆遺失素材可核對", scan.items.len());
                                self.relink_scan = Some(scan);
                            }
                            Err(e) => self.fail(e),
                        }
                    }
                }
                Event::Relinked(id, result) => {
                    self.busy = false;
                    match result {
                        Ok(mut m) => {
                            if let Some(w) = &mut self.workspace {
                                if let Some(old) = w.media.iter().find(|m| m.id == id) {
                                    if old.kind != m.kind || old.has_audio && !m.has_audio {
                                        self.fail("替代素材的類型或音軌與原素材不相容");
                                        continue;
                                    }
                                    m.id = id;
                                    m.name = old.name.clone();
                                }
                                match w.register_media(m) {
                                    Ok(()) => {
                                        self.textures.clear();
                                        self.failed_frames.clear();
                                        self.error = false;
                                        self.changed();
                                        self.note_media("已重新連結素材");
                                    }
                                    Err(e) => self.fail(e),
                                }
                            }
                        }
                        Err(e) => self.fail(e),
                    }
                }

                Event::PortableImported(result) => {
                    self.busy = false;
                    self.ai_cancel = None;
                    match result.and_then(|prepared| {
                        prepared.commit(self.workspace.as_mut().ok_or("工作區未開啟")?)
                    }) {
                        Ok(p) => {
                            self.fonts = reelume_native::fonts::list()
                                .unwrap_or_else(|_| self.fonts.clone());
                            self.activate(p);
                            self.refresh();
                        }
                        Err(e) => self.fail(e),
                    }
                }
                Event::PortableExported(result) => {
                    self.busy = false;
                    self.ai_cancel = None;
                    match result {
                        Ok(path) => {
                            self.info = Some(format!("完整專案包已儲存：\n{}", path.display()))
                        }
                        Err(e) => self.fail(e),
                    }
                }

                Event::AiConnectionDone(result) => {
                    self.busy = false;
                    self.ai_cancel = None;
                    match result {
                        Ok(()) => {
                            self.error = false;
                            self.status = "AI 連線測試成功".into();
                        }
                        Err(e) => self.fail(e),
                    }
                }
                Event::AiEditDone(id, result) => {
                    self.busy = false;
                    self.ai_cancel = None;
                    match result {
                        Ok(plan) => {
                            if let Some(d) = &mut self.ai_edit_dialog {
                                if d.original.id == id {
                                    d.plan = Some(plan);
                                }
                            }
                        }
                        Err(e) => self.fail(e),
                    }
                }
                Event::AlignmentDone(id, result) => {
                    self.busy = false;
                    self.ai_cancel = None;
                    match result {
                        Ok((clips, unmatched)) => {
                            self.caption_pending = unmatched;
                            self.caption_review = Some((id, clips));
                            self.review_open = true;
                            self.review_batch_ids.clear();
                            self.persist_review();
                        }
                        Err(e) => self.fail(e),
                    }
                }

                Event::CompositeDone(cancel, key, result) => {
                    if self
                        .composite_cancel
                        .as_ref()
                        .is_some_and(|current| std::sync::Arc::ptr_eq(current, &cancel))
                    {
                        self.composite_cancel = None;
                        if !cancel.load(std::sync::atomic::Ordering::Relaxed)
                            && key.starts_with(&format!("composite:{}:", self.revision))
                        {
                            match result {
                                Ok(data) => {
                                    self.load_texture(ctx, key.clone(), Ok(data));
                                    if self.playing && self.playback_slow {
                                        self.playback_texture = self.textures.get(&key).cloned();
                                    }
                                }
                                Err(_) => {
                                    self.failed_frames.insert(key);
                                }
                            }
                        }
                    }
                }

                Event::AiProgress(v, stage) => {
                    self.ai_progress = v;
                    self.ai_stage = stage;
                }
                Event::CaptionsDone(id, result) => {
                    self.busy = false;
                    self.ai_cancel = None;
                    match result {
                        Ok(clips) => {
                            self.caption_pending.clear();
                            self.caption_review = Some((id, clips));
                            self.review_open = true;
                            self.review_batch_ids.clear();
                            self.persist_review();
                        }
                        Err(e) => self.fail(e),
                    }
                }
                Event::VocalsDone(project, result) => {
                    self.busy = false;
                    self.ai_cancel = None;
                    match result {
                        Err(e) => self.fail(e),
                        Ok(media) => {
                            let id = media.id;
                            if let Some(w) = &mut self.workspace {
                                let saved = w.register_media(media).and_then(|_| {
                                    if project == self.project.id {
                                        self.project.media_ids.push(id);
                                        Ok(())
                                    } else {
                                        let mut p = w.load(project)?;
                                        p.media_ids.push(id);
                                        w.save(&p)
                                    }
                                });
                                match saved {
                                    Err(e) => self.fail(e),
                                    Ok(()) => {
                                        if project == self.project.id {
                                            self.changed();
                                        }
                                        self.info = Some("人聲分離完成，已加入素材庫。".into());
                                    }
                                }
                            }
                        }
                    }
                }

                Event::AudioPreviewDone(cancel, result) => {
                    if self
                        .audio_preview_cancel
                        .as_ref()
                        .is_some_and(|current| std::sync::Arc::ptr_eq(current, &cancel))
                    {
                        self.audio_preview_cancel = None;
                        if !cancel.load(std::sync::atomic::Ordering::Relaxed) {
                            match result {
                                Ok((path, prepared)) if self.play_requested && !self.home => {
                                    self.begin_prepared_audio(path, prepared);
                                }
                                Ok(_) => self.stop_playback(),
                                Err(e) => {
                                    self.stop_playback();
                                    self.fail(e);
                                }
                            }
                        }
                    }
                }
                Event::PreviewProgress(v) => self.preview_progress = v,
                Event::PreviewDone(cancel, result) => {
                    if self
                        .preview_cancel
                        .as_ref()
                        .is_some_and(|current| std::sync::Arc::ptr_eq(current, &cancel))
                    {
                        self.preview_cancel = None;
                        let start = self.preview_start.take();
                        let frame = self
                            .timeline_audio
                            .as_ref()
                            .map_or(self.frame, |a| a.position().0);
                        if self.playing
                            && start.is_some_and(|at| {
                                frame
                                    >= at
                                        + crate::playback_ui::PREVIEW_SECONDS
                                            * self.project.fps as u64
                            })
                        {
                            self.playback_slow = true;
                            self.playback = None;
                        }
                        if !cancel.load(std::sync::atomic::Ordering::Relaxed) {
                            if let Err(e) = result {
                                self.status = format!("畫面預覽暫時無法更新：{e}");
                            }
                        }
                    }
                }

                Event::ExportProgress(value) => self.export_progress = value,
                Event::ExportDone(result) => {
                    self.busy = false;
                    self.export_cancel = None;
                    if let Some(w) = &self.workspace {
                        match reelume_native::jobs::list_with_warnings(&w.root, false) {
                            Ok((jobs, warnings)) => {
                                self.export_jobs = jobs;
                                self.export_warnings = warnings;
                            }
                            Err(e) => self.fail(e),
                        }
                    }
                    let remove_requested = self.export_remove_after_stop.take();
                    if let Some(id) = remove_requested {
                        let removal = self
                            .workspace
                            .as_ref()
                            .ok_or("尚未開啟工作區".to_string())
                            .and_then(|w| {
                                self.export_jobs
                                    .iter()
                                    .find(|j| j.id == id)
                                    .ok_or("找不到匯出工作".to_string())?
                                    .remove(&w.root)
                            });
                        match removal {
                            Ok(()) => {
                                self.export_jobs.retain(|j| j.id != id);
                                self.status = if result.is_ok() {
                                    "影片已匯出完成，工作記錄已移除"
                                } else {
                                    "匯出已取消，既有影片保留"
                                }
                                .into();
                            }
                            Err(e) => self.fail(e),
                        }
                    } else {
                        match result {
                            Ok(path) => self.status = format!("匯出完成：{}", path.display()),
                            Err(e) => {
                                if e.contains("取消") {
                                    self.status = "匯出已暫停，可繼續".into();
                                } else {
                                    self.fail(e);
                                }
                            }
                        }
                    }
                    if self.close_after_export {
                        if !self.error && self.save() {
                            self.close_prompt = false;
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        } else {
                            self.close_after_export = false;
                        }
                    } else {
                        self.run_next_export();
                    }
                }

                Event::Frame(key, result) => {
                    self.pending_frame = false;
                    self.load_texture(ctx, key, result);
                }
                Event::Imported(project, results, logo) => {
                    self.busy = false;
                    self.ai_cancel = None;
                    let mut imported = 0;
                    for result in results {
                        match result {
                            Ok(mut m) => {
                                if logo && m.kind != "image" {
                                    self.fail("Logo 必須是圖片");
                                    continue;
                                }
                                let Some(w) = &mut self.workspace else {
                                    continue;
                                };
                                if logo {
                                    let dest = w.root.join("media").join(format!(
                                        "{}-logo.{}",
                                        m.id,
                                        m.path.extension().unwrap_or_default().to_string_lossy()
                                    ));
                                    if let Err(e) = std::fs::copy(&m.path, &dest) {
                                        self.fail(e);
                                        continue;
                                    }
                                    m.path = dest;
                                    m.owned = true;
                                }
                                let id = m.id;
                                if let Err(e) = w.register_media(m) {
                                    self.fail(e);
                                    continue;
                                }
                                if logo {
                                    let mut prefs = w.preferences.clone();
                                    prefs.shared_logo_ids.push(id);
                                    if let Err(e) = w.save_preferences(prefs) {
                                        self.fail(e);
                                        continue;
                                    }
                                }
                                if self.project.id == project {
                                    if !self.project.media_ids.contains(&id) {
                                        self.project.media_ids.push(id);
                                    }
                                    if logo {
                                        self.project.logo_media_ids.push(id);
                                    }
                                    self.changed();
                                    imported += 1;
                                } else if let Ok(mut p) = w.load(project) {
                                    p.media_ids.push(id);
                                    if logo {
                                        p.logo_media_ids.push(id)
                                    }
                                    if let Err(e) = w.save(&p) {
                                        self.fail(e)
                                    }
                                }
                            }
                            Err(e) => self.fail(e),
                        }
                    }
                    if imported > 0 && !logo {
                        self.note_media(format!("已匯入 {imported} 個素材"));
                    }
                }
            }
        }
        if self.busy || self.pending_frame {
            ctx.request_repaint_after(Duration::from_millis(33));
        }
    }
}
impl eframe::App for Reelume {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Hidden windows run logic without UI; keep audio segments and worker results moving.
        if (self.playing || self.play_requested) && self.playback_activity.is_none() {
            self.playback_activity = Some(crate::platform::PlaybackActivity::new(ctx.clone()));
        } else if !self.playing && !self.play_requested {
            self.playback_activity = None;
        }
        self.poll(ctx);
        self.run_next_export();
        self.playback_tick(ctx);
        #[cfg(feature = "ui-smoke")]
        if std::env::var_os("REELUME_SMOKE_BACKGROUND").is_some() {
            let id = egui::Id::unique("background-smoke-log");
            let last = ctx.data_mut(|d| d.get_temp::<std::time::Instant>(id));
            if last.is_none_or(|at| at.elapsed() >= Duration::from_secs(1)) {
                eprintln!(
                    "BACKGROUND frame={} end={} playing={} waiting={} rendering={} hidden={:?} error={} {}",
                    self.frame,
                    self.playback_end,
                    self.playing,
                    self.play_requested,
                    self.preview_cancel.is_some(),
                    ctx.input(|i| i.viewport().occluded),
                    self.error,
                    self.status
                );
                ctx.data_mut(|d| d.insert_temp(id, std::time::Instant::now()));
            }
            let id = egui::Id::unique("background-smoke-minimized");
            if self.frame >= 30 && !ctx.data_mut(|d| d.get_temp::<bool>(id).unwrap_or(false)) {
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                ctx.data_mut(|d| d.insert_temp(id, true));
            }
        }

        if let Some(rec) = &mut self.recording {
            let error = rec.failure();
            if let Some(error) = error {
                self.recording = None;
                self.busy = false;
                self.fail(error);
            }
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        if self.dirty && self.last_edit.elapsed() > Duration::from_millis(700) && !self.error {
            self.save();
        }
        if self.dirty {
            ctx.request_repaint_after(Duration::from_millis(200));
        }
        if ctx.input(|i| i.viewport().close_requested()) && (self.dirty || self.busy) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.close_prompt = true;
        }
    }

    fn ui(&mut self, root: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = root.ctx().clone();
        #[cfg(feature = "ui-smoke")]
        if let Ok(path) = std::env::var("REELUME_SCREENSHOT_TO") {
            let id = egui::Id::unique("native-smoke-captured");
            let requested = ctx.data(|d| d.get_temp::<bool>(id).unwrap_or(false));
            if !requested
                && !self.pending_frame
                && ctx.input(|i| i.time) > 1.0
                && ctx.cumulative_frame_nr() > 5
            {
                if !self.home {
                    self.save();
                }
                ctx.data_mut(|d| d.insert_temp(id, true));
                let close = ctx.clone();
                ctx.request_screenshot(move |pixels| {
                    let bytes: Vec<u8> = pixels.pixels.iter().flat_map(|p| p.to_array()).collect();
                    image::save_buffer(
                        &path,
                        &bytes,
                        pixels.size[0] as u32,
                        pixels.size[1] as u32,
                        image::ColorType::Rgba8,
                    )
                    .expect("save native smoke screenshot");
                    close.send_viewport_cmd(egui::ViewportCommand::Close);
                    close.request_repaint();
                });
            }
            ctx.request_repaint_after(Duration::from_millis(40));
        }
        let paths = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .collect::<Vec<_>>()
        });
        if !paths.is_empty()
            && !self.busy
            && self.project_name.is_none()
            && self.media_to_remove.is_none()
            && self.relink_scan.is_none()
        {
            if self.home {
                self.name_new_project(paths);
            } else {
                self.import_files(paths, false);
            }
        }
        if self.home {
            self.home_ui(root)
        } else {
            self.editor_ui(root)
        }
        if let Some((id, items)) = self.snapshot_browser.clone() {
            let mut open = true;
            egui::Window::new("專案快照")
                .open(&mut open)
                .show(&ctx, |ui| {
                    ui.label("還原會建立新專案，原專案內容保留；素材檔案仍使用原有參照。");
                    if items.is_empty() {
                        ui.label("尚未建立快照");
                    }
                    egui::ScrollArea::vertical()
                        .max_height(400.0)
                        .show(ui, |ui| {
                            for (i, (path, p)) in items.iter().enumerate() {
                                ui.horizontal(|ui| {
                                    ui.label(format!(
                                        "快照 {} · {} · {} 個片段 · {:.1} 秒",
                                        items.len() - i,
                                        p.name,
                                        p.clips.len(),
                                        p.end() as f64 / p.fps as f64
                                    ));
                                    if ui.button("還原").clicked() {
                                        if let Some(w) = &self.workspace {
                                            match w.restore_snapshot(id, path) {
                                                Ok(p) => {
                                                    self.activate(p);
                                                    self.snapshot_browser = None;
                                                }
                                                Err(e) => self.fail(e),
                                            }
                                        }
                                    }
                                });
                            }
                        });
                });
            if !open {
                self.snapshot_browser = None;
            }
        }
        if self.storage_open {
            let mut open = true;
            egui::Window::new("暫存管理").open(&mut open).show(&ctx,|ui|{
                if let Some(w)=&self.workspace{
                    ui.label(format!("工作區：{}",w.root.display()));
                    if ui.button("開啟工作區資料夾").clicked(){crate::platform::reveal(&w.root);}
                    match reelume_native::workspace::cache_size(&w.root){Ok(bytes)=>{ui.label(format!("預覽與處理快取：{:.1} MB",bytes as f64/1048576.0));},Err(e)=>{ui.label(e);}}
                    ui.label("清理後可重新建立代理檔與預覽；專案、原始素材、Logo、字型和可續跑匯出會保留。");
                    let safe=!self.busy&&!self.pending_frame&&self.composite_cancel.is_none()&&self.preview_cancel.is_none()&&!self.playing&&self.audio_preview_cancel.is_none();
                    if ui.add_enabled(safe,egui::Button::new("清除快取")).clicked(){
                        let root=w.root.clone();let tx=self.tx.clone();let cancel=std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));self.ai_cancel=Some(cancel.clone());self.busy=true;self.ai_stage="清理快取".into();
                        std::thread::spawn(move||{let _=tx.send(Event::CacheDone(reelume_native::workspace::clear_cache(&root,&cancel)));});
                    }
                }
            });
            self.storage_open = open;
        }
        self.export_dialog(&ctx);
        self.ai_dialog(&ctx);
        self.ai_edit_ui(&ctx);
        self.caption_windows(&ctx);
        if let Some(message) = self.info.clone() {
            let mut open = true;
            egui::Window::new("Reelume")
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .show(&ctx, |ui| {
                    ui.set_max_width(430.0);
                    ui.label(message);
                });
            if !open {
                self.info = None;
            }
        }
        self.close_dialog(&ctx);
        if self.error && self.relink_scan.is_none() {
            egui::Window::new("操作提示")
                .anchor(egui::Align2::CENTER_BOTTOM, [0.0, -30.0])
                .collapsible(false)
                .resizable(false)
                .show(&ctx, |ui| {
                    ui.set_max_width(600.0);
                    ui.label(&self.status);
                    if ui.button("知道了").clicked() {
                        self.error = false;
                    }
                });
        }
        self.project_name_dialog(&ctx);
        self.media_remove_dialog(&ctx);
        self.relink_dialog(&ctx);
    }
}

impl Drop for Reelume {
    fn drop(&mut self) {
        self.persist_review();
        if let Some(c) = &self.audio_preview_cancel {
            c.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        if let Some(c) = &self.composite_cancel {
            c.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        if let Some(c) = &self.ai_cancel {
            c.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        if let Some(c) = &self.preview_cancel {
            c.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        if let Some(c) = &self.export_cancel {
            c.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }
}
