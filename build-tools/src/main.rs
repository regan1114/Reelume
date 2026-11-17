use ring::digest::{Context, SHA256};
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    env,
    error::Error,
    fs,
    io::Read,
    path::{Component, Path, PathBuf},
    process::Command,
};
type Result<T> = std::result::Result<T, Box<dyn Error>>;
fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .into()
}
fn platform() -> &'static str {
    if cfg!(target_arch = "aarch64") {
        "darwin-arm64"
    } else {
        "darwin-x64"
    }
}
fn target() -> &'static str {
    if cfg!(target_arch = "aarch64") {
        "aarch64-apple-darwin"
    } else {
        "x86_64-apple-darwin"
    }
}
fn read_json(path: &Path) -> Result<Value> {
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}
fn sha256(path: &Path) -> Result<String> {
    let mut file = fs::File::open(path)?;
    let mut hash = Context::new(&SHA256);
    let mut chunk = [0u8; 65536];
    loop {
        let n = file.read(&mut chunk)?;
        if n == 0 {
            break;
        }
        hash.update(&chunk[..n]);
    }
    Ok(hash
        .finish()
        .as_ref()
        .iter()
        .map(|v| format!("{v:02x}"))
        .collect())
}
fn checked_path(base: &Path, relative: &str) -> Result<PathBuf> {
    let relative = Path::new(relative);
    if relative.as_os_str().is_empty()
        || relative
            .components()
            .any(|c| !matches!(c, Component::Normal(_)))
    {
        return Err("Invalid resource path".into());
    }
    Ok(base.join(relative))
}
fn verify(base: &Path, name: &str, hash: &str) -> Result<()> {
    let path = checked_path(base, name)?;
    if sha256(&path)? != hash {
        return Err(format!("Resource checksum mismatch: {}", path.display()).into());
    }
    Ok(())
}
fn check_resources() -> Result<()> {
    let assets = root().join("resources");
    let fonts = assets.join("fonts");
    for f in read_json(&fonts.join("manifest.json"))?
        .as_array()
        .ok_or("Invalid font manifest")?
    {
        verify(
            &fonts,
            f["file"].as_str().ok_or("Missing font filename")?,
            f["sha256"].as_str().ok_or("Missing font hash")?,
        )?;
    }
    let runtime = assets.join("runtime").join(platform());
    for f in read_json(&runtime.join("manifest.json"))?["files"]
        .as_array()
        .ok_or("Invalid runtime manifest")?
    {
        verify(
            &runtime,
            f["file"].as_str().ok_or("Missing runtime filename")?,
            f["sha256"].as_str().ok_or("Missing runtime hash")?,
        )?;
    }
    let speech = read_json(&assets.join("speech/manifest.json"))?;
    verify(
        &assets.join("speech"),
        speech["model"].as_str().ok_or("Missing speech model")?,
        speech["modelSha256"]
            .as_str()
            .ok_or("Missing speech hash")?,
    )?;
    for group in ["lyrics-alignment", "vocal-separation"] {
        let models = assets.join(group).join("models");
        for m in read_json(&models.join("manifest.json"))?["models"]
            .as_array()
            .ok_or("Invalid model manifest")?
        {
            verify(
                &models,
                m["file"].as_str().ok_or("Missing model filename")?,
                m["sha256"].as_str().ok_or("Missing model hash")?,
            )?;
        }
    }
    for (group, name) in [
        ("speech", "whisper-cli"),
        ("vocal-separation", "mycut-vocals/mycut-vocals"),
        ("lyrics-alignment", "mycut-aligner/mycut-aligner"),
    ] {
        let path = assets.join(group).join(platform()).join(name);
        if !path.is_file() {
            return Err(format!("Missing engine: {}", path.display()).into());
        }
    }
    println!(
        "Fonts, runtime checksums, models and {} engines verified",
        platform()
    );
    Ok(())
}
fn walk(path: &Path, files: &mut Vec<PathBuf>) -> Result<()> {
    for entry in fs::read_dir(path)? {
        let path = entry?.path();
        files.push(path.clone());
        if fs::symlink_metadata(&path)?.is_dir() {
            walk(&path, files)?;
        }
    }
    Ok(())
}
fn checked_run(command: &mut Command) -> Result<()> {
    let result = command.output()?;
    if !result.status.success() {
        return Err(format!(
            "Command failed: {:?}\n{}",
            command,
            String::from_utf8_lossy(&result.stderr)
        )
        .into());
    }
    Ok(())
}
fn licenses(output: &Path) -> Result<()> {
    fs::create_dir_all(output)?;
    let result = Command::new(env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
        .current_dir(root())
        .args([
            "metadata",
            "--offline",
            "--locked",
            "--format-version",
            "1",
            "--filter-platform",
            target(),
        ])
        .output()?;
    if !result.status.success() {
        return Err(String::from_utf8_lossy(&result.stderr).into_owned().into());
    }
    let metadata: Value = serde_json::from_slice(&result.stdout)?;
    let mut notes = String::from(
        "# Rust dependency notices\n\nResolved dependency license declarations and original upstream notices.\n\n",
    );
    for package in metadata["packages"]
        .as_array()
        .ok_or("Invalid Cargo metadata")?
    {
        if package["source"].is_null() {
            continue;
        }
        let name = package["name"].as_str().ok_or("Missing package name")?;
        let version = package["version"]
            .as_str()
            .ok_or("Missing package version")?;
        notes.push_str(&format!(
            "- {name}-{version}: {}\n",
            package["license"].as_str().unwrap_or("see upstream notice")
        ));
        let directory = Path::new(
            package["manifest_path"]
                .as_str()
                .ok_or("Missing manifest path")?,
        )
        .parent()
        .unwrap();
        let mut files: HashSet<PathBuf> = HashSet::new();
        for entry in fs::read_dir(directory)? {
            let path = entry?.path();
            let name = path.file_name().unwrap().to_string_lossy();
            if ["LICENSE", "LICENCE", "COPYING", "NOTICE"]
                .iter()
                .any(|prefix| name.starts_with(prefix))
                && path.is_file()
            {
                files.insert(path);
            }
        }
        if let Some(file) = package["license_file"].as_str() {
            files.insert(directory.join(file));
        }
        for file in files.into_iter().filter(|f| f.is_file()) {
            let destination = output.join(format!("{name}-{version}"));
            fs::create_dir_all(&destination)?;
            fs::copy(&file, destination.join(file.file_name().unwrap()))?;
        }
    }
    fs::write(output.join("README.md"), notes)?;
    Ok(())
}
fn sign_engines(directory: &Path) -> Result<()> {
    let base = directory.canonicalize()?;
    let mut files = vec![];
    walk(&base, &mut files)?;
    files.sort();
    let mut seen = HashSet::new();
    for path in &files {
        if !path.is_file() {
            continue;
        }
        let real = path.canonicalize()?;
        if !real.starts_with(&base) {
            return Err(format!("Engine link leaves bundle: {}", path.display()).into());
        }
        if !seen.insert(real.clone()) {
            continue;
        }
        let mut magic = [0u8; 4];
        if fs::File::open(&real)?.read_exact(&mut magic).is_err() {
            continue;
        }
        if [
            [0xfe, 0xed, 0xfa, 0xce],
            [0xce, 0xfa, 0xed, 0xfe],
            [0xfe, 0xed, 0xfa, 0xcf],
            [0xcf, 0xfa, 0xed, 0xfe],
            [0xca, 0xfe, 0xba, 0xbe],
            [0xbe, 0xba, 0xfe, 0xca],
        ]
        .contains(&magic)
        {
            checked_run(
                Command::new("codesign")
                    .args(["--force", "--sign", "-"])
                    .arg(real),
            )?;
        }
    }
    let mut frameworks: Vec<_> = files
        .iter()
        .filter(|p| p.is_dir() && p.extension().is_some_and(|e| e == "framework"))
        .collect();
    frameworks.sort_by_key(|p| std::cmp::Reverse(p.components().count()));
    for path in frameworks {
        checked_run(
            Command::new("codesign")
                .args(["--force", "--sign", "-"])
                .arg(path),
        )?;
    }
    println!("Checked {} engine resource files for signing", seen.len());
    Ok(())
}
fn runtime_manifest(directory: &Path) -> Result<()> {
    let previous = read_json(&directory.join("manifest.json")).unwrap_or(Value::Null);
    let mut files = vec![];
    for name in ["ffmpeg", "ffprobe"] {
        let path = directory.join(name);
        let output = Command::new(&path).arg("-version").output()?;
        if !output.status.success() {
            return Err(format!("Cannot execute {name}").into());
        }
        let source = previous["files"]
            .as_array()
            .and_then(|v| v.iter().find(|f| f["file"] == name))
            .and_then(|f| f["source"].as_str())
            .unwrap_or("Restored from supplied Reelume app");
        files.push(json!({"file":name,"bytes":fs::metadata(&path)?.len(),"sha256":sha256(&path)?,"version":String::from_utf8_lossy(&output.stdout).lines().next().unwrap_or(""),"source":source}));
    }
    fs::write(
        directory.join("manifest.json"),
        serde_json::to_vec_pretty(&json!({"platform":platform(),"files":files}))?,
    )?;
    Ok(())
}
fn restore(app: &Path) -> Result<()> {
    let source = app.join("Contents/Resources").canonicalize()?;
    let mut paths = vec![];
    walk(&source, &mut paths)?;
    for path in paths {
        if !path.canonicalize()?.starts_with(&source) {
            return Err("App contains an external resource symlink".into());
        }
    }
    let assets = root().join("resources");
    for (from, to) in [
        ("fonts".to_owned(), assets.join("fonts")),
        ("runtime".into(), assets.join("runtime").join(platform())),
        ("engines/speech".into(), assets.join("speech")),
        (
            "engines/vocal-separation".into(),
            assets.join("vocal-separation"),
        ),
        (
            "engines/lyrics-alignment".into(),
            assets.join("lyrics-alignment"),
        ),
    ] {
        let from = source.join(from);
        if !from.is_dir() {
            return Err(format!("Missing app resources: {}", from.display()).into());
        }
        fs::create_dir_all(&to)?;
        checked_run(
            Command::new("rsync")
                .arg("-a")
                .arg(format!("{}/", from.display()))
                .arg(format!("{}/", to.display())),
        )?;
    }
    runtime_manifest(&assets.join("runtime").join(platform()))?;
    check_resources()
}
fn main() {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let path = args.get(1).map(PathBuf::from);
    let result=match args.first().and_then(|s|s.to_str()) {
        Some("check-resources")=>check_resources(),
        Some("licenses")=>path.ok_or("Missing license destination".into()).and_then(|p|licenses(&p)),
        Some("sign-engines")=>path.ok_or("Missing engine directory".into()).and_then(|p|sign_engines(&p)),
        Some("runtime-manifest")=>path.ok_or("Missing runtime directory".into()).and_then(|p|runtime_manifest(&p)),
        Some("restore-resources")=>path.ok_or("Missing App path".into()).and_then(|p|restore(&p)),
        _=>Err("Usage: reelume-build check-resources | licenses DIR | sign-engines DIR | runtime-manifest DIR | restore-resources APP".into()),
    };
    if let Err(e) = result {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resource_hashes_and_paths_are_checked() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("asset"), b"abc").unwrap();
        let hash = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        verify(dir.path(), "asset", hash).unwrap();
        assert!(verify(dir.path(), "asset", "bad").is_err());
        for name in ["../asset", "/tmp/asset", ""] {
            assert!(checked_path(dir.path(), name).is_err());
        }
        fs::write(dir.path().join("asset"), b"changed").unwrap();
        assert!(verify(dir.path(), "asset", hash).is_err());
    }
}
