use crate::app::{Event, Reelume};
use eframe::egui;
use reelume_native::{ai, project::Clip};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use uuid::Uuid;
impl Reelume {
    pub fn persist_speech_options(&mut self) {
        if let Some(w) = &mut self.workspace {
            let mut options = self.speech_options.clone();
            options.clip_id = None;
            let mut prefs = w.preferences.clone();
            prefs.extra.insert(
                "speechOptions".into(),
                serde_json::to_value(options).unwrap(),
            );
            if let Err(e) = w.save_preferences(prefs) {
                self.fail(e);
            }
        }
    }
    pub fn persist_review(&mut self) {
        if let (Some(w), Some((id, clips))) = (&self.workspace, &self.caption_review) {
            let path = w.root.join("reviews").join(format!("{id}.json"));
            if let Err(e) = reelume_native::workspace::atomic_json(
                &path,
                &serde_json::json!({"projectId":id,"clips":clips,"pending":self.caption_pending,"batchIds":self.review_batch_ids,"audioSignature":self.caption_signature}),
            ) {
                self.fail(e);
            }
        }
    }
    pub fn restore_review(&mut self) {
        self.caption_review = None;
        self.caption_signature = None;
        self.caption_pending.clear();
        self.review_batch_ids.clear();
        if let Some(w) = &self.workspace {
            let path = w
                .root
                .join("reviews")
                .join(format!("{}.json", self.project.id));
            match std::fs::read(&path) {
                Ok(bytes) => match serde_json::from_slice::<serde_json::Value>(&bytes) {
                    Ok(v) => match serde_json::from_value::<Vec<Clip>>(v["clips"].clone()) {
                        Ok(clips) => {
                            self.caption_signature = v["audioSignature"].as_str().map(String::from);
                            self.caption_review = Some((self.project.id, clips));
                            self.caption_pending =
                                v["pending"].as_array().cloned().unwrap_or_default();
                            self.review_batch_ids = v["batchIds"]
                                .as_array()
                                .map(|v| {
                                    v.iter()
                                        .filter_map(|s| s.as_str().map(String::from))
                                        .collect()
                                })
                                .unwrap_or_default();
                            self.review_open = false;
                        }
                        Err(e) => self.fail(e),
                    },
                    Err(e) => self.fail(e),
                },
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => self.fail(e),
            }
        }
    }
    pub fn review_pending_lyrics(&mut self) {
        self.caption_signature = None;
        self.caption_pending.clear();
        self.review_batch_ids.clear();
        if let Some(batches) = self
            .project
            .extra
            .get("pendingLyrics")
            .and_then(|v| v.as_array())
        {
            for batch in batches {
                if let Some(id) = batch["jobId"].as_str() {
                    self.review_batch_ids.push(id.into());
                }
                if let Some(lines) = batch["lines"].as_array() {
                    self.caption_pending.extend(lines.clone());
                }
            }
        }
        self.caption_review = Some((self.project.id, vec![]));
        self.review_open = true;
        self.persist_review();
    }
    pub fn start_alignment(&mut self) {
        if self.busy {
            return;
        }
        self.stop_playback();
        let Some(w) = &self.workspace else {
            return;
        };
        let root = w.root.clone();
        let style = w.preferences.text_style.clone();
        self.running_audio_signature = Some(ai::review_signature(&self.project, &self.media()));
        let p = self.project.clone();
        let media = self.media();
        let lyrics = self.lyrics_input.clone();
        let lyrics_mode = self.lyrics_mode;
        let preserve_lines = self.lyrics_preserve_lines;
        let rt = self.runtime.clone();
        let tx = self.tx.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        self.ai_cancel = Some(cancel.clone());
        self.ai_progress = 0.0;
        self.ai_stage = "準備原稿對齊".into();
        self.busy = true;
        self.lyrics_open = false;
        std::thread::spawn(move || {
            let result = ai::align_lyrics_with_options(
                &rt,
                &p,
                &media,
                &style,
                &lyrics,
                lyrics_mode,
                preserve_lines,
                &root,
                &cancel,
                |v, stage| {
                    let _ = tx.send(Event::AiProgress(v, stage.into()));
                },
            );
            let _ = tx.send(Event::AlignmentDone(p.id, result));
        });
    }
    pub fn start_captions(&mut self) {
        if self.busy {
            return;
        }
        self.stop_playback();
        let mut options = self.speech_options.clone();
        if self.speech_selected_only {
            options.clip_id = self.selected.filter(|id| {
                self.project
                    .clips
                    .iter()
                    .any(|c| c.id == *id && ["audio", "video"].contains(&c.kind.as_str()))
            });
            if options.clip_id.is_none() {
                self.fail("請先選取要辨識的影片或音訊片段");
                return;
            }
        }

        let Some(w) = &self.workspace else {
            return;
        };
        let root = w.root.clone();
        let style = w.preferences.text_style.clone();
        self.running_audio_signature = Some(ai::review_signature(&self.project, &self.media()));
        let p = self.project.clone();
        let media = self.media();
        let rt = self.runtime.clone();
        let tx = self.tx.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        self.ai_cancel = Some(cancel.clone());
        self.ai_progress = 0.0;
        self.ai_stage = "準備辨識".into();
        self.busy = true;
        std::thread::spawn(move || {
            let result = ai::captions_with_options(
                &rt,
                &p,
                &media,
                &style,
                &root,
                &cancel,
                |v, stage| {
                    let _ = tx.send(Event::AiProgress(v, stage.into()));
                },
                &options,
            );
            let _ = tx.send(Event::CaptionsDone(p.id, result));
        });
    }
    pub fn start_vocals(&mut self, id: Uuid) {
        if self.busy {
            return;
        }
        self.stop_playback();
        let Some(w) = &self.workspace else {
            return;
        };
        let Some(m) = w.media.iter().find(|m| m.id == id).cloned() else {
            return;
        };
        let root = w.root.clone();
        let project = self.project.id;
        let rt = self.runtime.clone();
        let tx = self.tx.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        self.ai_cancel = Some(cancel.clone());
        self.ai_progress = 0.0;
        self.ai_stage = "準備分離人聲".into();
        self.busy = true;
        std::thread::spawn(move || {
            let result = ai::vocals(&rt, &m, &root, &cancel, |v, stage| {
                let _ = tx.send(Event::AiProgress(v, stage.into()));
            });
            let _ = tx.send(Event::VocalsDone(project, result));
        });
    }
    pub fn ai_dialog(&mut self, ctx: &egui::Context) {
        if self.lyrics_open {
            egui::Window::new("原稿／歌詞對齊")
                .default_width(520.0)
                .collapsible(false)
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.radio_value(&mut self.lyrics_mode, true, "歌詞");
                        ui.radio_value(&mut self.lyrics_mode, false, "字幕原稿");
                    });
                    ui.checkbox(&mut self.lyrics_preserve_lines, "保留原稿分行");
                    ui.label("歌詞模式會忽略獨立的 [Verse] 等段落標記。未對齊文字保留供手動校時。");
                    ui.add(egui::TextEdit::multiline(&mut self.lyrics_input).desired_rows(12));
                    if ui
                        .add_enabled(
                            !self.busy && !self.lyrics_input.trim().is_empty(),
                            egui::Button::new("開始本機對齊"),
                        )
                        .clicked()
                    {
                        self.start_alignment();
                    }
                    if ui.button("關閉").clicked() {
                        self.lyrics_open = false;
                    }
                });
        }

        if let Some(cancel) = &self.ai_cancel {
            egui::Window::new("本機 AI 工作")
                .collapsible(false)
                .resizable(false)
                .show(ctx, |ui| {
                    ui.label(&self.ai_stage);
                    ui.add(egui::ProgressBar::new(self.ai_progress as f32).show_percentage());
                    if ui
                        .add_enabled(
                            !cancel.load(Ordering::Relaxed),
                            egui::Button::new("取消工作"),
                        )
                        .clicked()
                    {
                        cancel.store(true, Ordering::Relaxed);
                    }
                });
        }
        if !self.review_open {
            return;
        }
        let Some((project, mut clips)) = self.caption_review.take() else {
            return;
        };
        let mut keep = true;
        egui::Window::new("校對辨識字幕")
            .default_width(600.0)
            .collapsible(false)
            .show(ctx, |ui| {
                ui.label(format!("{} 則字幕，請校對後加入時間軸。", clips.len()));
                let query_id=ui.scope_id().with("review-query");let page_id=ui.scope_id().with("review-page");
                let mut query=ui.ctx().data_mut(|d|d.get_temp::<String>(query_id)).unwrap_or_default();
                let mut page=ui.ctx().data_mut(|d|d.get_temp::<usize>(page_id)).unwrap_or(0);
                if ui.add(egui::TextEdit::singleline(&mut query).hint_text("搜尋校對文字")).changed(){page=0;}
                let matches:Vec<_>=clips.iter().enumerate().filter(|(_,c)|reelume_native::editing::text(c,"text",&c.name).to_lowercase().contains(&query.trim().to_lowercase())).map(|(i,_)|i).collect();
                let pages=matches.len().div_ceil(30).max(1);page=page.min(pages-1);
                ui.horizontal(|ui|{if ui.add_enabled(page>0,egui::Button::new("上一頁")).clicked(){page-=1;}ui.label(format!("{} / {} 頁 · {} 句",page+1,pages,matches.len()));if ui.add_enabled(page+1<pages,egui::Button::new("下一頁")).clicked(){page+=1;}for (ext,label) in [("srt","批次 SRT"),("lrc","逐字 LRC"),("json","Timeline JSON")]{if ui.button(label).clicked(){let pending=self.caption_pending.clone();self.export_caption_batch(&clips,&pending,ext);}}});
                ui.ctx().data_mut(|d|{d.insert_temp(query_id,query);d.insert_temp(page_id,page);});
                let mut deleted=Vec::new();let mut seek=None;let mut audition=None;
                egui::ScrollArea::vertical().max_height(300.0).show(ui,|ui|{
                    for &index in matches.iter().skip(page*30).take(30){let c=&mut clips[index];ui.push_id(c.id,|ui|{
                        ui.horizontal(|ui|{let mut start=c.start as f64/self.project.fps as f64;let mut end=(c.start+c.duration)as f64/self.project.fps as f64;
                            ui.add(egui::DragValue::new(&mut start).range(0.0..=86400.0).speed(0.1));ui.add(egui::DragValue::new(&mut end).range(0.0..=86400.0).speed(0.1));
                            let a=(start*self.project.fps as f64).round()as u64;let b=(end*self.project.fps as f64).round()as u64;if b>a {c.start=a;c.duration=b-a;}else{ui.label("結束需晚於開始");}
                            if ui.small_button("定位").clicked(){seek=Some(c.start);}
                            if ui.small_button("試聽").clicked(){seek=Some(c.start);audition=Some(c.start+c.duration);}
                            if ui.small_button("刪除").clicked(){deleted.push(c.id);}
                        });
                        let mut text=reelume_native::editing::text(c,"text",&c.name).to_string();if ui.text_edit_multiline(&mut text).changed(){c.extra.insert("text".into(),text.into());if let Some(k)=c.extra.get_mut("karaoke"){k["enabled"]=false.into();k["words"]=serde_json::json!([]);}}
                    });}
                });clips.retain(|c|!deleted.contains(&c.id));
                if !self.caption_pending.is_empty(){
                    ui.label(format!("{} 句待校時；可取播放頭時間或手動輸入。",self.caption_pending.len()));let mut resolved=vec![];
                    egui::ScrollArea::vertical().id_salt("unmatched-lines").max_height(200.0).show(ui,|ui|{
                        for (i,line) in self.caption_pending.iter_mut().enumerate(){ui.push_id(i,|ui|{
                            let mut text=line["text"].as_str().unwrap_or("").to_string();if ui.text_edit_multiline(&mut text).changed(){line["text"]=serde_json::json!(text);}
                            ui.horizontal(|ui|{let mut start=line["start"].as_f64().unwrap_or(self.frame as f64/self.project.fps as f64);let mut end=line["end"].as_f64().unwrap_or(start+1.0);
                                ui.add(egui::DragValue::new(&mut start).range(0.0..=86400.0).speed(0.1));if ui.small_button("起點＝播放頭").clicked(){start=self.frame as f64/self.project.fps as f64;}
                                ui.add(egui::DragValue::new(&mut end).range(0.0..=86400.0).speed(0.1));if ui.small_button("終點＝播放頭").clicked(){end=self.frame as f64/self.project.fps as f64;}
                                line["start"]=serde_json::json!(start);line["end"]=serde_json::json!(end);
                                if ui.small_button("定位").clicked(){seek=Some((start*self.project.fps as f64).round()as u64);}
                                if ui.small_button("試聽").clicked(){seek=Some((start*self.project.fps as f64).round()as u64);audition=Some((end*self.project.fps as f64).round()as u64);}
                                if ui.small_button("刪除").clicked(){resolved.push(i);}
                                if ui.add_enabled(end>start&&!text.trim().is_empty(),egui::Button::new("使用時間")).clicked(){let a=(start*self.project.fps as f64).round()as u64;let b=(end*self.project.fps as f64).round()as u64;if b>a{if let Some(track)=self.project.tracks.iter().find(|t|t.kind=="text"&&!t.locked){let mut c=reelume_native::editing::new_clip("text",&track.id,a,b-a,&text);c.extra.insert("text".into(),serde_json::json!(text));c.extra.insert("captionType".into(),line.get("captionType").cloned().unwrap_or(serde_json::json!("lyrics")));c.extra.insert("y".into(),serde_json::json!(0.35));if let Some(w)=&self.workspace{reelume_native::editing::apply_text_style(&mut c,&w.preferences.text_style,false);}clips.push(c);resolved.push(i);}}}
                            });
                        });}
                    });resolved.sort_unstable();resolved.dedup();for i in resolved.into_iter().rev(){self.caption_pending.remove(i);}
                }
                if let Some(frame)=seek{self.stop_playback();self.frame=frame;if let Some(end)=audition{self.start_playback();self.audition_end=Some(end);}}
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            project == self.project.id && self.caption_signature.as_ref().is_none_or(|s|*s==ai::review_signature(&self.project, &self.media())) && (!clips.is_empty() || !self.caption_pending.is_empty()),
                            egui::Button::new("加入時間軸"),
                        )
                        .clicked()
                    {
                        let values: Vec<Clip> = clips.clone();
                        let pending=self.caption_pending.clone();let remove=self.review_batch_ids.clone();

                        self.edit(|p| {
                            for c in values {
                                if p.clips.iter().any(|old|old.id==c.id&&p.tracks.iter().any(|t|t.id==old.track_id&&t.locked)){return Err("原字幕軌道已鎖定".into());}
                                p.clips.retain(|old|old.id!=c.id);
                                reelume_native::editing::insert_clip(p, c)?;
                            }
                            let duration=p.end() as f64/p.fps as f64;
                            let batches=p.extra.entry("pendingLyrics".into()).or_insert(serde_json::json!([])).as_array_mut().ok_or("未對齊歌詞資料格式錯誤")?;
                            batches.retain(|b|!remove.iter().any(|id|b["jobId"]==*id));
                            if !pending.is_empty(){batches.push(serde_json::json!({"jobId":Uuid::new_v4(),"mode":"lyrics","duration":duration,"lines":pending}));}
                            Ok(())
                        });
                        if !self.error && self.save() {
                            keep = false;
                            if let Some(w)=&self.workspace {let _=std::fs::remove_file(w.root.join("reviews").join(format!("{project}.json")));}
                            self.caption_pending.clear();self.review_batch_ids.clear();
                        }
                    }
                    if self.caption_signature.as_ref().is_some_and(|s|*s!=ai::review_signature(&self.project, &self.media())) {ui.label("來源音軌已變更，請重新辨識／對齊，以免套用過期時間。");}
                    if project != self.project.id {
                        ui.label("請先開啟辨識來源專案");
                    }
                    if ui.button("稍後校對").clicked() {
                        self.review_open=false;
                    }
                });
            });
        if keep {
            self.caption_review = Some((project, clips));
            if !self.review_open {
                self.persist_review();
            }
        }
    }
}
