use crate::{
    media::Runtime,
    project::{Project, Result},
    render::{self, ExportSettings},
    storage::MediaRecord,
    workspace::atomic_json,
};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};
use uuid::Uuid;
#[derive(Clone, Serialize, Deserialize)]
pub struct Job {
    #[serde(default)]
    pub created_at: u64,
    pub id: Uuid,
    pub project: Project,
    pub media: Vec<MediaRecord>,
    pub settings: ExportSettings,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub range: Option<(u64, u64)>,
    pub destination: PathBuf,
    pub state: String,
    pub error: Option<String>,
    pub fingerprint: String,
}
fn fingerprint(p: &Project, media: &[MediaRecord], range: Option<(u64, u64)>) -> Result<String> {
    let mut values = vec![];
    for m in media.iter().filter(|m| {
        p.clips.iter().any(|c| {
            c.media_id == Some(m.id)
                && range.is_none_or(|(a, b)| {
                    c.start < b
                        && c.start + c.duration > a
                        && !p.tracks.iter().any(|t| t.id == c.track_id && t.hidden)
                })
        })
    }) {
        let meta = fs::metadata(&m.path).map_err(|_| format!("找不到素材：{}", m.name))?;
        values.push(serde_json::json!([
            m.id,
            m.path,
            meta.len(),
            meta.modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_nanos().to_string())
        ]));
    }
    Ok(serde_json::to_string(&values).unwrap())
}
impl Job {
    pub fn new(
        project: Project,
        media: Vec<MediaRecord>,
        settings: ExportSettings,
        destination: PathBuf,
    ) -> Result<Self> {
        Self::new_range(project, media, settings, destination, None)
    }
    pub fn new_range(
        project: Project,
        media: Vec<MediaRecord>,
        settings: ExportSettings,
        destination: PathBuf,
        range: Option<(u64, u64)>,
    ) -> Result<Self> {
        let (a, b) = range.unwrap_or((0, project.end()));
        render::validate_export_range(&project, &media, a, b)?;
        let fingerprint = fingerprint(&project, &media, range)?;
        Ok(Self {
            created_at: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis() as u64,
            id: Uuid::new_v4(),
            project,
            media,
            settings,
            range,
            destination,
            state: "queued".into(),
            error: None,
            fingerprint,
        })
    }
    pub fn save(&self, root: &Path) -> Result<()> {
        let dir = root.join("exports");
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        atomic_json(&dir.join(format!("{}.json", self.id)), self)
    }
    pub fn remove(&self, root: &Path) -> Result<()> {
        if self.state == "running" {
            return Err("請先暫停正在執行的匯出".into());
        }
        let dir = root.join("exports");
        let cache = dir.join(self.id.to_string());
        if cache.exists() {
            fs::remove_dir_all(cache).map_err(|e| e.to_string())?;
        }
        fs::remove_file(dir.join(format!("{}.json", self.id))).map_err(|e| e.to_string())
    }
    pub fn run(
        &mut self,
        rt: &Runtime,
        root: &Path,
        cancel: &AtomicBool,
        progress: impl FnMut(f64),
    ) -> Result<PathBuf> {
        let result = (|| {
            if self.fingerprint != fingerprint(&self.project, &self.media, self.range)? {
                return Err("來源素材已變更，請建立新的匯出工作".into());
            }
            self.state = "running".into();
            self.error = None;
            self.save(root)?;
            let (start, end) = self.range.unwrap_or((0, self.project.end()));
            render::render_range(
                rt,
                &self.project,
                &self.media,
                &self.settings,
                &self.destination,
                start,
                end,
                Some(&root.join("exports").join(self.id.to_string())),
                cancel,
                progress,
            )?;
            Ok(self.destination.clone())
        })();
        self.state = if result.is_ok() {
            "completed"
        } else if cancel.load(Ordering::Relaxed) {
            "paused"
        } else {
            "failed"
        }
        .into();
        self.error = result.as_ref().err().cloned();
        self.save(root)?;
        result
    }
}
pub fn list(root: &Path, recover: bool) -> Result<Vec<Job>> {
    list_with_warnings(root, recover).map(|(jobs, _)| jobs)
}
pub fn list_with_warnings(root: &Path, recover: bool) -> Result<(Vec<Job>, Vec<String>)> {
    let dir = root.join("exports");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let mut jobs = vec![];
    let mut warnings = vec![];
    for entry in fs::read_dir(&dir).map_err(|e| e.to_string())? {
        let path = entry.map_err(|e| e.to_string())?.path();
        if path.extension().is_none_or(|e| e != "json") {
            continue;
        }
        let result = (|| -> Result<Job> {
            let mut job: Job = serde_json::from_slice(&fs::read(&path).map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?;
            if path.file_stem().and_then(|s| s.to_str()) != Some(job.id.to_string().as_str()) {
                return Err("匯出工作識別碼不符".into());
            }
            if recover && job.state == "running" {
                job.state = "paused".into();
                job.error = Some("上次匯出中斷，可從已完成的區間繼續".into());
                job.save(root)?;
            }
            Ok(job)
        })();
        match result {
            Ok(job) => jobs.push(job),
            Err(error) => warnings.push(format!("{}：{error}（原始紀錄已保留）", path.display())),
        }
    }
    jobs.sort_by_key(|j| j.created_at);
    Ok((jobs, warnings))
}
