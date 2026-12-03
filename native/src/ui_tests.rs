use crate::app::{Reelume, Tab};
use eframe::egui::{self, Event, Key, Modifiers, RawInput};
use reelume_native::editing;
fn workflow_frame(
    app: &mut Reelume,
    ctx: &egui::Context,
    size: egui::Vec2,
    events: Vec<Event>,
) -> egui::FullOutput {
    let mut output = ctx.run_ui(
        RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            events,
            ..Default::default()
        },
        |root| {
            if app.home {
                app.home_ui(root);
            } else {
                app.editor_ui(root);
            }
            app.project_name_dialog(ctx);
            app.media_remove_dialog(ctx);
            app.relink_dialog(ctx);
        },
    );
    output.textures_delta.clear();
    output
}
fn text_position(output: &egui::FullOutput, label: &str) -> Option<egui::Pos2> {
    output.shapes.iter().find_map(|s| {
        if let egui::Shape::Text(t) = &s.shape
            && t.galley.text() == label
        {
            let pos = t.pos + t.galley.size() * 0.5;
            return s.clip_rect.contains(pos).then_some(pos);
        }
        None
    })
}
fn workflow_click(app: &mut Reelume, ctx: &egui::Context, size: egui::Vec2, label: &str) {
    workflow_frame(app, ctx, size, vec![]);
    let output = workflow_frame(app, ctx, size, vec![]);
    let pos =
        text_position(&output, label).unwrap_or_else(|| panic!("missing visible control: {label}"));
    for pressed in [true, false] {
        workflow_frame(
            app,
            ctx,
            size,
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
fn draw(app: &mut Reelume, ctx: &egui::Context, mut events: Vec<Event>, modifiers: Modifiers) {
    events.insert(0, Event::ModifiersChanged(modifiers));
    let output = workflow_frame(app, ctx, egui::vec2(1500.0, 950.0), events);
    assert!(!output.shapes.is_empty());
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
fn timeline_audio_fades_drag_without_moving_clip_and_support_undo_cancel_and_reset() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let mut app = Reelume::with_workspace(&ctx, dir.path().into(), false);
    let mut clip = editing::new_clip("audio", "music", 15, 180, "淡入淡出測試");
    clip.media_id = Some(uuid::Uuid::new_v4());
    app.selected = Some(clip.id);
    app.project.clips.push(clip.clone());
    app.home = false;
    app.zoom = 90.0;
    for _ in 0..3 {
        draw(&mut app, &ctx, vec![], Modifiers::default());
    }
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
    let rect = output
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            egui::Shape::Rect(r)
                if r.rect.height() == 32.0
                    && r.stroke.width == 2.0
                    && r.stroke.color == crate::theme::ACCENT =>
            {
                Some(r.rect)
            }
            _ => None,
        })
        .expect("selected audio clip");
    output.textures_delta.clear();
    let px = app.zoom / app.project.fps as f32;
    let pointer = |app: &mut Reelume, pos: egui::Pos2, pressed: Option<bool>| {
        let mut events = vec![Event::PointerMoved(pos)];
        if let Some(pressed) = pressed {
            events.push(Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Modifiers::default(),
            });
        }
        draw(app, &ctx, events, Modifiers::default());
    };
    let left = egui::pos2(rect.left() + 10.0, rect.top() + 7.0);
    pointer(&mut app, left, Some(true));
    let to = left + egui::vec2(30.0 * px, 0.0);
    pointer(&mut app, to, None);
    assert!(
        app.audio_fade_drag.is_some(),
        "fade handle must win over trim and move"
    );
    assert_eq!(
        editing::audio_fade_frames(&app.project.clips[0], "audioFadeIn"),
        0.0
    );
    assert!(app.undo.is_empty());
    pointer(&mut app, to, Some(false));
    assert_eq!(
        editing::audio_fade_frames(&app.project.clips[0], "audioFadeIn"),
        30.0
    );
    assert_eq!(app.undo.len(), 1);
    assert_eq!(
        (
            app.project.clips[0].start,
            app.project.clips[0].duration,
            app.project.clips[0].source_in
        ),
        (clip.start, clip.duration, clip.source_in)
    );
    app.history(false);
    assert_eq!(
        editing::audio_fade_frames(&app.project.clips[0], "audioFadeIn"),
        0.0
    );
    app.history(true);
    assert_eq!(
        editing::audio_fade_frames(&app.project.clips[0], "audioFadeIn"),
        30.0
    );
    let right = egui::pos2(rect.right() - 10.0, rect.top() + 7.0);
    pointer(&mut app, right, Some(true));
    let to = right - egui::vec2(45.0 * px, 0.0);
    pointer(&mut app, to, None);
    pointer(&mut app, to, Some(false));
    assert_eq!(
        editing::audio_fade_frames(&app.project.clips[0], "audioFadeOut"),
        45.0
    );
    assert_eq!(app.undo.len(), 2);

    let current = egui::pos2(rect.left() + 30.0 * px, left.y);
    pointer(&mut app, current, Some(true));
    pointer(&mut app, current + egui::vec2(50.0, 0.0), None);
    key(&mut app, &ctx, Key::Escape, false);
    pointer(&mut app, current + egui::vec2(50.0, 0.0), Some(false));
    assert_eq!(
        editing::audio_fade_frames(&app.project.clips[0], "audioFadeIn"),
        30.0
    );
    assert_eq!(app.undo.len(), 2);

    pointer(&mut app, current, Some(true));
    pointer(&mut app, left - egui::vec2(30.0, 0.0), None);
    pointer(&mut app, left - egui::vec2(30.0, 0.0), Some(false));
    assert_eq!(
        editing::audio_fade_frames(&app.project.clips[0], "audioFadeIn"),
        0.0
    );
    assert_eq!(app.undo.len(), 3);
    app.project
        .tracks
        .iter_mut()
        .find(|t| t.id == "music")
        .unwrap()
        .locked = true;
    draw(&mut app, &ctx, vec![], Modifiers::default());
    pointer(&mut app, left, Some(true));
    pointer(&mut app, left + egui::vec2(90.0, 0.0), None);
    pointer(&mut app, left + egui::vec2(90.0, 0.0), Some(false));
    assert_eq!(
        editing::audio_fade_frames(&app.project.clips[0], "audioFadeIn"),
        0.0
    );
    assert_eq!(app.undo.len(), 3);
    assert!(!app.error, "{}", app.status);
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
fn cut_navigation_crosses_gaps_and_shared_edges_without_editing() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let mut app = Reelume::with_workspace(&ctx, dir.path().into(), false);
    app.home = false;
    for (start, duration) in [(10, 20), (30, 10), (50, 5)] {
        app.project.clips.push(editing::new_clip(
            "shape",
            "main",
            start,
            duration,
            "剪接點",
        ));
    }
    draw(&mut app, &ctx, vec![], Modifiers::default());
    for (key, expected) in [
        (Key::CloseBracket, 10),
        (Key::CloseBracket, 30),
        (Key::CloseBracket, 40),
        (Key::CloseBracket, 50),
        (Key::OpenBracket, 40),
    ] {
        for pressed in [true, false] {
            draw(
                &mut app,
                &ctx,
                vec![Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: Modifiers::default(),
                }],
                Modifiers::default(),
            );
        }
        assert_eq!(app.frame, expected);
    }
    assert!(app.undo.is_empty());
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
fn project_name_form_creates_only_after_confirmation_and_renames_from_home() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let mut app = Reelume::with_workspace(&ctx, dir.path().into(), false);
    let size = egui::vec2(1020.0, 650.0);
    workflow_click(&mut app, &ctx, size, "＋  建立新專案");
    workflow_frame(&mut app, &ctx, size, vec![]);
    workflow_frame(&mut app, &ctx, size, vec![Event::Text("  ".into())]);
    workflow_click(&mut app, &ctx, size, "建立專案");
    assert!(app.home && app.project_name.is_some());
    assert!(
        app.workspace
            .as_ref()
            .unwrap()
            .list(false)
            .unwrap()
            .is_empty()
    );
    workflow_click(&mut app, &ctx, size, "取消");
    assert!(app.project_name.is_none());

    workflow_click(&mut app, &ctx, size, "＋  建立新專案");
    workflow_frame(&mut app, &ctx, size, vec![]);
    workflow_frame(
        &mut app,
        &ctx,
        size,
        vec![Event::Text("  週末剪輯  ".into())],
    );
    workflow_frame(
        &mut app,
        &ctx,
        size,
        vec![Event::Key {
            key: Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::default(),
        }],
    );
    assert!(!app.home && app.project_name.is_none());
    assert_eq!(app.project.name, "週末剪輯");
    let id = app.project.id;
    app.leave_editor();
    workflow_click(&mut app, &ctx, size, "重新命名");
    workflow_frame(&mut app, &ctx, size, vec![]);
    workflow_frame(&mut app, &ctx, size, vec![Event::Text("散步紀錄".into())]);
    workflow_click(&mut app, &ctx, size, "儲存名稱");
    assert_eq!(
        app.workspace.as_ref().unwrap().load(id).unwrap().name,
        "散步紀錄"
    );
    workflow_click(&mut app, &ctx, size, "開啟專案");
    assert!(!app.home && app.project.id == id);
    assert_eq!(app.project.name, "散步紀錄");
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
    let size = egui::vec2(1500.0, 950.0);
    workflow_click(&mut app, &ctx, size, &old_name);
    assert!(app.project_name.is_some());
    workflow_frame(&mut app, &ctx, size, vec![]);
    workflow_frame(
        &mut app,
        &ctx,
        size,
        vec![Event::Text("  新的歌曲名稱  ".into())],
    );
    workflow_click(&mut app, &ctx, size, "儲存名稱");
    assert!(!app.error, "{}", app.status);
    assert!(app.project_name.is_none());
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
    for (width, size) in [
        (220.0, egui::vec2(1020.0, 650.0)),
        (420.0, egui::vec2(1500.0, 950.0)),
    ] {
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
        workflow_frame(&mut app, &ctx, size, vec![]);
        let output = workflow_frame(&mut app, &ctx, size, vec![]);
        assert!(
            app.library_width <= width + 2.0,
            "cards must not force the sidebar wider: {} > {}",
            app.library_width,
            width
        );
        assert!(text_position(&output, "Portrait.PNG").is_some());
        assert!(text_position(&output, "加入時間軸").is_none());
        assert!(text_position(&output, "Sunset.PNG").is_none());
        app.media_search = "no matches".into();
        let output = workflow_frame(&mut app, &ctx, size, vec![]);
        assert!(text_position(&output, "找不到符合的素材").is_some());
        assert!(text_position(&output, "尚未匯入素材").is_none());
        workflow_click(&mut app, &ctx, size, "顯示全部素材");
        assert!(app.media_search.is_empty());
        assert_eq!(app.filter, "all");
        workflow_click(&mut app, &ctx, size, "Portrait.PNG");
        assert!(!app.error, "{}", app.status);
        assert_eq!(app.project.clips.len(), 1);
        workflow_click(&mut app, &ctx, size, "全部");
        workflow_click(&mut app, &ctx, size, "未使用 1");
        let output = workflow_frame(&mut app, &ctx, size, vec![]);
        assert_eq!(app.filter, "unused");
        let library_contains = |name: &str| {
            output.shapes.iter().any(|shape| {
                matches!(&shape.shape, egui::Shape::Text(t) if t.galley.text() == name
                && t.pos.x >= 58.0 && t.pos.x < 58.0 + app.library_width && t.pos.y < 345.0)
            })
        };
        assert!(!library_contains("Portrait.PNG"));
        assert!(library_contains("Sunset.PNG"));
        workflow_click(&mut app, &ctx, size, "未使用");
        workflow_click(&mut app, &ctx, size, "全部 2");
        app.media_search = "Portrait".into();
        workflow_click(&mut app, &ctx, size, "⋯");
        workflow_click(&mut app, &ctx, size, "從專案移除素材…");
        let output = workflow_frame(&mut app, &ctx, size, vec![]);
        assert!(text_position(&output, "時間軸上使用此素材的 1 個片段會一併移除。").is_some());
        workflow_click(&mut app, &ctx, size, "取消");
        assert_eq!(app.project.clips.len(), 1);
        assert!(app.media_to_remove.is_none());
        if width == 220.0 {
            let track_id = app.project.clips[0].track_id.clone();
            let track_index = app
                .project
                .tracks
                .iter()
                .position(|t| t.id == track_id)
                .unwrap();
            app.project.tracks[track_index].locked = true;
            workflow_click(&mut app, &ctx, size, "⋯");
            workflow_click(&mut app, &ctx, size, "從專案移除素材…");
            workflow_click(&mut app, &ctx, size, "移除素材");
            assert!(app.media_to_remove.is_some());
            assert_eq!(app.project.clips.len(), 1);
            workflow_click(&mut app, &ctx, size, "取消");
            app.project.tracks[track_index].locked = false;
        }

        workflow_click(&mut app, &ctx, size, "⋯");
        workflow_click(&mut app, &ctx, size, "從專案移除素材…");
        workflow_click(&mut app, &ctx, size, "移除素材");
        assert!(app.project.clips.is_empty());
        assert_eq!(app.media().len(), 1);
        assert!(app.selected.is_none());
        assert!(dir.path().join("Portrait.PNG").is_file());
        app.history(false);
        assert_eq!(app.project.clips.len(), 1);
        assert_eq!(app.media().len(), 2);
    }
}

#[test]
fn relink_dialog_allows_selecting_a_replacement_and_applying() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let mut app = Reelume::with_workspace(&ctx, dir.path().join("workspace"), false);
    let old = dir.path().join("Origin.png");
    image::RgbImage::new(12, 8).save(&old).unwrap();
    let original = app.runtime.probe(&old).unwrap();
    let replacement = dir.path().join("Replacement.png");
    std::fs::rename(&old, &replacement).unwrap();
    let candidate = app.runtime.probe(&replacement).unwrap();
    app.workspace
        .as_mut()
        .unwrap()
        .register_media(original.clone())
        .unwrap();
    app.project.media_ids.push(original.id);
    app.activate(app.project.clone());
    app.relink_scan = Some(reelume_native::relink::Scan {
        items: vec![reelume_native::relink::Match {
            original: original.clone(),
            candidates: vec![candidate.clone()],
            selected: None,
        }],
        unreadable: 0,
    });
    let size = egui::vec2(1020.0, 650.0);
    workflow_click(&mut app, &ctx, size, "選擇新位置…");
    workflow_click(&mut app, &ctx, size, &candidate.path.to_string_lossy());
    workflow_click(&mut app, &ctx, size, "套用 1 筆連結");
    assert!(app.relink_scan.is_none());
    let restored = app.media().remove(0);
    assert_eq!(restored.id, original.id);
    assert_eq!(restored.path, candidate.path);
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

#[test]
fn in_and_out_shortcuts_include_the_last_frame_and_undo() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let mut app = Reelume::with_workspace(&ctx, dir.path().into(), false);
    app.home = false;
    app.project
        .clips
        .push(editing::new_clip("shape", "main", 0, 60, "區段"));
    draw(&mut app, &ctx, vec![], Modifiers::default());
    for (at, k, range) in [
        (25, Key::I, (25, 60)),
        (25, Key::O, (25, 26)),
        (3, Key::O, (0, 4)),
    ] {
        app.frame = at;
        for pressed in [true, false] {
            draw(
                &mut app,
                &ctx,
                vec![Event::Key {
                    key: k,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: Modifiers::default(),
                }],
                Modifiers::default(),
            );
        }
        assert_eq!(app.project.work_range(), Some(range));
    }
    key(&mut app, &ctx, Key::Z, false);
    assert_eq!(app.project.work_range(), Some((25, 26)));
}

#[test]
fn playback_scrolls_tracks_under_a_centered_playhead_and_stops_at_project_edges() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let mut app = Reelume::with_workspace(&ctx, dir.path().into(), false);
    let mut clip = editing::new_clip("audio", "music", 0, 1800, "音軌捲動");
    clip.media_id = Some(uuid::Uuid::new_v4());
    app.selected = Some(clip.id);
    app.project.clips.push(clip);
    app.home = false;
    app.playing = true;
    let render = |app: &mut Reelume, frame, width| {
        app.frame = frame;
        let mut output = ctx.run_ui(
            RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width, 950.0),
                )),
                ..Default::default()
            },
            |ui| app.editor_ui(ui),
        );
        output.textures_delta.clear();
        let (view, head) = output
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Circle(c) if c.radius == 3.0 && c.fill == crate::theme::TEXT => {
                    Some((s.clip_rect, c.center.x))
                }
                _ => None,
            })
            .expect("timeline playhead");
        let clip = output
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Rect(r)
                    if r.rect.height() == 32.0
                        && r.stroke.width == 2.0
                        && r.stroke.color == crate::theme::ACCENT =>
                {
                    Some(r.rect)
                }
                _ => None,
            })
            .expect("selected audio clip");
        (view, head, clip)
    };
    let near = |a: f32, b: f32| assert!((a - b).abs() < 1.1, "{a} != {b}");
    for (width, zoom) in [(1500.0, 90.0), (1080.0, 60.0)] {
        app.zoom = zoom;
        let px = zoom / app.project.fps as f32;
        let (_, start, first) = render(&mut app, 0, width);
        let (view, early, second) = render(&mut app, 10, width);
        near(first.left(), second.left());
        near(early - start, 10.0 * px);
        let (_, middle, mid_clip) = render(&mut app, 800, width);
        near(middle, view.center().x);
        let (_, later, later_clip) = render(&mut app, 920, width);
        near(later, middle);
        near(mid_clip.left() - later_clip.left(), 120.0 * px);
        let (_, late, near_end) = render(&mut app, 1790, width);
        let (_, end, last) = render(&mut app, 1800, width);
        near(near_end.left(), last.left());
        near(end - late, 10.0 * px);
        near(end, view.right() - 4.0);
        // A loop wraps directly back to the current frame, even after reaching the end.
        let (_, head, rewound) = render(&mut app, 800, width);
        near(head, middle);
        near(rewound.left(), mid_clip.left());
        app.playing = false;
        let (_, _, paused) = render(&mut app, 820, width);
        near(paused.left(), rewound.left());
        app.playing = true;
    }
    app.zoom = 5.0;
    let (_, _, short_start) = render(&mut app, 0, 1080.0);
    let (_, _, short_end) = render(&mut app, 1800, 1080.0);
    near(short_start.left(), short_end.left());
}

#[test]
fn imported_subtitles_appear_only_in_the_inspector_list() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let mut app = Reelume::with_workspace(&ctx, dir.path().into(), false);
    app.tab = Tab::Captions;
    app.library_width = 360.0;
    let mut project = app.project.clone();
    let long = "這是一段需要在字幕面板內自動換行的長句，縮小面板之後每一行仍然要看得到。";
    let srt = (0..40)
        .map(|s| {
            let text = if s == 0 {
                format!("{long}\nEnglishWithoutAnySpacesForTestingCaptionWrapping")
            } else {
                format!("第 {s} 句")
            };
            format!(
                "{}\n00:00:{s:02},000 --> 00:00:{s:02},900\n{text}\n\n",
                s + 1
            )
        })
        .collect::<String>();
    for clip in editing::srt_clips(&srt, &project, &Default::default()).unwrap() {
        editing::insert_clip(&mut project, clip).unwrap();
    }
    let first_id = project.clips[0].id;
    let second_id = project.clips[1].id;
    app.activate(project);
    app.selected = Some(first_id);
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("inspector-tab"), String::from("captions")));
    let render = |app: &mut Reelume, events| {
        let mut output = ctx.run_ui(
            RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1500.0, 1200.0),
                )),
                events,
                ..Default::default()
            },
            |ui| app.editor_ui(ui),
        );
        output.textures_delta.clear();
        output.shapes
    };
    let pointer = |pos, pressed| Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    for _ in 0..3 {
        render(&mut app, vec![]);
    }
    assert!(
        (app.library_width - 360.0).abs() < 2.0,
        "list grew to {}",
        app.library_width
    );
    let left = 58.0;
    let handle = egui::pos2(left + app.library_width, 200.0);
    let to = egui::pos2(left + 220.0, handle.y);
    render(
        &mut app,
        vec![Event::PointerMoved(handle), pointer(handle, true)],
    );
    for _ in 0..3 {
        render(&mut app, vec![Event::PointerMoved(to)]);
    }
    render(&mut app, vec![pointer(to, false)]);
    let shapes = render(&mut app, vec![]);
    assert!(
        (app.library_width - 220.0).abs() < 2.0,
        "drag left stopped at {}",
        app.library_width
    );
    for shape in &shapes {
        if let egui::Shape::Text(t) = &shape.shape
            && t.pos.x >= left
            && t.pos.x < left + app.library_width
            && t.pos.y < 600.0
        {
            let text = t.galley.text();
            assert!(
                !["符合條件", "搜尋文字與字幕", "0.0s  ", "1.0s  "]
                    .iter()
                    .any(|needle| text.contains(needle))
            );
        }
    }
    let short = shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(t)
                if t.pos.x > 1000.0 && t.galley.text().contains("1.0s  第 1 句") =>
            {
                Some(t)
            }
            _ => None,
        })
        .expect("second subtitle in the right inspector");
    let pos = short.pos + egui::vec2(5.0, 6.0);
    for pressed in [true, false] {
        render(
            &mut app,
            vec![Event::PointerMoved(pos), pointer(pos, pressed)],
        );
    }
    assert_eq!(app.selected, Some(second_id));
    assert_eq!(app.frame, u64::from(app.project.fps));
    assert_eq!(app.project.clips.len(), 40);
}
