use crate::{
    project::Result,
    workspace::{Workspace, atomic_json},
};
use serde_json::{Value, json};
use std::{fs, path::Path};
pub fn list() -> Result<Vec<Value>> {
    let mut values: Vec<Value> = serde_json::from_slice(
        &fs::read(crate::render::fonts_root().join("manifest.json")).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    let path = Workspace::default_root().join("fonts/manifest.json");
    if path.is_file() {
        let custom: Vec<Value> =
            serde_json::from_slice(&fs::read(path).map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?;
        values.extend(custom);
    }
    Ok(values)
}
pub fn import(root: &Path, path: &Path) -> Result<Value> {
    let size = fs::metadata(path).map_err(|e| e.to_string())?.len();
    if size > 32 * 1024 * 1024 {
        return Err("字型檔案不得超過 32 MB".into());
    }
    let data = fs::read(path).map_err(|e| e.to_string())?;
    let mut db = resvg::usvg::fontdb::Database::new();
    db.load_font_data(data.clone());
    let face = db.faces().next().ok_or("檔案不是有效的 TTF／OTF 字型")?;
    let family = face.families.first().ok_or("字型缺少名稱")?.0.clone();
    let dir = root.join("fonts");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let manifest = dir.join("manifest.json");
    let mut fonts: Vec<Value> = if manifest.exists() {
        serde_json::from_slice(&fs::read(&manifest).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?
    } else {
        vec![]
    };
    let hash = ring::digest::digest(&ring::digest::SHA256, &data);
    let id = format!(
        "custom-{}",
        hash.as_ref()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>()
    );
    if let Some(existing) = fonts.iter().find(|f| f["id"] == id) {
        return Ok(existing.clone());
    }
    if fonts.len() >= 200 {
        return Err("最多可匯入 200 款自訂字型".into());
    }
    let file = dir.join(format!("{id}.ttf"));
    fs::write(&file, data).map_err(|e| e.to_string())?;
    let record = json!({"id":id,"family":family,"label":family,"file":file,"custom":true});
    fonts.push(record.clone());
    if let Err(e) = atomic_json(&manifest, &fonts) {
        let _ = fs::remove_file(file);
        return Err(e);
    }
    Ok(record)
}
pub fn remove(w: &Workspace, id: &str) -> Result<()> {
    let path = w.root.join("fonts/manifest.json");
    let mut fonts: Vec<Value> =
        serde_json::from_slice(&fs::read(&path).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
    let entry = fonts
        .iter()
        .find(|f| f["id"] == id)
        .cloned()
        .ok_or("找不到自訂字型")?;
    for trash in [false, true] {
        for p in w.list(trash)? {
            if p.clips
                .iter()
                .any(|c| c.extra.get("fontId").is_some_and(|v| v == id))
            {
                return Err(format!("專案「{}」仍使用此字型", p.name));
            }
            for (_, snapshot) in w.snapshots(p.id)? {
                if snapshot
                    .clips
                    .iter()
                    .any(|c| c.extra.get("fontId").is_some_and(|v| v == id))
                {
                    return Err("專案快照仍使用此字型".into());
                }
            }
        }
    }
    if w.preferences
        .text_style
        .get("fontId")
        .is_some_and(|v| v == id)
    {
        return Err("預設字幕樣式仍使用此字型，請先選擇其他字型".into());
    }
    fonts.retain(|f| f["id"] != id);
    atomic_json(&path, &fonts)?;
    if let Some(file) = entry["file"].as_str() {
        let file = std::path::PathBuf::from(file);
        if file.parent() == Some(w.root.join("fonts").as_path()) {
            fs::remove_file(file).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}
