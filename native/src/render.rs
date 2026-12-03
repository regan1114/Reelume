use crate::raster::{Rasterizer, has_karaoke};
use crate::{
    editing::{number, text},
    media::Runtime,
    project::{Clip, Project, Result},
    storage::MediaRecord,
};
use serde_json::Value;
use std::{
    fs,
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};
use uuid::Uuid;

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct ExportSettings {
    pub resolution: u32,
    pub high_quality: bool,
    #[serde(default)]
    pub hardware: bool,
}
impl Default for ExportSettings {
    fn default() -> Self {
        Self {
            resolution: 1080,
            high_quality: false,
            hardware: false,
        }
    }
}
pub(crate) fn encoding_args(settings: &ExportSettings) -> Vec<String> {
    if settings.hardware {
        let bitrate = match (settings.resolution, settings.high_quality) {
            (2160, true) => "50M",
            (2160, false) => "35M",
            (_, true) => "16M",
            _ => "10M",
        };
        [
            "-c:v",
            "h264_videotoolbox",
            "-b:v",
            bitrate,
            "-allow_sw",
            "1",
        ]
        .map(String::from)
        .to_vec()
    } else {
        [
            "-c:v",
            "libx264",
            "-preset",
            "fast",
            "-crf",
            if settings.high_quality { "18" } else { "23" },
        ]
        .map(String::from)
        .to_vec()
    }
}
fn n(x: f64) -> String {
    format!("{x:.8}")
}
fn flag(c: &Clip, k: &str) -> bool {
    c.extra.get(k).and_then(Value::as_bool).unwrap_or(false)
}
fn audio_volume_filters(c: &Clip, elapsed: f64, fps: f64) -> String {
    let gain = c
        .extra
        .get("loudness")
        .and_then(|v| v["gainDb"].as_f64())
        .unwrap_or(0.0);
    let mut filters = format!("volume={}", n(c.volume * 10f64.powf(gain / 20.0)));
    if let Ok(points) = crate::volume::read(c)
        && !points.is_empty()
    {
        let time = format!("({:.9}+t*{:.9})", c.source_in + elapsed * c.speed, c.speed);
        let gain = crate::volume::expression(&points, &time);
        filters += &format!(",asetpts=PTS-STARTPTS,aeval=exprs='val(ch)*{gain}':c=same");
    }
    let fade_in = crate::editing::audio_fade_frames(c, "audioFadeIn") / fps;
    let fade_out = crate::editing::audio_fade_frames(c, "audioFadeOut") / fps;
    if fade_in > 0.0 || fade_out > 0.0 {
        // Keep fades on clip time when a preview/export segment starts partway through it.
        filters += &format!(",asetpts=PTS-STARTPTS+{}/TB", n(elapsed));
        if fade_in > 0.0 {
            filters += &format!(",afade=t=in:st=0:d={}:curve=hsin", n(fade_in));
        }
        if fade_out > 0.0 {
            filters += &format!(
                ",afade=t=out:st={}:d={}:curve=hsin",
                n(c.duration as f64 / fps - fade_out),
                n(fade_out)
            );
        }
        filters += ",asetpts=PTS-STARTPTS";
    }
    filters
}
fn hex(s: &str) -> Result<&str> {
    if s.len() == 7 && s.starts_with('#') && s[1..].bytes().all(|b| b.is_ascii_hexdigit()) {
        Ok(s)
    } else {
        Err("無效色彩".into())
    }
}
pub fn output_size(p: &Project, resolution: u32) -> Result<(u32, u32)> {
    if ![360, 720, 1080, 2160].contains(&resolution) {
        return Err("不支援的輸出解析度".into());
    }
    let ratio = resolution as f64 / p.width.min(p.height) as f64;
    let size = (
        ((p.width as f64 * ratio / 2.0).round() * 2.0) as u32,
        ((p.height as f64 * ratio / 2.0).round() * 2.0) as u32,
    );
    if size.0 < 2 || size.1 < 2 || size.0 > 8192 || size.1 > 8192 {
        return Err("輸出尺寸超出支援範圍（每邊 2–8192 像素）".into());
    }
    Ok(size)
}
pub fn segments(p: &Project) -> Vec<(u64, u64)> {
    let mut marks = std::collections::BTreeSet::from([0, p.end()]);
    for f in (0..p.end()).step_by((p.fps * 10) as usize) {
        marks.insert(f);
    }
    for c in &p.clips {
        marks.insert(c.start);
        marks.insert(c.start + c.duration);
    }
    let marks: Vec<_> = marks.into_iter().collect();
    marks.windows(2).map(|v| (v[0], v[1])).collect()
}
pub fn key_expression(c: &Clip, prop: &str, time: &str, fps: u32) -> String {
    let default = if prop == "scale" || prop == "opacity" {
        1.0
    } else {
        0.0
    };
    let Some(keys) = c.extra.get("keyframes").and_then(Value::as_array) else {
        return n(number(c, prop, default));
    };
    let mut keys: Vec<_> = keys
        .iter()
        .filter(|k| k["frame"].as_u64().is_some())
        .collect();
    keys.sort_by_key(|k| k["frame"].as_u64().unwrap());
    let Some(last) = keys.last() else {
        return n(number(c, prop, default));
    };
    let mut expression = n(last[prop].as_f64().unwrap_or(default));
    for pair in keys.windows(2).rev() {
        let (a, b) = (pair[0], pair[1]);
        let (af, bf) = (a["frame"].as_u64().unwrap(), b["frame"].as_u64().unwrap());
        if af == bf {
            continue;
        }
        let t = format!(
            "clip(({time}-{})/{},0,1)",
            n(af as f64 / fps as f64),
            n((bf - af) as f64 / fps as f64)
        );
        let mode = a["easing"].as_str().unwrap_or("linear");
        let curve = |x: f64| match mode {
            "ease-in" => x * x,
            "ease-out" => 1.0 - (1.0 - x).powi(2),
            "ease-in-out" => x * x * (3.0 - 2.0 * x),
            _ => x,
        };
        let lo = a["easingRange"][0].as_f64().unwrap_or(0.0);
        let hi = a["easingRange"][1].as_f64().unwrap_or(1.0);
        let span = curve(hi) - curve(lo);
        let progress = if mode == "linear" || span <= 1e-12 {
            t
        } else {
            let x = format!("({}+{}*({t}))", n(lo), n(hi - lo));
            let v = match mode {
                "ease-in" => format!("pow({x},2)"),
                "ease-out" => format!("(1-pow(1-{x},2))"),
                _ => format!("(pow({x},2)*(3-2*{x}))"),
            };
            format!("(({v}-{})/{})", n(curve(lo)), n(span))
        };
        let av = a[prop].as_f64().unwrap_or(default);
        let bv = b[prop].as_f64().unwrap_or(default);
        expression = format!(
            "if(lt({time},{}),{}+({})*({progress}),{expression})",
            n(bf as f64 / fps as f64),
            n(av),
            n(bv - av)
        );
    }
    expression
}
pub fn tempo(mut speed: f64) -> String {
    let mut v = vec![];
    while speed < 0.5 {
        v.push("atempo=0.5".into());
        speed /= 0.5;
    }
    while speed > 2.0 {
        v.push("atempo=2".into());
        speed /= 2.0;
    }
    v.push(format!("atempo={}", n(speed)));
    v.join(",")
}
pub fn fonts_root() -> PathBuf {
    if let Some(path) = std::env::var_os("REELUME_NATIVE_FONTS_DIR") {
        return path.into();
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(root) = exe.parent().and_then(Path::parent) {
            let p = root.join("Resources/fonts");
            if p.is_dir() {
                return p;
            }
        }
    }
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("resources/fonts")
}
pub fn validate_export(p: &Project, media: &[MediaRecord]) -> Result<()> {
    validate_export_range(p, media, 0, p.end())
}
pub fn validate_export_range(p: &Project, media: &[MediaRecord], from: u64, to: u64) -> Result<()> {
    p.validate()?;
    if p.end() == 0 {
        return Err("請先加入片段".into());
    }
    if from >= to || to > p.end() {
        return Err("時間區段無效".into());
    }
    for c in &p.clips {
        if c.start >= to
            || c.start + c.duration <= from
            || p.tracks.iter().any(|t| t.id == c.track_id && t.hidden)
        {
            continue;
        }
        if let Some(id) = c.media_id {
            let m = media
                .iter()
                .find(|m| m.id == id)
                .ok_or_else(|| format!("找不到素材：{}", c.name))?;
            if !m.path.is_file() {
                return Err(format!("素材已移動或遺失：{}", m.path.display()));
            }
        }
    }
    Ok(())
}
pub(crate) fn run(
    rt: &Runtime,
    args: &[String],
    dir: &Path,
    cancel: &AtomicBool,
    duration: f64,
    progress: &mut impl FnMut(f64),
) -> Result<()> {
    if cancel.load(Ordering::Relaxed) {
        return Err("已取消匯出".into());
    }
    let log = fs::File::create(dir.join("ffmpeg.log")).map_err(|e| e.to_string())?;
    let mut child = Command::new(&rt.ffmpeg)
        .current_dir(dir)
        .args(["-hide_banner", "-nostdin", "-loglevel", "error", "-y"])
        .args(args)
        .stdout(Stdio::piped())
        .stderr(log)
        .spawn()
        .map_err(|e| format!("無法啟動 FFmpeg：{e}"))?;
    let output = child.stdout.take().unwrap();
    let micros = Arc::new(AtomicU64::new(0));
    let dest = micros.clone();
    let reader = std::thread::spawn(move || {
        for line in BufReader::new(output)
            .lines()
            .map_while(std::result::Result::ok)
        {
            if let Some(s) = line.strip_prefix("out_time_us=") {
                if let Ok(v) = s.parse() {
                    dest.store(v, Ordering::Relaxed);
                }
            }
        }
    });
    let status = loop {
        if cancel.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            let _ = reader.join();
            return Err("已取消匯出".into());
        }
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) => {}
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = reader.join();
                return Err(e.to_string());
            }
        }
        progress((micros.load(Ordering::Relaxed) as f64 / 1e6 / duration).clamp(0.0, 0.99));
        std::thread::sleep(Duration::from_millis(40));
    };
    let _ = reader.join();
    if !status.success() {
        let log = fs::read_to_string(dir.join("ffmpeg.log")).unwrap_or_default();
        return Err(log
            .chars()
            .rev()
            .take(4000)
            .collect::<String>()
            .chars()
            .rev()
            .collect());
    }
    progress(1.0);
    Ok(())
}
fn render_segment(
    rt: &Runtime,
    p: &Project,
    media: &[MediaRecord],
    raster: &Rasterizer,
    settings: &ExportSettings,
    from: u64,
    to: u64,
    dir: &Path,
    dest: &str,
    cancel: &AtomicBool,
    progress: &mut impl FnMut(f64),
) -> Result<()> {
    let (w, h) = output_size(p, settings.resolution)?;
    let fps = p.fps as f64;
    let dur = (to - from) as f64 / fps;
    let background = hex(p
        .extra
        .get("background")
        .and_then(Value::as_str)
        .unwrap_or("#101418"))?;
    let mut args = vec![
        "-filter_complex_threads".into(),
        "2".into(),
        "-f".into(),
        "lavfi".into(),
        "-i".into(),
        format!("color=c={background}:s={w}x{h}:r={}:d={dur}", p.fps),
        "-f".into(),
        "lavfi".into(),
        "-i".into(),
        "anullsrc=r=48000:cl=stereo".into(),
    ];
    let mut filters = vec![
        "[0:v]format=yuv420p[base0]".into(),
        format!(
            "[1:a]atrim=end_sample={},asetpts=PTS-STARTPTS[silence]",
            (dur * 48000.0).round()
        ),
    ];
    let mut audio = vec!["[silence]".to_string()];
    let mut layer = 0;
    let mut idx = 2;
    let clips: Vec<_> = p
        .tracks
        .iter()
        .rev()
        .filter(|t| !t.hidden)
        .flat_map(|t| {
            p.clips
                .iter()
                .filter(move |c| {
                    c.track_id == t.id
                        && c.kind != "effect"
                        && c.start < to
                        && c.start + c.duration > from
                })
                .map(move |c| (t, c))
        })
        .collect();
    if clips.len() > 32 {
        return Err("同時疊加片段超過 32 個".into());
    }
    let mut sequences = vec![];
    for (track, c) in clips {
        if cancel.load(Ordering::Relaxed) {
            return Err("已取消匯出".into());
        }
        let start = from.max(c.start);
        let end = to.min(c.start + c.duration);
        let length = (end - start) as f64 / fps;
        let delay = (start - from) as f64 / fps;
        let elapsed = (start - c.start) as f64 / fps;
        let animated = has_karaoke(c);
        let (file, has_audio) = if animated {
            let folder = format!("karaoke-{}-{from}", c.id);
            let sequence = dir.join(&folder);
            fs::create_dir_all(&sequence).map_err(|e| e.to_string())?;
            let frame = raster.prepare(c, w, h, p.width)?;
            for f in start..end {
                if cancel.load(Ordering::Relaxed) {
                    return Err("已取消匯出".into());
                }
                frame.save(&sequence.join(format!("{:06}.png", f - start)), f - c.start)?;
            }
            sequences.push(sequence);
            (format!("{folder}/%06d.png"), false)
        } else if c.kind == "text" || c.kind == "shape" {
            let file = format!("{}.png", c.id);
            if !dir.join(&file).exists() {
                raster.render(c, w, h, p.width, &dir.join(&file))?;
            }
            (file, false)
        } else {
            let m = media
                .iter()
                .find(|m| Some(m.id) == c.media_id)
                .ok_or("找不到素材")?;
            (m.path.to_string_lossy().into_owned(), m.has_audio)
        };
        if animated {
            args.extend([
                "-framerate".into(),
                p.fps.to_string(),
                "-t".into(),
                n(length),
                "-i".into(),
                file,
            ]);
        } else if ["image", "text", "shape"].contains(&c.kind.as_str()) {
            args.extend([
                "-loop".into(),
                "1".into(),
                "-framerate".into(),
                p.fps.to_string(),
                "-t".into(),
                n(length),
                "-i".into(),
                file,
            ]);
        } else {
            args.extend([
                "-ss".into(),
                n(c.source_in + elapsed * c.speed),
                "-t".into(),
                n((length * c.speed).max(0.5)),
                "-i".into(),
                file,
            ]);
        }
        if c.kind != "audio" {
            let t = format!("(t+{})", n(elapsed));
            let big_t = format!("(T+{})", n(elapsed));
            let mut chain = vec![
                format!(
                    "setpts=(PTS-STARTPTS)/{}",
                    n(if ["image", "text", "shape"].contains(&c.kind.as_str()) {
                        1.0
                    } else {
                        c.speed
                    })
                ),
                format!("fps={}", p.fps),
                format!("trim=duration={}", n(length)),
            ];
            let crop = number(c, "crop", 0.0);
            if crop > 0.0 {
                chain.push(format!(
                    "crop=iw*{}:ih*{}",
                    n(1.0 - 2.0 * crop),
                    n(1.0 - 2.0 * crop)
                ));
            }
            if flag(c, "flipX") {
                chain.push("hflip".into());
            }
            if flag(c, "flipY") {
                chain.push("vflip".into());
            }
            let cover = text(c, "fit", "contain") == "cover";
            chain.push(format!(
                "scale={w}:{h}:force_original_aspect_ratio={}:flags=bicubic",
                if cover { "increase" } else { "decrease" }
            ));
            if cover {
                chain.push(format!("crop={w}:{h}"));
            }
            if number(c, "brightness", 0.0) != 0.0
                || number(c, "contrast", 1.0) != 1.0
                || number(c, "saturation", 1.0) != 1.0
            {
                chain.push(format!(
                    "eq=brightness={}:contrast={}:saturation={}",
                    n(number(c, "brightness", 0.0)),
                    n(number(c, "contrast", 1.0)),
                    n(number(c, "saturation", 1.0))
                ));
            }
            let blur = number(c, "blur", 0.0);
            if blur > 0.0 {
                chain.push(format!(
                    "gblur=sigma={}",
                    n(blur * w as f64 / p.width as f64)
                ));
            }
            chain.push("format=rgba".into());
            if flag(c, "chroma") {
                chain.push(format!(
                    "colorkey={}:{}:0.08",
                    hex(text(c, "chromaColor", "#00ff00"))?,
                    n(number(c, "chromaSimilarity", 0.15))
                ));
            }
            chain.push(format!("pad={w}:{h}:(ow-iw)/2:(oh-ih)/2:color=black@0"));
            let rotation = number(c, "rotation", 0.0).to_radians();
            if rotation != 0.0 {
                chain.push(format!(
                    "rotate={rotation}:ow=rotw({rotation}):oh=roth({rotation}):c=black@0"
                ));
            }
            let scale = key_expression(c, "scale", &t, p.fps);
            chain.push(format!("scale=w='max(2,trunc(iw*({scale})/2)*2)':h='max(2,trunc(ih*({scale})/2)*2)':eval=frame:flags=bicubic"));
            let mut opacity = key_expression(c, "opacity", &big_t, p.fps);
            let fi = number(c, "fadeIn", 0.0);
            let fo = number(c, "fadeOut", 0.0);
            if fi > 0.0 {
                opacity += &format!("*clip({big_t}/{},0,1)", n(fi / fps));
            }
            if fo > 0.0 {
                opacity += &format!(
                    "*clip(({}-{big_t})/{},0,1)",
                    n(c.duration as f64 / fps),
                    n(fo / fps)
                );
            }
            if fi > 0.0
                || fo > 0.0
                || c.extra
                    .get("keyframes")
                    .and_then(Value::as_array)
                    .is_some_and(|v| !v.is_empty())
            {
                chain.push(format!(
                    "geq=r='r(X,Y)':g='g(X,Y)':b='b(X,Y)':a='alpha(X,Y)*({opacity})'"
                ));
            } else {
                chain.push(format!(
                    "colorchannelmixer=aa={}",
                    n(number(c, "opacity", 1.0))
                ));
            }
            chain.push(format!("setpts=PTS+{}/TB", n(delay)));
            filters.push(format!("[{idx}:v]{}[v{idx}]", chain.join(",")));
            let local = format!("(t+{})", n((from as f64 - c.start as f64) / fps));
            let x = key_expression(c, "x", &local, p.fps);
            let y = key_expression(c, "y", &local, p.fps);
            filters.push(format!("[base{layer}][v{idx}]overlay=x='(W-w)/2+W*({x})':y='(H-h)/2+H*({y})':eof_action=pass:enable='gte(t,{})*lt(t,{})':format=auto[base{}]",n(delay),n(delay+length),layer+1));
            layer += 1;
        }
        if has_audio && !track.muted && c.volume > 0.0 {
            let volume = audio_volume_filters(c, elapsed, fps);
            filters.push(format!("[{idx}:a]asetpts=PTS-STARTPTS,{},aresample=48000,aformat=sample_fmts=fltp:channel_layouts=stereo,atrim=duration={},{}{volume},adelay={}S:all=1[a{idx}]",tempo(c.speed),n(length),if flag(c,"denoise"){"afftdn=nf=-25,"}else{""},(delay*48000.0).round()));
            audio.push(format!("[a{idx}]"));
        }
        idx += 1;
    }
    filters.push(format!("[base{layer}]format=yuv420p[vout]"));
    filters.push(format!("{}amix=inputs={}:duration=first:dropout_transition=0:normalize=0,alimiter=limit=0.98:latency=1,apad,atrim=end_sample={}[aout]",audio.join(""),audio.len(),(dur*48000.0).round()));
    fs::write(dir.join("graph.txt"), filters.join(";\n")).map_err(|e| e.to_string())?;
    if crate::effects::has_effects(p, from, to) {
        let result = crate::effect_render::render(
            rt, p, media, settings, from, to, dir, dest, &args, cancel, progress,
        );
        for sequence in sequences {
            let _ = fs::remove_dir_all(sequence);
        }
        return result;
    }
    args.extend(
        [
            "-filter_complex_script",
            "graph.txt",
            "-map",
            "[vout]",
            "-map",
            "[aout]",
            "-threads",
            "2",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "pcm_s16le",
            "-ar",
            "48000",
            "-ac",
            "2",
            "-progress",
            "pipe:1",
            "-nostats",
            "-t",
        ]
        .map(String::from),
    );
    args.extend([n(dur)]);
    args.extend(encoding_args(settings));
    args.push(dest.into());
    let result = run(rt, &args, dir, cancel, dur, progress);
    for sequence in sequences {
        let _ = fs::remove_dir_all(sequence);
    }
    result
}
/// Work files and final temporary output stay beside the destination, so publication is atomic.
pub fn export(
    rt: &Runtime,
    p: &Project,
    media: &[MediaRecord],
    settings: &ExportSettings,
    destination: &Path,
    cancel: &AtomicBool,
    progress: impl FnMut(f64),
) -> Result<()> {
    export_range(
        rt,
        p,
        media,
        settings,
        destination,
        0,
        p.end(),
        cancel,
        progress,
    )
}

pub fn export_range(
    rt: &Runtime,
    p: &Project,
    media: &[MediaRecord],
    settings: &ExportSettings,
    destination: &Path,
    range_from: u64,
    range_to: u64,
    cancel: &AtomicBool,
    progress: impl FnMut(f64),
) -> Result<()> {
    render_range(
        rt,
        p,
        media,
        settings,
        destination,
        range_from,
        range_to,
        None,
        cancel,
        progress,
    )
}
pub fn export_resumable(
    rt: &Runtime,
    p: &Project,
    media: &[MediaRecord],
    settings: &ExportSettings,
    destination: &Path,
    work: &Path,
    cancel: &AtomicBool,
    progress: impl FnMut(f64),
) -> Result<()> {
    render_range(
        rt,
        p,
        media,
        settings,
        destination,
        0,
        p.end(),
        Some(work),
        cancel,
        progress,
    )
}
pub(crate) fn render_range(
    rt: &Runtime,
    p: &Project,
    media: &[MediaRecord],
    settings: &ExportSettings,
    destination: &Path,
    range_from: u64,
    range_to: u64,
    work: Option<&Path>,
    cancel: &AtomicBool,
    mut progress: impl FnMut(f64),
) -> Result<()> {
    validate_export_range(p, media, range_from, range_to)?;
    output_size(p, settings.resolution)?;
    let parent = destination.parent().ok_or("無效匯出路徑")?;
    if let Ok(dest) = destination.canonicalize() {
        if media
            .iter()
            .any(|m| m.path.canonicalize().ok().as_ref() == Some(&dest))
        {
            return Err("匯出位置不能覆蓋來源素材".into());
        }
    }

    let dir = work
        .map(Path::to_path_buf)
        .unwrap_or_else(|| parent.join(format!(".reelume-export-{}", Uuid::new_v4())));
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let result = (|| {
        let raster = Rasterizer::shared()?;
        let plan: Vec<_> = segments(p)
            .into_iter()
            .filter(|(from, to)| *from < range_to && *to > range_from)
            .map(|(from, to)| (from.max(range_from), to.min(range_to)))
            .collect();
        let mut list = String::new();
        for (i, (from, to)) in plan.iter().enumerate() {
            let filename = format!("segment-v2-{i}.mov");
            let expected = (*to - *from) as f64 / p.fps as f64;
            let reusable = work.is_some()
                && dir.join(&filename).is_file()
                && rt.probe(&dir.join(&filename)).is_ok_and(|m| {
                    m.has_audio
                        && (m.duration - expected).abs() < 0.05
                        && output_size(p, settings.resolution).ok() == Some((m.width, m.height))
                });
            if !reusable {
                let partial = format!("segment-v2-{i}.partial.mov");
                render_segment(
                    rt,
                    p,
                    media,
                    &raster,
                    settings,
                    *from,
                    *to,
                    &dir,
                    &partial,
                    cancel,
                    &mut |v| {
                        progress(
                            0.95 * ((*from - range_from) as f64 + v * (to - from) as f64)
                                / (range_to - range_from) as f64,
                        )
                    },
                )?;
                fs::rename(dir.join(partial), dir.join(&filename)).map_err(|e| e.to_string())?;
            }
            progress(0.95 * (*to - range_from) as f64 / (range_to - range_from) as f64);
            list += &format!("file '{filename}'\n");
        }
        fs::write(dir.join("segments.txt"), list).map_err(|e| e.to_string())?;
        let args = [
            "-f",
            "concat",
            "-safe",
            "0",
            "-i",
            "segments.txt",
            "-c:v",
            "copy",
            "-c:a",
            "aac",
            "-b:a",
            "192k",
            "-movflags",
            "+faststart",
            "-progress",
            "pipe:1",
            "-nostats",
            "output.mp4",
        ]
        .map(String::from);
        run(
            rt,
            &args,
            &dir,
            cancel,
            (range_to - range_from) as f64 / p.fps as f64,
            &mut |v| progress(0.95 + v * 0.05),
        )?;
        if cancel.load(Ordering::Relaxed) {
            return Err("已取消匯出".into());
        }
        let final_temp = parent.join(format!(".reelume-final-{}.mp4", Uuid::new_v4()));
        let move_result = (|| {
            let source = dir.join("output.mp4");
            match fs::rename(&source, &final_temp) {
                Ok(()) => (),
                Err(e) if e.kind() == std::io::ErrorKind::CrossesDevices => {
                    fs::copy(&source, &final_temp).map_err(|e| e.to_string())?;
                    fs::File::open(&final_temp)
                        .and_then(|f| f.sync_all())
                        .map_err(|e| e.to_string())?;
                }
                Err(e) => return Err(e.to_string()),
            }
            if cancel.load(Ordering::Relaxed) {
                return Err("已取消匯出".into());
            }
            fs::rename(&final_temp, destination).map_err(|e| e.to_string())
        })();
        if move_result.is_err() {
            let _ = fs::remove_file(&final_temp);
        }
        move_result?;
        Ok(())
    })();
    if work.is_none() || result.is_ok() {
        let _ = fs::remove_dir_all(&dir);
    }
    result
}

pub fn audio_mix(
    rt: &Runtime,
    p: &Project,
    media: &[MediaRecord],
    from: f64,
    to: f64,
    rate: u32,
    dir: &Path,
    dest: &str,
    cancel: &AtomicBool,
) -> Result<()> {
    audio_mix_channels(rt, p, media, from, to, rate, 1, dir, dest, cancel)
}

pub fn preview_audio_mix(
    rt: &Runtime,
    p: &Project,
    media: &[MediaRecord],
    dir: &Path,
    cancel: &AtomicBool,
) -> Result<()> {
    preview_range_audio(rt, p, media, 0, p.end(), dir, cancel)
}
pub fn preview_range_audio(
    rt: &Runtime,
    p: &Project,
    media: &[MediaRecord],
    start: u64,
    end: u64,
    dir: &Path,
    cancel: &AtomicBool,
) -> Result<()> {
    audio_mix_channels(
        rt,
        p,
        media,
        start as f64 / p.fps as f64,
        end as f64 / p.fps as f64,
        48000,
        2,
        dir,
        "audio.wav",
        cancel,
    )
}

fn audio_mix_channels(
    rt: &Runtime,
    p: &Project,
    media: &[MediaRecord],
    from: f64,
    to: f64,
    rate: u32,
    channels: u32,
    dir: &Path,
    dest: &str,
    cancel: &AtomicBool,
) -> Result<()> {
    p.validate()?;
    let duration = to - from;
    if !duration.is_finite() || duration <= 0.0 || from < 0.0 {
        return Err("無效音訊範圍".into());
    }
    let layout = if channels == 2 { "stereo" } else { "mono" };
    let fps = p.fps as f64;
    let mut args = vec![
        "-f".into(),
        "lavfi".into(),
        "-i".into(),
        format!("anullsrc=r={rate}:cl={layout}"),
    ];
    let mut graph = vec![format!(
        "[0:a]atrim=duration={duration},asetpts=PTS-STARTPTS[silent]"
    )];
    let mut audio = vec!["[silent]".to_string()];
    let mut idx = 1;
    for c in &p.clips {
        if !["audio", "video"].contains(&c.kind.as_str())
            || c.volume <= 0.0
            || p.tracks
                .iter()
                .any(|t| t.id == c.track_id && (t.muted || t.hidden))
        {
            continue;
        }
        let start = from.max(c.start as f64 / fps);
        let end = to.min((c.start + c.duration) as f64 / fps);
        if end <= start {
            continue;
        }
        let m = media
            .iter()
            .find(|m| Some(m.id) == c.media_id)
            .ok_or("音訊素材不存在")?;
        if !m.has_audio {
            continue;
        }
        if idx > 64 {
            return Err("單段音訊超過 64 個來源".into());
        }
        let elapsed = start - c.start as f64 / fps;
        let length = end - start;
        let delay = start - from;
        args.extend([
            "-ss".into(),
            n(c.source_in + elapsed * c.speed),
            "-t".into(),
            n(length * c.speed),
            "-i".into(),
            m.path.to_string_lossy().into_owned(),
        ]);
        let volume = audio_volume_filters(c, elapsed, fps);
        graph.push(format!("[{idx}:a]asetpts=PTS-STARTPTS,{},aresample={rate},aformat=sample_fmts=fltp:channel_layouts={layout},atrim=duration={},{}{volume},adelay={}S:all=1[a{idx}]",tempo(c.speed),n(length),if flag(c,"denoise"){"afftdn=nf=-25,"}else{""},(delay*rate as f64).round()));
        audio.push(format!("[a{idx}]"));
        idx += 1;
    }
    graph.push(format!("{}amix=inputs={}:duration=first:normalize=0,alimiter=limit=0.95:latency=1,apad,atrim=duration={duration}[out]",audio.join(""),audio.len()));
    fs::write(dir.join("audio-graph.txt"), graph.join(";\n")).map_err(|e| e.to_string())?;
    args.extend([
        "-filter_complex_script".into(),
        "audio-graph.txt".into(),
        "-map".into(),
        "[out]".into(),
        "-ar".into(),
        rate.to_string(),
        "-ac".into(),
        channels.to_string(),
        "-c:a".into(),
        "pcm_s16le".into(),
        "-t".into(),
        n(duration),
        dest.into(),
    ]);
    run(rt, &args, dir, cancel, duration, &mut |_| {})
}

pub fn preview_frame(
    rt: &Runtime,
    p: &Project,
    media: &[MediaRecord],
    frame: u64,
    root: &Path,
    cancel: &AtomicBool,
) -> Result<Vec<u8>> {
    validate_export_range(p, media, frame, frame.saturating_add(1))?;
    let dir = root.join(format!("frame-{}", Uuid::new_v4()));
    fs::create_dir(&dir).map_err(|e| e.to_string())?;
    let result = (|| {
        let raster = Rasterizer::shared()?;
        render_segment(
            rt,
            p,
            media,
            &raster,
            &ExportSettings {
                resolution: 360,
                high_quality: false,
                hardware: false,
            },
            frame,
            frame + 1,
            &dir,
            "frame.mov",
            cancel,
            &mut |_| {},
        )?;
        let m = rt.probe(&dir.join("frame.mov"))?;
        rt.frame(&m, 0.0, 1280, 720)
    })();
    let _ = fs::remove_dir_all(&dir);
    result
}
