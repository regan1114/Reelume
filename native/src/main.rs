mod ai_edit_ui;
mod ai_ui;
mod app;
mod caption_batch_ui;
mod caption_library_ui;
mod editor;
mod effects_ui;
mod export_ui;
mod font_ui;
mod home;
mod logo_ui;
mod media_ui;
mod platform;
mod playback_ui;
mod project_name_ui;
mod relink_ui;
mod texture_cache;
mod theme;
fn main() -> eframe::Result {
    if std::env::args().nth(1).as_deref() == Some("--ai-api-worker") {
        if let Err(e) = reelume_native::ai_edit::api_worker() {
            eprintln!("{e}");
            std::process::exit(1);
        }
        return Ok(());
    }
    if std::env::args().nth(1).as_deref() == Some("--verify-resources") {
        let result = (|| -> Result<(), String> {
            let rt = reelume_native::media::Runtime::discover();
            for path in [&rt.ffmpeg, &rt.ffprobe] {
                let status = std::process::Command::new(path)
                    .arg("-version")
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .status()
                    .map_err(|e| e.to_string())?;
                if !status.success() {
                    return Err(format!("無法執行 {}", path.display()));
                }
            }
            if !reelume_native::ai::speech_available()
                || !reelume_native::ai::vocals_available()
                || !reelume_native::ai::alignment_available()
            {
                return Err("AI 引擎或模型不完整".into());
            }
            let _ = reelume_native::raster::Rasterizer::shared()?;
            println!(
                "FFmpeg / FFprobe: {}",
                rt.ffmpeg.parent().unwrap().display()
            );
            println!(
                "AI engines: {}",
                reelume_native::ai::resource_root().display()
            );
            println!("Fonts: {}", reelume_native::render::fonts_root().display());
            println!("All required resources available");
            Ok(())
        })();
        if let Err(e) = result {
            eprintln!("{e}");
            std::process::exit(1);
        }
        return Ok(());
    }
    let window_size =
        if cfg!(feature = "ui-smoke") && std::env::var_os("REELUME_SMOKE_COMPACT").is_some() {
            [1020.0, 650.0]
        } else {
            [1500.0, 950.0]
        };
    eframe::run_native(
        "Reelume",
        eframe::NativeOptions {
            viewport: eframe::egui::ViewportBuilder::default()
                .with_inner_size(window_size)
                .with_min_inner_size([1020.0, 650.0]),
            ..Default::default()
        },
        Box::new(|cc| Ok(Box::new(app::Reelume::new(cc)))),
    )
}

#[cfg(test)]
mod ui_tests;
