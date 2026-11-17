use crate::project::{Project, Result};
use std::{
    fs::{self, File},
    io::Write,
    path::Path,
};
use uuid::Uuid;

pub fn load(path: &Path) -> Result<Project> {
    let file = File::open(path).map_err(|e| format!("無法開啟專案：{e}"))?;
    if file.metadata().map_err(|e| e.to_string())?.len() > 64 * 1024 * 1024 {
        return Err("專案 JSON 超過 64 MB".into());
    }
    let p: Project = serde_json::from_reader(file).map_err(|e| format!("專案格式錯誤：{e}"))?;
    p.validate()?;
    Ok(p)
}
/// Save to a caller-chosen copy; never migrate the legacy workspace in place.
pub fn save(path: &Path, project: &Project) -> Result<()> {
    project.validate()?;
    let parent = path.parent().ok_or("無效的儲存路徑")?;
    let temp = parent.join(format!(".reelume-{}.tmp", Uuid::new_v4()));
    let result = (|| -> Result<()> {
        let mut file = File::options()
            .write(true)
            .create_new(true)
            .open(&temp)
            .map_err(|e| e.to_string())?;
        file.write_all(&serde_json::to_vec_pretty(project).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
        file.sync_all().map_err(|e| e.to_string())?;
        drop(file);
        fs::rename(&temp, path).map_err(|e| e.to_string())?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaRecord {
    pub id: Uuid,
    pub name: String,
    pub kind: String,
    pub path: std::path::PathBuf,
    #[serde(default)]
    pub has_audio: bool,
    #[serde(default)]
    pub width: u32,
    #[serde(default)]
    pub height: u32,
    #[serde(default)]
    pub duration: f64,
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub owned: bool,
    #[serde(flatten)]
    pub extra: crate::project::Extra,
}
/// Legacy media stays in place; missing metadata must not imply that a video has audio.
pub fn linked_library(project_file: &Path) -> Result<Vec<MediaRecord>> {
    let parent = project_file.parent().ok_or("專案沒有所在目錄")?;
    let root = if parent
        .file_name()
        .is_some_and(|n| n == "projects" || n == "trash")
    {
        parent.parent().ok_or("專案工作區不存在")?
    } else {
        parent
    };
    let file = File::open(root.join("library.json"))
        .map_err(|_| "未找到素材庫；可檢視時間軸，但需原工作區才能確認素材".to_string())?;
    if file.metadata().map_err(|e| e.to_string())?.len() > 64 * 1024 * 1024 {
        return Err("素材庫 JSON 過大".into());
    }
    serde_json::from_reader(file).map_err(|e| format!("素材庫格式錯誤：{e}"))
}
