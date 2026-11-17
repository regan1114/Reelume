use crate::app::{Reelume, Tab};
use eframe::egui::{self, Event, Key, Modifiers, RawInput};
use reelume_native::editing;
fn draw(app: &mut Reelume, ctx: &egui::Context, mut events: Vec<Event>, modifiers: Modifiers) {
    events.insert(0, Event::ModifiersChanged(modifiers));
    let input = RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1500.0, 950.0),
        )),
        events,
        ..Default::default()
    };
    let mut output = ctx.run_ui(input, |root| {
        if app.home {
            app.home_ui(root);
        } else {
            app.editor_ui(root);
        }
        app.rename_dialog(&ctx);
    });
    assert!(!output.shapes.is_empty());
    output.textures_delta.clear();
}
fn key(app: &mut Reelume, ctx: &egui::Context, k: Key, shift: bool) {
    let modifiers = Modifiers {
        command: true,
        mac_cmd: true,
        shift,
        ..Default::default()
    };
    draw(
        app,
        ctx,
        vec![Event::Key {
            key: k,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }],
        modifiers,
    );
    draw(
        app,
        ctx,
        vec![Event::Key {
            key: k,
            physical_key: None,
            pressed: false,
            repeat: false,
            modifiers,
        }],
        Modifiers::default(),
    );
}

#[test]
fn compact_icons_show_names_on_hover_including_disabled_actions() {
    let ctx = egui::Context::default();
    crate::theme::install(&ctx);
    let mut style = (*ctx.global_style()).clone();
    style.interaction.tooltip_delay = 0.0;
    ctx.set_global_style(style);
    let icons = crate::theme::Icons::new(&ctx);
    let render = |pointer: Option<egui::Pos2>, time: f64| {
        let mut positions = vec![];
        let mut output = ctx.run_ui(
            RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(600.0, 300.0),
                )),
                time: Some(time),
                events: pointer
                    .map(|p| vec![Event::PointerMoved(p)])
                    .unwrap_or_default(),
                ..Default::default()
            },
            |ui| {
                ui.horizontal(|ui| {
                    positions.push(icons.navigation(ui, "Film", "素材庫", true).rect.center());
                    positions.push(
                        icons
                            .button(ui, "Scissors", "分割（⌘ B）", false)
                            .rect
                            .center(),
                    );
                    positions.push(
                        icons
                            .toggle_button(ui, "Magnet", "磁吸對齊", true, true)
                            .rect
                            .center(),
                    );
                });
            },
        );
        output.textures_delta.clear();
        (output, positions)
    };
    let (output, positions) = render(None, 0.0);
    let names = ["素材庫", "分割（⌘ B）", "磁吸對齊"];
    assert!(
        !output
            .shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Text(t) if names.contains(&t.galley.text())))
    );
    for (index, (position, name)) in positions.into_iter().zip(names).enumerate() {
        let mut shown = false;
        for frame in 0..8 {
            let (output, _) = render(
                Some(position),
                1.0 + index as f64 * 3.0 + frame as f64 * 0.25,
            );
            shown |= output
                .shapes
                .iter()
                .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == name));
        }
        assert!(shown, "hover must reveal {name}");
    }
}
#[test]
fn native_editor_tabs_and_keyboard_editing_work_through_egui() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let mut app = Reelume::with_workspace(&ctx, dir.path().into(), false);
    draw(&mut app, &ctx, vec![], Modifiers::default());
    let mut p = app.project.clone();
    let c = editing::new_clip("text", "text", 0, 120, "中文字幕 Rust");
    let id = c.id;
    p.clips.push(c);
    app.activate(p);
    app.selected = Some(id);
    app.frame = 60;
    draw(&mut app, &ctx, vec![], Modifiers::default());
    key(&mut app, &ctx, Key::B, false);
    assert_eq!(app.project.clips.len(), 2);
    assert_eq!(app.project.clips[0].duration, 60);
    key(&mut app, &ctx, Key::Z, false);
    assert_eq!(app.project.clips.len(), 1);
    assert_eq!(app.project.clips[0].duration, 120);
    key(&mut app, &ctx, Key::D, false);
    assert_eq!(app.project.clips.len(), 2);
    key(&mut app, &ctx, Key::A, false);
    assert_eq!(app.selection.len(), 2);
    key(&mut app, &ctx, Key::G, false);
    assert!(
        app.project
            .clips
            .iter()
            .all(|c| c.extra.contains_key("groupId"))
    );
    key(&mut app, &ctx, Key::G, true);
    assert!(
        app.project
            .clips
            .iter()
            .all(|c| !c.extra.contains_key("groupId"))
    );
    for tab in [
        Tab::Media,
        Tab::Logo,
        Tab::Text,
        Tab::Captions,
        Tab::Atmosphere,
        Tab::Filters,
        Tab::Transitions,
        Tab::Shapes,
    ] {
        app.tab = tab;
        draw(&mut app, &ctx, vec![], Modifiers::default());
    }
    assert!(!app.error, "{}", app.status);
}

#[test]
fn speech_options_survive_restart_without_reusing_a_source_clip() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let mut app = Reelume::with_workspace(&ctx, dir.path().into(), false);
    app.speech_options.language = "ja".into();
    app.speech_options.karaoke = true;
    app.speech_options.lyrics = true;
    app.speech_options.vocal_focus = true;
    app.speech_options.clip_id = Some(uuid::Uuid::new_v4());
    app.persist_speech_options();
    assert!(!app.error);
    drop(app);
    let restored = Reelume::with_workspace(&ctx, dir.path().into(), false);
    assert_eq!(restored.speech_options.language, "ja");
    assert!(
        restored.speech_options.karaoke
            && restored.speech_options.lyrics
            && restored.speech_options.vocal_focus
    );
    assert!(restored.speech_options.clip_id.is_none());
}

#[test]
fn logo_corner_buttons_apply_and_persist_for_new_logos() {
    fn click(app: &mut Reelume, ctx: &egui::Context, label: &str) {
        draw(app, ctx, vec![], Modifiers::default());
        let mut output = ctx.run_ui(
            RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1500.0, 950.0),
                )),
                ..Default::default()
            },
            |ui| app.editor_ui(ui),
        );
        let pos = output
            .shapes
            .iter()
            .find_map(|s| {
                if let egui::Shape::Text(t) = &s.shape {
                    if t.galley.text() == label && t.pos.x < 400.0 {
                        return Some(t.pos + t.galley.size() * 0.5);
                    }
                }
                None
            })
            .expect("Logo corner button must be visible");
        output.textures_delta.clear();
        for pressed in [true, false] {
            draw(
                app,
                ctx,
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::default(),
                    },
                ],
                Modifiers::default(),
            );
        }
    }
    let edge = 0.47 - 0.15 / 2.0;
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let mut app = Reelume::with_workspace(&ctx, dir.path().into(), false);
    let path = dir.path().join("logo.png");
    std::fs::write(&path, include_bytes!("../assets/demo.png")).unwrap();
    let media = app.runtime.probe(&path).unwrap();
    let id = media.id;
    app.workspace
        .as_mut()
        .unwrap()
        .register_media(media.clone())
        .unwrap();
    app.activate(app.project.clone());
    app.project.logo_media_ids.push(id);
    app.tab = Tab::Logo;
    // A position chosen before inserting the imported image becomes its initial position.
    click(&mut app, &ctx, "左下");
    app.add_media(id, true);
    assert!(!app.error, "{}", app.status);
    let clip_id = app.selected.unwrap();
    assert_eq!(
        app.project
            .clips
            .iter()
            .find(|c| c.id == clip_id)
            .unwrap()
            .extra["y"],
        edge
    );
    for (label, x, y) in [
        ("左上", -edge, -edge),
        ("右上", edge, -edge),
        ("左下", -edge, edge),
        ("右下", edge, edge),
    ] {
        click(&mut app, &ctx, label);
        assert!(!app.error, "{}", app.status);
        let clip = app.project.clips.iter().find(|c| c.id == clip_id).unwrap();
        assert_eq!(editing::transform_at(clip, 0)[..2], [x, y]);
        assert_eq!(
            app.workspace.as_ref().unwrap().preferences.logo_style["x"],
            x
        );
        assert_eq!(
            app.workspace.as_ref().unwrap().preferences.logo_style["y"],
            y
        );
    }
    let track = app
        .project
        .clips
        .iter()
        .find(|c| c.id == clip_id)
        .unwrap()
        .track_id
        .clone();
    app.project
        .tracks
        .iter_mut()
        .find(|t| t.id == track)
        .unwrap()
        .locked = true;
    click(&mut app, &ctx, "左上");
    assert_eq!(
        app.project
            .clips
            .iter()
            .find(|c| c.id == clip_id)
            .unwrap()
            .extra["x"],
        edge
    );
    drop(app);
    let mut restored = Reelume::with_workspace(&ctx, dir.path().into(), false);
    restored.activate(reelume_native::project::Project::default());
    restored.add_media(id, true);
    assert!(!restored.error, "{}", restored.status);
    let clip = restored
        .project
        .clips
        .iter()
        .find(|c| Some(c.id) == restored.selected)
        .unwrap();
    assert_eq!(editing::transform_at(clip, 0)[..2], [edge, edge]);
}

#[test]
fn editor_title_renames_live_project_without_losing_unsaved_edits() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let mut app = Reelume::with_workspace(&ctx, dir.path().into(), false);
    app.activate(app.project.clone());
    assert!(app.save());
    let id = app.project.id;
    let old_name = app.project.name.clone();
    let clip = editing::new_clip("text", "text", 0, 120, "尚未自動儲存");
    app.edit(|p| {
        p.clips.push(clip);
        Ok(())
    });
    assert!(app.dirty);
    assert!(
        app.workspace
            .as_ref()
            .unwrap()
            .load(id)
            .unwrap()
            .clips
            .is_empty()
    );
    for label in [old_name.clone(), "儲存名稱".to_owned()] {
        if label == "儲存名稱" {
            assert_eq!(app.rename.as_ref().unwrap().0, id);
            app.rename.as_mut().unwrap().1 = "  新的歌曲名稱  ".into();
        }
        draw(&mut app, &ctx, vec![], Modifiers::default());
        let output = ctx.run_ui(
            RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1500.0, 950.0),
                )),
                ..Default::default()
            },
            |ui| {
                app.editor_ui(ui);
                app.rename_dialog(&ctx);
            },
        );
        let pos = output
            .shapes
            .iter()
            .find_map(|s| {
                if let egui::Shape::Text(t) = &s.shape {
                    if t.galley.text() == label {
                        return Some(t.pos + t.galley.size() * 0.5);
                    }
                }
                None
            })
            .expect("Rename control must be visible");
        for pressed in [true, false] {
            draw(
                &mut app,
                &ctx,
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::default(),
                    },
                ],
                Modifiers::default(),
            );
        }
    }
    assert!(!app.error, "{}", app.status);
    assert!(app.rename.is_none());
    assert_eq!(app.project.name, "新的歌曲名稱");
    let saved = app.workspace.as_ref().unwrap().load(id).unwrap();
    assert_eq!(saved.name, app.project.name);
    assert_eq!(saved.clips.len(), 1);
    for invalid in ["   ".to_owned(), "字".repeat(121)] {
        assert!(app.rename_project(id, &invalid).is_err());
        assert_eq!(app.project.name, "新的歌曲名稱");
        assert_eq!(
            app.workspace.as_ref().unwrap().load(id).unwrap().name,
            "新的歌曲名稱"
        );
    }
    app.history(false);
    assert_eq!(app.project.name, old_name);
    assert_eq!(app.project.clips.len(), 1);
}

#[test]
fn export_controls_work_while_busy_and_close_waits_for_worker() {
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };
    fn click(app: &mut Reelume, ctx: &egui::Context, label: &str) {
        let mut frame = |events| {
            let mut output = ctx.run_ui(
                RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1500.0, 950.0),
                    )),
                    events,
                    ..Default::default()
                },
                |_| {
                    app.export_dialog(ctx);
                    app.close_dialog(ctx);
                },
            );
            output.textures_delta.clear();
            output
        };
        frame(vec![]);
        let output = frame(vec![]);
        let pos = output
            .shapes
            .iter()
            .find_map(|s| {
                if let egui::Shape::Text(t) = &s.shape {
                    if t.galley.text() == label {
                        return Some(t.pos + t.galley.size() * 0.5);
                    }
                }
                None
            })
            .expect("Export control must remain visible while busy");
        for pressed in [true, false] {
            frame(vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::default(),
                },
            ]);
        }
    }
    for action in [
        "暫停匯出（保留進度）",
        "取消匯出（移除進度）",
        "暫停匯出並關閉程式",
    ] {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut app = Reelume::with_workspace(&ctx, dir.path().into(), false);
        app.project
            .clips
            .push(editing::new_clip("text", "text", 0, 120, "字幕"));
        app.dirty = true;
        let dest = dir.path().join("video.mp4");
        std::fs::write(&dest, b"existing video").unwrap();
        let mut job = reelume_native::jobs::Job::new(
            app.project.clone(),
            vec![],
            Default::default(),
            dest.clone(),
        )
        .unwrap();
        job.state = "running".into();
        job.save(dir.path()).unwrap();
        let cache = dir.path().join("exports").join(job.id.to_string());
        std::fs::create_dir_all(&cache).unwrap();
        std::fs::write(cache.join("segment-test"), b"completed segment").unwrap();
        app.export_jobs = vec![job.clone()];
        let cancel = Arc::new(AtomicBool::new(false));
        app.export_cancel = Some(cancel.clone());
        app.busy = true;
        app.export_open = true;
        click(&mut app, &ctx, "關閉視窗");
        assert!(!app.export_open && app.busy && !cancel.load(Ordering::Relaxed));
        let closing = action == "暫停匯出並關閉程式";
        app.close_prompt = closing;
        app.export_open = !closing;
        click(&mut app, &ctx, action);
        assert!(cancel.load(Ordering::Relaxed));
        assert!(
            app.busy && cache.exists(),
            "must wait for the worker before cleanup or exit"
        );
        assert_eq!(app.close_after_export, closing);
        assert_eq!(
            app.export_remove_after_stop.is_some(),
            action.starts_with("取消")
        );
        // Simulate the worker's persisted pause acknowledgement.
        job.state = "paused".into();
        job.save(dir.path()).unwrap();
        if closing {
            let queued = reelume_native::jobs::Job::new(
                app.project.clone(),
                vec![],
                Default::default(),
                dir.path().join("next.mp4"),
            )
            .unwrap();
            queued.save(dir.path()).unwrap();
        }
        app.tx
            .send(crate::app::Event::ExportDone(Err("使用者取消".into())))
            .unwrap();
        let mut output = ctx.run_ui(RawInput::default(), |_| app.poll(&ctx));
        output.textures_delta.clear();
        assert!(!app.busy && app.export_cancel.is_none());
        assert_eq!(std::fs::read(dest).unwrap(), b"existing video");
        assert_eq!(cache.exists(), !action.starts_with("取消"));
        if closing {
            assert!(output.viewport_output.values().any(|v| {
                v.commands
                    .iter()
                    .any(|c| matches!(c, egui::ViewportCommand::Close))
            }));
            app.run_next_export();
            assert!(
                !app.busy,
                "must not start another queued export while closing"
            );
            let saved = app
                .workspace
                .as_ref()
                .unwrap()
                .load(app.project.id)
                .unwrap();
            assert_eq!(saved.clips.len(), 1);
            assert_eq!(
                app.export_jobs
                    .iter()
                    .find(|j| j.id == job.id)
                    .unwrap()
                    .state,
                "paused"
            );
        }
    }
}

#[test]
fn media_cards_filter_reset_and_add_at_narrow_and_wide_widths() {
    fn frame(app: &mut Reelume, ctx: &egui::Context, events: Vec<Event>) -> egui::FullOutput {
        let mut output = ctx.run_ui(
            RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1500.0, 950.0),
                )),
                events,
                ..Default::default()
            },
            |ui| app.editor_ui(ui),
        );
        output.textures_delta.clear();
        output
    }
    fn text_pos(output: &egui::FullOutput, label: &str) -> Option<egui::Pos2> {
        output.shapes.iter().find_map(|s| {
            if let egui::Shape::Text(t) = &s.shape {
                if t.galley.text() == label {
                    return Some(t.pos + t.galley.size() * 0.5);
                }
            }
            None
        })
    }
    fn click(app: &mut Reelume, ctx: &egui::Context, label: &str) {
        let output = frame(app, ctx, vec![]);
        let pos = text_pos(&output, label).expect("Media action must be visible");
        assert!(
            pos.x < 58.0 + app.library_width,
            "card action must fit within the library"
        );
        for pressed in [true, false] {
            frame(
                app,
                ctx,
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::default(),
                    },
                ],
            );
        }
    }
    for width in [240.0, 420.0] {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut app = Reelume::with_workspace(&ctx, dir.path().into(), false);
        app.library_width = width;
        for (name, w, h) in [("Portrait.PNG", 40, 80), ("Sunset.PNG", 80, 40)] {
            let path = dir.path().join(name);
            image::RgbImage::from_pixel(w, h, image::Rgb([80, 120, 160]))
                .save(&path)
                .unwrap();
            let m = app.runtime.probe(&path).unwrap();
            app.project.media_ids.push(m.id);
            let tex = ctx.load_texture(
                format!("thumb:{}", m.id),
                egui::ColorImage::from_rgb(
                    [w as usize, h as usize],
                    &vec![120; w as usize * h as usize * 3],
                ),
                Default::default(),
            );
            app.textures.insert(format!("thumb:{}", m.id), tex);
            app.workspace.as_mut().unwrap().register_media(m).unwrap();
        }
        app.activate(app.project.clone());
        app.media_search = " portrait ".into();
        frame(&mut app, &ctx, vec![]);
        let output = frame(&mut app, &ctx, vec![]);
        assert!(
            app.library_width <= width + 2.0,
            "cards must not force the sidebar wider: {} > {}",
            app.library_width,
            width
        );
        assert!(text_pos(&output, "Portrait.PNG").is_some());
        assert!(text_pos(&output, "Sunset.PNG").is_none());
        app.media_search = "no matches".into();
        let output = frame(&mut app, &ctx, vec![]);
        assert!(text_pos(&output, "找不到符合的素材").is_some());
        assert!(text_pos(&output, "尚未匯入素材").is_none());
        click(&mut app, &ctx, "顯示全部素材");
        assert!(app.media_search.is_empty());
        assert_eq!(app.filter, "all");
        click(&mut app, &ctx, "＋ 加入");
        assert!(!app.error, "{}", app.status);
        assert_eq!(app.project.clips.len(), 1);
        let output = frame(&mut app, &ctx, vec![]);
        assert!(text_pos(&output, "已加入 1").is_some());
    }
}

#[test]
fn prewarming_never_autoplays_and_play_reuses_then_cancels_the_pending_work() {
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let mut app = Reelume::with_workspace(&ctx, dir.path().into(), false);
    app.home = false;
    app.project
        .clips
        .push(editing::new_clip("shape", "main", 0, 300, "測試"));
    let pending = Arc::new(AtomicBool::new(false));
    app.preview_cancel = Some(pending.clone());
    app.preview_start = Some(0);
    app.start_playback();
    assert!(app.play_requested);
    assert!(Arc::ptr_eq(app.preview_cancel.as_ref().unwrap(), &pending));
    assert!(!pending.load(Ordering::Relaxed));
    app.start_playback();
    assert!(!app.play_requested);
    assert!(pending.load(Ordering::Relaxed));
    assert!(app.preview_cancel.is_none());
    let warm = Arc::new(AtomicBool::new(false));
    app.preview_cancel = Some(warm.clone());
    app.preview_start = Some(0);
    app.tx
        .send(crate::app::Event::PreviewDone(
            pending,
            Ok(dir.path().join("stale.mp4")),
        ))
        .unwrap();
    app.poll(&ctx);
    assert!(Arc::ptr_eq(app.preview_cancel.as_ref().unwrap(), &warm));
    app.tx
        .send(crate::app::Event::PreviewDone(
            warm,
            Ok(dir.path().join("warm.mp4")),
        ))
        .unwrap();
    app.poll(&ctx);
    assert!(!app.play_requested && !app.playing && app.playback.is_none());
    assert!(app.preview_cancel.is_none());
}

#[test]
fn idle_preview_requests_a_wakeup_without_mouse_input() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let mut app = Reelume::with_workspace(&ctx, dir.path().into(), false);
    app.home = false;
    app.project
        .clips
        .push(editing::new_clip("shape", "main", 0, 300, "測試"));
    for _ in 0..3 {
        app.composite_target = Some((app.revision, app.frame, std::time::Instant::now()));
        let mut output = ctx.run_ui(RawInput::default(), |_| app.playback_tick(&ctx));
        assert!(
            output.viewport_output[&egui::ViewportId::ROOT].repaint_delay
                <= std::time::Duration::from_millis(500)
        );
        output.textures_delta.clear();
    }
    assert!(app.preview_cancel.is_none());
    assert!(!app.play_requested);
}

#[test]
fn playback_button_remains_visible_at_minimum_window_size() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let mut app = Reelume::with_workspace(&ctx, dir.path().into(), false);
    app.home = false;
    app.project
        .clips
        .push(editing::new_clip("shape", "main", 0, 300, "測試"));
    for pass in 0..3 {
        let mut output = ctx.run_ui(
            RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1020.0, 650.0),
                )),
                ..Default::default()
            },
            |ui| app.editor_ui(ui),
        );
        if pass == 2 {
            assert!(output.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()=="播放"&&s.clip_rect.contains(t.pos)&&s.clip_rect.contains(t.pos+t.galley.size()))),"playback must stay above the timeline and inside its clip rect");
        }
        output.textures_delta.clear();
    }
}

#[test]
fn inspector_restores_separate_property_tabs_and_clean_branding() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let mut app = Reelume::with_workspace(&ctx, dir.path().into(), false);
    let mut project = app.project.clone();
    let clip = editing::new_clip("text", "text", 0, 120, "字幕測試");
    let id = clip.id;
    project.clips.push(clip);
    app.activate(project);
    app.selected = Some(id);
    for (tab, expected, absent) in [
        ("basic", "文字內容", "淡入淡出"),
        ("motion", "淡入淡出", "文字內容"),
        ("color", "調色", "文字內容"),
        ("captions", "專案文字", "淡入淡出"),
    ] {
        ctx.data_mut(|d| d.insert_temp(egui::Id::unique("inspector-tab"), tab.to_string()));
        let mut labels = Vec::new();
        for _ in 0..2 {
            let mut output = ctx.run_ui(
                RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1500.0, 950.0),
                    )),
                    ..Default::default()
                },
                |root| app.editor_ui(root),
            );
            output.textures_delta.clear();
            labels = output
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.pos.x > 1000.0 => Some(t.galley.text().to_owned()),
                    _ => None,
                })
                .collect::<Vec<_>>();
            assert!(!output.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text().to_lowercase().contains("rust"))));
        }
        assert!(labels.iter().any(|s| s == expected), "{tab}: {labels:?}");
        assert!(!labels.iter().any(|s| s == absent), "{tab}: {labels:?}");
    }
    let clip = editing::new_clip("audio", "audio", 0, 120, "音訊測試");
    app.selected = Some(clip.id);
    app.project.clips.push(clip);
    draw(&mut app, &ctx, vec![], Modifiers::default());
    assert_eq!(
        ctx.data_mut(|d| d.get_temp::<String>(egui::Id::unique("inspector-tab")))
            .as_deref(),
        Some("basic")
    );
}

#[test]
fn home_project_cards_stack_details_under_covers_and_wrap_into_rows() {
    for screen_width in [1020.0_f32, 1500.0] {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut app = Reelume::with_workspace(&ctx, dir.path().into(), false);
        app.projects = (0..7)
            .map(|i| {
                let mut project = reelume_native::project::Project::default();
                project.name = format!("排列測試 {i}");
                project
            })
            .collect();
        for trash in [false, true] {
            app.trash = trash;
            for _ in 0..2 {
                let mut output = ctx.run_ui(
                    RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(screen_width, 950.0),
                        )),
                        ..Default::default()
                    },
                    |root| app.home_ui(root),
                );
                output.textures_delta.clear();
                let texts: Vec<_> = output
                    .shapes
                    .iter()
                    .filter_map(|s| {
                        if let egui::Shape::Text(t) = &s.shape {
                            Some((t.galley.text(), t.pos))
                        } else {
                            None
                        }
                    })
                    .collect();
                let pos = |name: &str| {
                    texts
                        .iter()
                        .find(|(text, _)| *text == name)
                        .unwrap_or_else(|| panic!("missing {name}: {texts:?}"))
                        .1
                };
                let first = pos("排列測試 0");
                let second = pos("排列測試 1");
                let cover_bottom = pos("0:00");
                assert!(
                    first.y > cover_bottom.y,
                    "title must be below cover: {first:?}, {cover_bottom:?}"
                );
                assert!(
                    (first.y - second.y).abs() < 2.0,
                    "cards in a row must align"
                );
                assert!(second.x > first.x && second.x < screen_width);
                let width = (screen_width - 104.0).clamp(700.0, 1176.0);
                let columns = ((width + 22.0) / 257.0).floor() as usize;
                let cards: Vec<_> = output
                    .shapes
                    .iter()
                    .filter_map(|s| match &s.shape {
                        egui::Shape::Rect(r)
                            if r.fill == crate::theme::PANEL && r.rect.height() > 200.0 =>
                        {
                            Some(r.rect)
                        }
                        _ => None,
                    })
                    .collect();
                assert!(cards.len() >= columns);
                for card in cards {
                    assert!(
                        card.left() >= 40.0 && card.right() <= screen_width - 40.0,
                        "project card overflows window: {card:?}"
                    );
                }
                let next_row = pos(&format!("排列測試 {columns}"));
                assert!((first.x - next_row.x).abs() < 2.0);
                assert!(next_row.y > first.y + 150.0);
            }
        }
    }
}

#[test]
fn playback_controls_do_not_move_when_timecode_changes() {
    for width in [1020.0, 1500.0, 1800.0] {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut app = Reelume::with_workspace(&ctx, dir.path().into(), false);
        app.home = false;
        app.project
            .clips
            .push(editing::new_clip("shape", "main", 0, 18000, "測試"));
        app.playing = true;
        let mut anchor: Option<egui::Pos2> = None;
        for frame in [0, 1, 11, 111, 333, 1111] {
            app.frame = frame;
            for pass in 0..3 {
                let mut output = ctx.run_ui(
                    RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(width, 950.0),
                        )),
                        ..Default::default()
                    },
                    |root| app.editor_ui(root),
                );
                output.textures_delta.clear();
                let pos = output
                    .shapes
                    .iter()
                    .find_map(|s| match &s.shape {
                        egui::Shape::Text(t) if t.galley.text() == "暫停" => Some(t.pos),
                        _ => None,
                    })
                    .unwrap();
                if pass < 2 {
                    continue;
                }
                if let Some(anchor) = anchor {
                    assert!(
                        pos.distance(anchor) < 0.5,
                        "controls moved at width {width}, frame {frame}: {anchor:?} -> {pos:?}"
                    );
                }
                anchor = Some(pos);
            }
        }
    }
}
