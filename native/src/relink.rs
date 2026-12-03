//! Match missing project media under a user-selected directory.
use crate::{media::Runtime, project::Result, storage::MediaRecord};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
};

pub struct Match {
    pub original: MediaRecord,
    pub candidates: Vec<MediaRecord>,
    pub selected: Option<usize>,
}
pub struct Scan {
    pub items: Vec<Match>,
    pub unreadable: usize,
}
pub fn scan(rt: &Runtime, media: Vec<MediaRecord>, folder: &Path) -> Result<Scan> {
    let missing: Vec<_> = media.into_iter().filter(|m| !m.path.is_file()).collect();
    let name = |path: &Path| {
        path.file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase()
    };
    let names: HashSet<_> = missing.iter().map(|m| name(&m.path)).collect();
    let mut candidates: HashMap<String, Vec<MediaRecord>> = HashMap::new();
    let mut dirs = vec![folder.to_path_buf()];
    let mut unreadable = 0;
    while !names.is_empty()
        && let Some(dir) = dirs.pop()
    {
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(e) if dir == folder => return Err(format!("無法讀取資料夾：{e}")),
            Err(_) => {
                unreadable += 1;
                continue;
            }
        };
        for entry in entries {
            let Ok(entry) = entry else {
                unreadable += 1;
                continue;
            };
            let Ok(kind) = entry.file_type() else {
                unreadable += 1;
                continue;
            };
            let path = entry.path();
            if kind.is_dir() {
                dirs.push(path);
                continue;
            }
            let key = name(&path);
            if kind.is_file() && names.contains(&key) {
                match rt.probe(&path) {
                    Ok(m) => candidates.entry(key).or_default().push(m),
                    Err(_) => unreadable += 1,
                }
            }
        }
    }
    let mut items: Vec<_> = missing
        .into_iter()
        .map(|original| {
            let mut options: Vec<_> = candidates
                .get(&name(&original.path))
                .into_iter()
                .flatten()
                .filter(|m| original.kind == m.kind && (!original.has_audio || m.has_audio))
                .cloned()
                .collect();
            options.sort_by(|a, b| a.path.cmp(&b.path));
            let selected = if let [m] = options.as_slice() {
                (original.size > 0
                    && m.size == original.size
                    && m.width == original.width
                    && m.height == original.height
                    && (m.duration - original.duration).abs() < 0.05)
                    .then_some(0)
            } else {
                None
            };
            Match {
                original,
                candidates: options,
                selected,
            }
        })
        .collect();
    let mut chosen = HashMap::<PathBuf, usize>::new();
    for item in &items {
        if let Some(i) = item.selected {
            *chosen.entry(item.candidates[i].path.clone()).or_default() += 1;
        }
    }
    for item in &mut items {
        if item
            .selected
            .is_some_and(|i| chosen[&item.candidates[i].path] > 1)
        {
            item.selected = None;
        }
    }
    Ok(Scan { items, unreadable })
}
