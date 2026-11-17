use crate::{
    editing,
    project::{Clip, Result},
};
use serde_json::{Value, json};
pub fn units(text: &str) -> Vec<String> {
    fn cjk(c: char) -> bool {
        matches!(c as u32,0x3400..=0x9fff|0xf900..=0xfaff|0x20000..=0x323af|0x3040..=0x30ff|0xac00..=0xd7af)
    }
    let mut result: Vec<String> = vec![];
    let mut word = String::new();
    let mut space = false;
    for c in text.chars() {
        if cjk(c) {
            if !word.is_empty() {
                result.push(std::mem::take(&mut word));
            }
            result.push(c.to_string());
            space = false;
        } else if c.is_whitespace() {
            if !word.is_empty() {
                word.push(c);
                space = true;
            } else if let Some(last) = result.last_mut() {
                last.push(c);
            } else {
                word.push(c);
            }
        } else {
            if space && !word.is_empty() {
                result.push(std::mem::take(&mut word));
            }
            word.push(c);
            space = false;
        }
    }
    if !word.is_empty() {
        result.push(word);
    }
    result
}
pub fn manual(c: &mut Clip) -> Result<()> {
    let parts = units(editing::text(c, "text", &c.name));
    if parts.is_empty() {
        return Err("請先輸入文字".into());
    }
    if parts.len() as u64 > c.duration {
        return Err("片段太短，無法為每個字配置一個影格".into());
    }
    let words:Vec<_>=parts.iter().enumerate().map(|(i,text)|json!({"text":text,"start":i as u64*c.duration/parts.len() as u64,"end":(i+1) as u64*c.duration/parts.len() as u64})).collect();
    c.extra.insert(
        "karaoke".into(),
        json!({"enabled":true,"color":"#ffe27a","offset":0,"source":"manual","words":words}),
    );
    Ok(())
}
pub fn lrc(c: &Clip, fps: u32) -> Result<String> {
    if !crate::raster::has_karaoke(c) {
        return Err("請先完成並啟用逐字校時".into());
    }
    fn stamp(f: i64, fps: u32) -> String {
        let cs = (f.max(0) as f64 / fps as f64 * 100.0).round() as u64;
        format!("{:02}:{:02}.{:02}", cs / 6000, cs / 100 % 60, cs % 100)
    }
    let k = &c.extra["karaoke"];
    let words = k["words"].as_array().unwrap();
    let offset = k["offset"].as_i64().unwrap_or(0);
    let start = c.start as i64;
    let mut line = format!("[{}]", stamp(start, fps));
    for w in words {
        line += &format!(
            "<{}>{}",
            stamp(start + w["start"].as_i64().unwrap() - offset, fps),
            w["text"].as_str().unwrap().replace('\n', " ")
        );
    }
    line += &format!(
        "<{}>\n",
        stamp(
            start + words.last().unwrap()["end"].as_i64().unwrap() - offset,
            fps
        )
    );
    Ok(line)
}
pub fn valid(words: &Value, text: &str) -> bool {
    let Some(words) = words.as_array() else {
        return false;
    };
    let mut previous = i64::MIN;
    let mut joined = String::new();
    for w in words {
        let (Some(start), Some(end), Some(value)) =
            (w["start"].as_i64(), w["end"].as_i64(), w["text"].as_str())
        else {
            return false;
        };
        if start < previous || end <= start {
            return false;
        }
        previous = end;
        joined += value;
    }
    !words.is_empty() && joined == text
}

pub fn tap(c: &mut Clip, index: usize, frame: u64) -> Result<()> {
    if frame < c.start || frame >= c.start + c.duration {
        return Err("播放頭需位於字幕片段內".into());
    }
    let k = c.extra.get_mut("karaoke").ok_or("請先建立逐字時間")?;
    let offset = k["offset"].as_i64().unwrap_or(0);
    let local = (frame - c.start) as i64 + offset;
    let words = k["words"].as_array_mut().ok_or("逐字時間格式錯誤")?;
    if index >= words.len()
        || (index > 0 && local <= words[index - 1]["start"].as_i64().unwrap_or(0))
    {
        return Err("請依序向後打點".into());
    }
    let remaining = (words.len() - index) as i64;
    let end = c.duration as i64 + offset;
    if end - local < remaining {
        return Err("剩餘片段太短，無法容納後續文字".into());
    }
    if index > 0 {
        words[index - 1]["end"] = json!(local);
    }
    for (n, w) in words[index..].iter_mut().enumerate() {
        w["start"] = json!(local + (end - local) * n as i64 / remaining);
        w["end"] = json!(local + (end - local) * (n + 1) as i64 / remaining);
    }
    Ok(())
}
