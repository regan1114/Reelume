//! Compatible with the original MYCUTPACK streaming container, including SHA-256 checksums.
use crate::{
    media::Runtime,
    project::{Project, Result},
    storage::MediaRecord,
    workspace::Workspace,
};
use ring::digest::{Context, SHA256, digest};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};
use uuid::Uuid;
const MAGIC: &[u8] = b"MYCUTPACK\0\x01\n";
#[derive(Serialize, Deserialize)]
struct Item {
    id: Uuid,
    name: String,
    bytes: u64,
}
#[derive(Serialize, Deserialize)]
struct Font {
    id: String,
    label: String,
    extension: String,
    bytes: u64,
}
#[derive(Serialize, Deserialize)]
struct Header {
    format: String,
    version: u32,
    project: Project,
    media: Vec<Item>,
    #[serde(default)]
    fonts: Vec<Font>,
}
fn media_ids(p: &Project) -> HashSet<Uuid> {
    p.media_ids
        .iter()
        .chain(&p.logo_media_ids)
        .copied()
        .chain(p.clips.iter().filter_map(|c| c.media_id))
        .collect()
}
fn font_ids(p: &Project) -> HashSet<String> {
    p.clips
        .iter()
        .filter_map(|c| c.extra.get("fontId"))
        .chain(
            p.tracks
                .iter()
                .filter_map(|t| t.extra.get("textStyle").and_then(|v| v.get("fontId"))),
        )
        .filter_map(|v| v.as_str())
        .filter(|s| s.starts_with("custom-"))
        .map(String::from)
        .collect()
}
fn check(cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::Relaxed) {
        Err("專案包工作已取消".into())
    } else {
        Ok(())
    }
}
fn copy(
    input: &mut impl Read,
    output: &mut impl Write,
    size: u64,
    cancel: &AtomicBool,
    progress: &mut impl FnMut(u64),
) -> Result<[u8; 32]> {
    let mut buffer = vec![0; 1024 * 1024];
    let mut remaining = size;
    let mut hash = Context::new(&SHA256);
    while remaining > 0 {
        check(cancel)?;
        let n = remaining.min(buffer.len() as u64) as usize;
        input
            .read_exact(&mut buffer[..n])
            .map_err(|e| e.to_string())?;
        output.write_all(&buffer[..n]).map_err(|e| e.to_string())?;
        hash.update(&buffer[..n]);
        remaining -= n as u64;
        progress(n as u64);
    }
    Ok(hash.finish().as_ref().try_into().unwrap())
}
pub fn export(
    p: &Project,
    media: &[MediaRecord],
    destination: &Path,
    cancel: &AtomicBool,
    mut progress: impl FnMut(f64),
) -> Result<()> {
    p.validate()?;
    let mut sources = vec![];
    let mut items = vec![];
    let ids = media_ids(p);
    for id in ids {
        let m = media.iter().find(|m| m.id == id).ok_or("找不到專案素材")?;
        let stat = fs::metadata(&m.path).map_err(|_| format!("找不到素材：{}", m.name))?;
        sources.push((m.path.clone(), stat.len(), stat.modified().ok()));
        items.push(Item {
            id,
            name: m.name.clone(),
            bytes: stat.len(),
        });
    }
    let all_fonts = crate::fonts::list()?;
    let mut fonts = vec![];
    for id in font_ids(p) {
        let f = all_fonts
            .iter()
            .find(|f| f["id"] == id)
            .ok_or("找不到專案自訂字型")?;
        let path = PathBuf::from(f["file"].as_str().ok_or("字型路徑錯誤")?);
        let stat = fs::metadata(&path).map_err(|e| e.to_string())?;
        fonts.push(Font {
            id,
            label: f["label"].as_str().unwrap_or("自訂字型").into(),
            extension: ".ttf".into(),
            bytes: stat.len(),
        });
        sources.push((path, stat.len(), stat.modified().ok()));
    }
    if let Ok(dest) = destination.canonicalize() {
        for (path, _, _) in &sources {
            if path.canonicalize().ok().as_ref() == Some(&dest) {
                return Err("專案包不能覆蓋原始素材或字型".into());
            }
        }
    }
    let header = Header {
        format: "mycutpack".into(),
        version: if fonts.is_empty() { 1 } else { 2 },
        project: p.clone(),
        media: items,
        fonts,
    };
    let bytes = serde_json::to_vec(&header).map_err(|e| e.to_string())?;
    if bytes.len() > 16 * 1024 * 1024 {
        return Err("專案設定超過 16 MB".into());
    }
    let temp = destination.with_extension(format!("{}.partial", Uuid::new_v4()));
    let result = (|| {
        let mut out = File::options()
            .write(true)
            .create_new(true)
            .open(&temp)
            .map_err(|e| e.to_string())?;
        out.write_all(MAGIC)
            .and_then(|_| out.write_all(&(bytes.len() as u32).to_be_bytes()))
            .and_then(|_| out.write_all(&bytes))
            .and_then(|_| out.write_all(digest(&SHA256, &bytes).as_ref()))
            .map_err(|e| e.to_string())?;
        let total = sources.iter().map(|s| s.1).sum::<u64>().max(1);
        let mut done = 0;
        for (path, size, _) in &sources {
            let mut input = File::open(path).map_err(|e| e.to_string())?;
            let hash = copy(&mut input, &mut out, *size, cancel, &mut |n| {
                done += n;
                progress(done as f64 / total as f64);
            })?;
            out.write_all(&hash).map_err(|e| e.to_string())?;
        }
        for (path, size, modified) in &sources {
            let after = fs::metadata(path).map_err(|e| e.to_string())?;
            if after.len() != *size || after.modified().ok() != *modified {
                return Err("素材在打包期間變更，請重試".into());
            }
        }
        check(cancel)?;
        out.sync_all().map_err(|e| e.to_string())?;
        drop(out);
        fs::rename(&temp, destination).map_err(|e| e.to_string())
    })();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}
pub struct Prepared {
    pub project: Project,
    media: Vec<MediaRecord>,
    fonts: Vec<PathBuf>,
    dir: PathBuf,
    keep: bool,
}
impl Drop for Prepared {
    fn drop(&mut self) {
        if !self.keep {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }
}
impl Prepared {
    pub fn commit(mut self, w: &mut Workspace) -> Result<Project> {
        for path in &self.fonts {
            crate::fonts::import(&w.root, path)?;
        }
        let previous = w.media.clone();
        let mut library = previous.clone();
        library.extend(self.media.clone());
        crate::workspace::atomic_json(&w.root.join("library.json"), &library)?;
        if let Err(e) = w.save(&self.project) {
            crate::workspace::atomic_json(&w.root.join("library.json"), &previous)?;
            return Err(e);
        }
        w.media = library;
        self.keep = true;
        for file in &self.fonts {
            let _ = fs::remove_file(file);
        }
        Ok(self.project.clone())
    }
}
pub fn prepare_import(
    rt: &Runtime,
    root: &Path,
    source: &Path,
    cancel: &AtomicBool,
    mut progress: impl FnMut(f64),
) -> Result<Prepared> {
    let mut input = File::open(source).map_err(|e| e.to_string())?;
    let before = input.metadata().map_err(|e| e.to_string())?;
    let mut magic = vec![0; MAGIC.len()];
    input
        .read_exact(&mut magic)
        .map_err(|_| "專案包標頭不完整")?;
    if magic != MAGIC {
        return Err("不是有效的 Reelume 專案包".into());
    }
    let mut length = [0; 4];
    input.read_exact(&mut length).map_err(|e| e.to_string())?;
    let length = u32::from_be_bytes(length) as usize;
    if !(2..=16 * 1024 * 1024).contains(&length) {
        return Err("專案包標頭過大".into());
    }
    let mut bytes = vec![0; length];
    input.read_exact(&mut bytes).map_err(|e| e.to_string())?;
    let mut hash = [0; 32];
    input.read_exact(&mut hash).map_err(|e| e.to_string())?;
    if digest(&SHA256, &bytes).as_ref() != hash {
        return Err("專案設定校驗失敗".into());
    }
    let header: Header = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    header.project.validate()?;
    if header.format != "mycutpack"
        || ![1, 2].contains(&header.version)
        || header.media.len() > 20000
        || header.fonts.len() > 200
        || header.version == 1 && !header.fonts.is_empty()
    {
        return Err("專案包格式或版本不支援".into());
    }
    let ids: HashSet<_> = header.media.iter().map(|m| m.id).collect();
    let font_set: HashSet<_> = header.fonts.iter().map(|f| f.id.clone()).collect();
    if ids.len() != header.media.len()
        || !media_ids(&header.project).is_subset(&ids)
        || font_set.len() != header.fonts.len()
        || !font_ids(&header.project).is_subset(&font_set)
    {
        return Err("專案包素材或字型清單不完整".into());
    }
    if header
        .media
        .iter()
        .any(|m| m.bytes == 0 || m.bytes > 1024_u64.pow(4) || m.name.chars().count() > 300)
        || header.fonts.iter().any(|f| {
            f.bytes == 0
                || f.bytes > 32 * 1024 * 1024
                || ![".ttf", ".otf"].contains(&f.extension.as_str())
        })
    {
        return Err("專案包檔案大小或格式無效".into());
    }
    let sizes: Vec<_> = header
        .media
        .iter()
        .map(|m| m.bytes)
        .chain(header.fonts.iter().map(|f| f.bytes))
        .collect();
    let total = sizes
        .iter()
        .try_fold(0u64, |n, s| n.checked_add(*s))
        .ok_or("專案包大小溢位")?;
    if total + MAGIC.len() as u64 + 4 + length as u64 + 32 + 32 * sizes.len() as u64 != before.len()
    {
        return Err("專案包長度不符，可能損壞".into());
    }
    let dir = root
        .join("media")
        .join(format!("package-{}", Uuid::new_v4()));
    fs::create_dir(&dir).map_err(|e| e.to_string())?;
    let mut prepared = Prepared {
        project: header.project,
        media: vec![],
        fonts: vec![],
        dir,
        keep: false,
    };
    let mut mapping = HashMap::new();
    let mut done = 0;
    for (i, size) in sizes.iter().enumerate() {
        let name = if i < header.media.len() {
            &header.media[i].name
        } else {
            &header.fonts[i - header.media.len()].extension
        };
        let ext = Path::new(name)
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("ttf")
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .take(10)
            .collect::<String>();
        let path = prepared.dir.join(format!("{}.{}", Uuid::new_v4(), ext));
        let mut out = File::options()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(|e| e.to_string())?;
        let actual = copy(&mut input, &mut out, *size, cancel, &mut |n| {
            done += n;
            progress(done as f64 / total.max(1) as f64 * 0.9);
        })?;
        out.sync_all().map_err(|e| e.to_string())?;
        drop(out);
        input.read_exact(&mut hash).map_err(|e| e.to_string())?;
        if actual != hash {
            return Err("專案包素材校驗失敗".into());
        }
        if i < header.media.len() {
            let mut m = rt.probe(&path)?;
            m.name = header.media[i].name.clone();
            m.owned = true;
            mapping.insert(header.media[i].id, m.id);
            prepared.media.push(m);
        } else {
            let f = &header.fonts[i - header.media.len()];
            let id = format!(
                "custom-{}",
                hash.iter().map(|b| format!("{b:02x}")).collect::<String>()
            );
            if f.id != id {
                return Err("字型校驗 ID 不符".into());
            }
            prepared.fonts.push(path);
        }
    }
    let after = input.metadata().map_err(|e| e.to_string())?;
    if before.len() != after.len() || before.modified().ok() != after.modified().ok() {
        return Err("專案包在匯入期間變更".into());
    }
    check(cancel)?;
    let p = &mut prepared.project;
    p.id = Uuid::new_v4();
    p.name = format!("{} · 還原", p.name.chars().take(110).collect::<String>());
    p.media_ids = header.media.iter().map(|m| mapping[&m.id]).collect();
    p.logo_media_ids = p.logo_media_ids.iter().map(|id| mapping[id]).collect();
    for c in &mut p.clips {
        if let Some(id) = c.media_id {
            c.media_id = Some(mapping[&id]);
        }
    }
    p.validate()?;
    progress(1.0);
    Ok(prepared)
}
