use crate::{
    project::{Extra, Project, Result},
    storage::{self, MediaRecord},
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
};
use uuid::Uuid;

#[derive(Default, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Preferences {
    #[serde(default)]
    pub text_style: Extra,
    #[serde(default)]
    pub logo_style: Extra,
    #[serde(default)]
    pub shared_logo_ids: Vec<Uuid>,
    #[serde(default)]
    pub removed_logo_ids: Vec<Uuid>,
    #[serde(flatten)]
    pub extra: Extra,
}
pub struct Workspace {
    pub root: PathBuf,
    pub media: Vec<MediaRecord>,
    pub preferences: Preferences,
    _lock: File,
}
pub fn atomic_json<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    let tmp = path.with_extension(format!("{}.tmp", Uuid::new_v4()));
    let result = (|| {
        let mut f = File::options()
            .write(true)
            .create_new(true)
            .open(&tmp)
            .map_err(|e| e.to_string())?;
        serde_json::to_writer_pretty(&mut f, value).map_err(|e| e.to_string())?;
        f.flush().map_err(|e| e.to_string())?;
        f.sync_all().map_err(|e| e.to_string())?;
        drop(f);
        fs::rename(&tmp, path).map_err(|e| e.to_string())
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}
fn read_or_default<T: for<'de> Deserialize<'de> + Default>(path: &Path) -> Result<T> {
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| format!("{}：{e}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(T::default()),
        Err(e) => Err(e.to_string()),
    }
}
impl Workspace {
    pub fn open(root: PathBuf) -> Result<Self> {
        for d in [
            "projects",
            "trash",
            "media",
            "cache",
            "snapshots",
            "reviews",
        ] {
            fs::create_dir_all(root.join(d)).map_err(|e| e.to_string())?;
        }
        let lock = File::options()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(root.join("workspace.lock"))
            .map_err(|e| e.to_string())?;
        lock.try_lock()
            .map_err(|_| "此原生工作區已由另一個 Reelume 開啟".to_string())?;
        let media = read_or_default(&root.join("library.json"))?;
        let preferences = read_or_default(&root.join("preferences.json"))?;
        Ok(Self {
            root,
            media,
            preferences,
            _lock: lock,
        })
    }
    pub fn default_root() -> PathBuf {
        if let Some(p) = std::env::var_os("REELUME_NATIVE_DATA_DIR") {
            return p.into();
        }
        #[cfg(target_os = "macos")]
        let base = PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
            .join("Library/Application Support");
        #[cfg(target_os = "windows")]
        let base = PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default());
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        let base = std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/share")
            });
        base.join("Reelume Native/workspace")
    }
    pub fn list(&self, trash: bool) -> Result<Vec<Project>> {
        let mut out = vec![];
        for entry in fs::read_dir(self.root.join(if trash { "trash" } else { "projects" }))
            .map_err(|e| e.to_string())?
        {
            let path = entry.map_err(|e| e.to_string())?.path();
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            let base = name.strip_suffix(".bak").unwrap_or(name);
            if let Some(id) = base
                .strip_suffix(".json")
                .and_then(|v| Uuid::parse_str(v).ok())
            {
                if !out.iter().any(|p: &Project| p.id == id) {
                    if let Ok(p) = self.load_state(id, trash) {
                        out.push(p);
                    }
                }
            }
        }
        out.sort_by_cached_key(|p| {
            std::cmp::Reverse(
                fs::metadata(
                    self.root
                        .join(if trash { "trash" } else { "projects" })
                        .join(format!("{}.json", p.id)),
                )
                .and_then(|m| m.modified())
                .ok(),
            )
        });
        Ok(out)
    }
    fn load_state(&self, id: Uuid, trash: bool) -> Result<Project> {
        let path = self
            .root
            .join(if trash { "trash" } else { "projects" })
            .join(format!("{id}.json"));
        let valid = |p: Project| {
            if p.id == id {
                Ok(p)
            } else {
                Err("專案 ID 不符".to_string())
            }
        };
        storage::load(&path).and_then(valid).or_else(|original| {
            storage::load(&path.with_extension("json.bak"))
                .and_then(valid)
                .or_else(|_| {
                    self.snapshots(id)?
                        .into_iter()
                        .next()
                        .map(|(_, p)| p)
                        .ok_or(original)
                })
        })
    }
    pub fn recovered_from(&self, id: Uuid) -> Option<&'static str> {
        let path = self.root.join("projects").join(format!("{id}.json"));
        if storage::load(&path).is_ok_and(|p| p.id == id) {
            None
        } else if storage::load(&path.with_extension("json.bak")).is_ok_and(|p| p.id == id) {
            Some("備份")
        } else if self.snapshots(id).is_ok_and(|v| !v.is_empty()) {
            Some("自動快照")
        } else {
            None
        }
    }
    pub fn load(&self, id: Uuid) -> Result<Project> {
        self.load_state(id, false)
    }
    pub fn save(&self, p: &Project) -> Result<()> {
        p.validate()?;
        let path = self.root.join("projects").join(format!("{}.json", p.id));
        if path.exists() || path.with_extension("json.bak").exists() {
            let previous = self.load(p.id)?;
            if serde_json::to_value(&previous).ok() != serde_json::to_value(p).ok() {
                let recent = self
                    .snapshots(p.id)?
                    .first()
                    .and_then(|(path, _)| fs::metadata(path).ok())
                    .and_then(|m| m.modified().ok())
                    .and_then(|t| t.elapsed().ok())
                    .is_some_and(|age| age.as_secs() < 300);
                if !recent {
                    self.snapshot(&previous)?;
                }
            }
            storage::save(&path.with_extension("json.bak"), &previous)?;
        }
        storage::save(&path, p)
    }
    pub fn save_preferences(&mut self, p: Preferences) -> Result<()> {
        atomic_json(&self.root.join("preferences.json"), &p)?;
        self.preferences = p;
        Ok(())
    }
    pub fn remove_shared_logo(&mut self, id: Uuid) -> Result<()> {
        let mut prefs = self.preferences.clone();
        prefs.shared_logo_ids.retain(|x| *x != id);
        if !prefs.removed_logo_ids.contains(&id) {
            prefs.removed_logo_ids.push(id);
        }
        self.save_preferences(prefs)
    }
    pub fn apply_relinks(&mut self, scan: &crate::relink::Scan) -> Result<usize> {
        let mut next = self.media.clone();
        let mut count = 0;
        for item in &scan.items {
            let Some(index) = item.selected else { continue };
            let candidate = item.candidates.get(index).ok_or("找不到候選檔案")?;
            let old = next
                .iter_mut()
                .find(|m| m.id == item.original.id)
                .ok_or("素材已從媒體庫移除")?;
            if old.path != item.original.path
                || old.path.is_file()
                || !candidate
                    .path
                    .metadata()
                    .is_ok_and(|m| m.is_file() && m.len() == candidate.size)
                || candidate.kind != old.kind
                || (old.has_audio && !candidate.has_audio)
            {
                return Err(format!("「{}」的來源已改變，請重新搜尋", old.name));
            }
            let mut new = candidate.clone();
            new.id = old.id;
            new.name = old.name.clone();
            new.owned = false;
            new.extra = old.extra.clone();
            new.extra.extend(candidate.extra.clone());
            new.extra.remove("nativeProxy");
            new.extra.remove("nativeProxyStamp");
            *old = new;
            count += 1;
        }
        atomic_json(&self.root.join("library.json"), &next)?;
        self.media = next;
        Ok(count)
    }
    pub fn register_media(&mut self, m: MediaRecord) -> Result<()> {
        let mut next = self.media.clone();
        next.retain(|x| x.id != m.id);
        next.push(m);
        atomic_json(&self.root.join("library.json"), &next)?;
        self.media = next;
        Ok(())
    }
    pub fn import_project(&mut self, path: &Path) -> Result<Project> {
        let mut p = storage::load(path)?;
        p.id = Uuid::new_v4();
        p.name = format!("{} · 匯入", p.name.chars().take(110).collect::<String>());
        match storage::linked_library(path) {
            Ok(items) => {
                let mut next = self.media.clone();
                for item in items {
                    if !next.iter().any(|m| m.id == item.id) {
                        next.push(item)
                    }
                }
                atomic_json(&self.root.join("library.json"), &next)?;
                self.media = next;
            }
            Err(e) => {
                if !p.media_ids.is_empty() || p.clips.iter().any(|c| c.media_id.is_some()) {
                    return Err(format!("{e}；請從原工作區的 projects 目錄選取專案"));
                }
            }
        }
        let parent = path.parent().ok_or("專案路徑無效")?;
        let root = if parent
            .file_name()
            .is_some_and(|n| n == "projects" || n == "trash")
        {
            parent.parent().ok_or("專案工作區不存在")?
        } else {
            parent
        };
        let ids: std::collections::HashSet<_> = p
            .clips
            .iter()
            .filter_map(|c| c.extra.get("fontId"))
            .chain(
                p.tracks
                    .iter()
                    .filter_map(|t| t.extra.get("textStyle").and_then(|v| v.get("fontId"))),
            )
            .filter_map(|v| v.as_str())
            .filter(|s| s.starts_with("custom-"))
            .collect();
        for id in ids {
            if id.len() != 71 || !id[7..].bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err("自訂字型識別碼無效".into());
            }
            let candidates = [
                root.join("custom-fonts").join(format!("{id}.ttf")),
                root.join("custom-fonts").join(format!("{id}.otf")),
                root.join("fonts").join(format!("{id}.ttf")),
            ];
            let file = candidates
                .iter()
                .find(|f| f.is_file())
                .ok_or(format!("缺少自訂字型 {id}，請使用完整專案包匯入"))?;
            let imported = crate::fonts::import(&self.root, file)?;
            if imported["id"] != id {
                return Err("自訂字型內容校驗不符".into());
            }
        }
        self.save(&p)?;
        Ok(p)
    }
    pub fn rename(&self, id: Uuid, name: &str) -> Result<()> {
        let mut p = self.load(id)?;
        p.name = name.trim().into();
        self.save(&p)
    }
    pub fn duplicate(&self, id: Uuid) -> Result<Project> {
        let mut p = self.load(id)?;
        p.id = Uuid::new_v4();
        p.name = format!("{} · 副本", p.name.chars().take(110).collect::<String>());
        self.save(&p)?;
        Ok(p)
    }
    pub fn move_to_trash(&self, id: Uuid, restore: bool) -> Result<()> {
        let (from, to) = if restore {
            ("trash", "projects")
        } else {
            ("projects", "trash")
        };
        let target = self.root.join(to).join(format!("{id}.json"));
        if target.exists() {
            return Err("目的位置已有相同專案".into());
        }
        let p = self.load_state(id, restore)?;
        storage::save(&target, &p)?;
        let source = self.root.join(from).join(format!("{id}.json"));
        for path in [source.clone(), source.with_extension("json.bak")] {
            if path.exists() {
                fs::remove_file(path).map_err(|e| e.to_string())?;
            }
        }
        Ok(())
    }
    pub fn snapshot(&self, p: &Project) -> Result<()> {
        let dir = self.root.join("snapshots").join(p.id.to_string());
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        storage::save(&dir.join(format!("{}.json", Uuid::new_v4())), p)?;
        for (path, _) in self.snapshots(p.id)?.into_iter().skip(10) {
            fs::remove_file(path).map_err(|e| e.to_string())?;
        }
        Ok(())
    }
    pub fn snapshots(&self, id: Uuid) -> Result<Vec<(PathBuf, Project)>> {
        let dir = self.root.join("snapshots").join(id.to_string());
        if !dir.exists() {
            return Ok(vec![]);
        }
        let mut paths = fs::read_dir(dir)
            .map_err(|e| e.to_string())?
            .map(|e| e.map(|e| e.path()).map_err(|e| e.to_string()))
            .collect::<Result<Vec<_>>>()?;
        paths.retain(|p| p.extension().is_some_and(|e| e == "json"));
        paths.sort_by_key(|p| std::cmp::Reverse(fs::metadata(p).and_then(|m| m.modified()).ok()));
        Ok(paths
            .into_iter()
            .filter_map(|path| {
                storage::load(&path)
                    .ok()
                    .filter(|p| p.id == id)
                    .map(|p| (path, p))
            })
            .collect())
    }
    pub fn restore_snapshot(&self, id: Uuid, path: &Path) -> Result<Project> {
        let root = self
            .root
            .join("snapshots")
            .join(id.to_string())
            .canonicalize()
            .map_err(|e| e.to_string())?;
        let path = path.canonicalize().map_err(|e| e.to_string())?;
        if path.parent() != Some(root.as_path()) {
            return Err("快照不屬於此專案".into());
        }
        let mut p = storage::load(&path)?;
        if p.id != id {
            return Err("快照的專案 ID 不符".into());
        }
        p.id = Uuid::new_v4();
        p.name = format!(
            "{} · 快照還原",
            p.name.chars().take(108).collect::<String>()
        );
        self.save(&p)?;
        Ok(p)
    }
    pub fn demo(&mut self) -> Result<Project> {
        let path = self.root.join("media/native-landscape.png");
        if !path.exists() {
            fs::write(&path, include_bytes!("../assets/demo.png")).map_err(|e| e.to_string())?;
        }
        let m = MediaRecord {
            id: Uuid::new_v4(),
            name: "山間・原創示範素材.png".into(),
            kind: "image".into(),
            path,
            has_audio: false,
            width: 1920,
            height: 1080,
            duration: 5.0,
            size: include_bytes!("../assets/demo.png").len() as u64,
            owned: true,
            extra: Extra::new(),
        };
        self.register_media(m.clone())?;
        let mut p = Project::default();
        p.name = "山間，慢一點".into();
        p.media_ids.push(m.id);
        let mut c = crate::editing::new_clip("image", "main", 0, 360, &m.name);
        c.media_id = Some(m.id);
        p.clips.push(c);
        let mut c = crate::editing::new_clip("text", "text", 30, 270, "山間，慢一點");
        c.extra.extend(Extra::from([
            ("text".into(), json!("山間，慢一點")),
            ("fontSize".into(), json!(100)),
            ("y".into(), json!(-0.02)),
            ("fadeIn".into(), json!(20)),
            ("fadeOut".into(), json!(20)),
        ]));
        p.clips.push(c);
        let mut c = crate::editing::new_clip("text", "text", 50, 240, "A LITTLE CLOSER TO NATURE");
        c.extra.extend(Extra::from([
            ("text".into(), json!("A LITTLE CLOSER TO NATURE")),
            ("fontSize".into(), json!(26)),
            ("y".into(), json!(0.115)),
            ("fadeIn".into(), json!(20)),
            ("fadeOut".into(), json!(20)),
        ]));
        crate::editing::insert_clip(&mut p, c)?;
        self.save(&p)?;
        Ok(p)
    }
}

pub fn cache_size(root: &Path) -> Result<u64> {
    let mut total = 0;
    let mut pending = vec![root.join("cache")];
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(dir).map_err(|e| e.to_string())? {
            let e = entry.map_err(|e| e.to_string())?;
            let kind = e.file_type().map_err(|e| e.to_string())?;
            if kind.is_dir() {
                pending.push(e.path());
            } else if kind.is_file() {
                total += e.metadata().map_err(|e| e.to_string())?.len();
            }
        }
    }
    Ok(total)
}
pub fn clear_cache(root: &Path, cancel: &std::sync::atomic::AtomicBool) -> Result<()> {
    for entry in fs::read_dir(root.join("cache")).map_err(|e| e.to_string())? {
        if cancel.load(std::sync::atomic::Ordering::Relaxed) {
            return Err("已停止清理快取".into());
        }
        let e = entry.map_err(|e| e.to_string())?;
        if e.file_type().map_err(|e| e.to_string())?.is_dir() {
            fs::remove_dir_all(e.path()).map_err(|e| e.to_string())?;
        } else {
            fs::remove_file(e.path()).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}
