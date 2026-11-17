use crate::{
    effects,
    media::Runtime,
    project::{Project, Result},
    raster::Rasterizer,
    render::{self, ExportSettings},
    spectrum::Analysis,
    storage::MediaRecord,
};
use std::{
    fs,
    io::{Read, Write},
    path::Path,
    process::{Child, Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
fn finish(child: &Arc<Mutex<Child>>, cancel: &AtomicBool) -> Result<()> {
    loop {
        let status = child
            .lock()
            .map_err(|e| e.to_string())?
            .try_wait()
            .map_err(|e| e.to_string())?;
        if let Some(status) = status {
            if status.success() {
                return Ok(());
            }
            return Err("特效轉碼程序失敗".into());
        }
        if cancel.load(Ordering::Relaxed) {
            return Err("已取消匯出".into());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}
pub fn render(
    rt: &Runtime,
    p: &Project,
    media: &[MediaRecord],
    settings: &ExportSettings,
    from: u64,
    to: u64,
    dir: &Path,
    dest: &str,
    args: &[String],
    cancel: &AtomicBool,
    progress: &mut impl FnMut(f64),
) -> Result<()> {
    let (w, h) = render::output_size(p, settings.resolution)?;
    let duration = (to - from) as f64 / p.fps as f64;
    let audio = "fx-audio.wav";
    let video = "fx-video.mov";
    let analysis_start = (from as f64 / p.fps as f64 - 8.0).max(0.0);
    render::audio_mix(
        rt,
        p,
        media,
        analysis_start,
        to as f64 / p.fps as f64,
        8000,
        dir,
        "fx-analysis.wav",
        cancel,
    )?;
    let analysis = Analysis::wav(&dir.join("fx-analysis.wav"), analysis_start)?;
    let mut source = Command::new(&rt.ffmpeg)
        .current_dir(dir)
        .args([
            "-hide_banner",
            "-nostdin",
            "-loglevel",
            "error",
            "-y",
            "-threads",
            "2",
        ])
        .args(args)
        .args([
            "-filter_complex_script",
            "graph.txt",
            "-map",
            "[vout]",
            "-an",
            "-pix_fmt",
            "rgba",
            "-f",
            "rawvideo",
            "-threads",
            "1",
            "-t",
            &duration.to_string(),
            "pipe:1",
            "-map",
            "[aout]",
            "-vn",
            "-c:a",
            "pcm_s16le",
            "-ar",
            "48000",
            "-ac",
            "2",
            "-t",
            &duration.to_string(),
            audio,
        ])
        .stdout(Stdio::piped())
        .stderr(fs::File::create(dir.join("fx-source.log")).map_err(|e| e.to_string())?)
        .spawn()
        .map_err(|e| e.to_string())?;
    let mut stdout = source.stdout.take().unwrap();
    let source = Arc::new(Mutex::new(source));
    let encoder = Command::new(&rt.ffmpeg)
        .current_dir(dir)
        .args([
            "-hide_banner",
            "-nostdin",
            "-loglevel",
            "error",
            "-y",
            "-f",
            "rawvideo",
            "-pixel_format",
            "rgba",
            "-video_size",
            &format!("{w}x{h}"),
            "-framerate",
            &p.fps.to_string(),
            "-i",
            "pipe:0",
            "-an",
        ])
        .args(render::encoding_args(settings))
        .args([
            "-threads",
            "2",
            "-pix_fmt",
            "yuv420p",
            "-frames:v",
            &(to - from).to_string(),
            video,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(fs::File::create(dir.join("fx-encoder.log")).map_err(|e| e.to_string())?)
        .spawn();
    let mut encoder = match encoder {
        Ok(c) => c,
        Err(e) => {
            let mut c = source.lock().unwrap();
            let _ = c.kill();
            let _ = c.wait();
            return Err(e.to_string());
        }
    };
    let mut stdin = encoder.stdin.take();
    let encoder = Arc::new(Mutex::new(encoder));
    let done = AtomicBool::new(false);
    let result = std::thread::scope(|scope| {
        let source_watch = source.clone();
        let encoder_watch = encoder.clone();
        let done = &done;
        let watcher = scope.spawn(move || {
            while !done.load(Ordering::Relaxed) {
                if cancel.load(Ordering::Relaxed) {
                    for c in [&source_watch, &encoder_watch] {
                        if let Ok(mut c) = c.lock() {
                            let _ = c.kill();
                        }
                    }
                    break;
                }
                std::thread::sleep(Duration::from_millis(25));
            }
        });
        let result = (|| {
            let raster = Rasterizer::shared()?;
            let mut frame = image::RgbaImage::new(w, h);
            for at in from..to {
                if cancel.load(Ordering::Relaxed) {
                    return Err("已取消匯出".into());
                }
                stdout
                    .read_exact(frame.as_mut())
                    .map_err(|e| format!("特效來源影格不完整：{e}"))?;
                let time = at as f64 / p.fps as f64;
                for layer in effects::layers(p, at) {
                    let speed = layer["speed"].as_f64().unwrap_or(1.0);
                    effects::apply(&mut frame, &layer, time, &analysis.at(time, speed), &raster)?;
                }
                stdin
                    .as_mut()
                    .unwrap()
                    .write_all(frame.as_raw())
                    .map_err(|e| format!("無法寫入特效影格：{e}"))?;
                progress((at - from + 1) as f64 / (to - from) as f64 * 0.95);
            }
            let mut extra = [0u8; 1];
            if stdout.read(&mut extra).map_err(|e| e.to_string())? != 0 {
                return Err("特效來源影格數超過預期".into());
            }
            drop(stdin.take());
            finish(&source, cancel)?;
            finish(&encoder, cancel)?;
            Ok(())
        })();
        done.store(true, Ordering::Relaxed);
        let _ = watcher.join();
        result
    });
    drop(stdin);
    drop(stdout);
    for child in [&source, &encoder] {
        if let Ok(mut child) = child.lock() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
    let result = result.and_then(|_| {
        let args = [
            "-i",
            video,
            "-i",
            audio,
            "-map",
            "0:v:0",
            "-map",
            "1:a:0",
            "-c",
            "copy",
            "-t",
            &duration.to_string(),
            dest,
        ]
        .map(String::from);
        render::run(rt, &args, dir, cancel, duration, &mut |v| {
            progress(0.95 + v * 0.05)
        })
    });
    let logs = if result.is_err() {
        format!(
            "{}\n{}",
            fs::read_to_string(dir.join("fx-source.log")).unwrap_or_default(),
            fs::read_to_string(dir.join("fx-encoder.log")).unwrap_or_default()
        )
    } else {
        String::new()
    };
    for file in [audio, video, "fx-analysis.wav"] {
        let _ = fs::remove_file(dir.join(file));
    }
    result.map_err(|e| {
        format!(
            "{e}\n{}",
            logs.chars()
                .rev()
                .take(2500)
                .collect::<String>()
                .chars()
                .rev()
                .collect::<String>()
        )
    })
}
