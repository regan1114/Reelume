use crate::project::Result;
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    path::Path,
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Duration,
};

/// A private process group lets cancellation stop packaged model workers as well as their launcher.
pub fn run(
    binary: &Path,
    args: &[String],
    input: Option<&[u8]>,
    dir: &Path,
    cancel: &AtomicBool,
    mut line: impl FnMut(&str),
) -> Result<()> {
    if cancel.load(Ordering::Relaxed) {
        return Err("工作已取消".into());
    }
    let log_path = dir.join("engine.log");
    let log = fs::File::create(&log_path).map_err(|e| e.to_string())?;
    let mut cmd = Command::new(binary);
    cmd.current_dir(dir)
        .args(args)
        .stdout(Stdio::piped())
        .stderr(log)
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        });
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("無法啟動本機引擎 {}：{e}", binary.display()))?;
    let terminate = |child: &mut std::process::Child| {
        #[cfg(unix)]
        unsafe {
            libc::kill(-(child.id() as i32), libc::SIGKILL);
        }
        let _ = child.kill();
        let _ = child.wait();
    };
    let writer = input.map(|data| {
        let data = data.to_vec();
        let mut stdin = child.stdin.take().unwrap();
        std::thread::spawn(move || stdin.write_all(&data))
    });
    let stdout = child.stdout.take().unwrap();
    let (tx, rx) = mpsc::sync_channel(32);
    let malformed = std::sync::Arc::new(AtomicBool::new(false));
    let bad = malformed.clone();
    let reader = std::thread::spawn(move || {
        let mut source = BufReader::new(stdout);
        loop {
            let mut bytes = vec![];
            match (&mut source).take(1_000_001).read_until(b'\n', &mut bytes) {
                Ok(0) | Err(_) => break,
                _ => (),
            }
            if bytes.len() > 1_000_000 {
                bad.store(true, Ordering::Relaxed);
                break;
            }
            let Ok(line) = String::from_utf8(bytes) else {
                bad.store(true, Ordering::Relaxed);
                break;
            };
            if tx
                .send(line.trim_end_matches(['\n', '\r']).to_string())
                .is_err()
            {
                break;
            }
        }
    });
    let status = loop {
        while let Ok(value) = rx.try_recv() {
            line(&value);
        }
        if cancel.load(Ordering::Relaxed) || malformed.load(Ordering::Relaxed) {
            terminate(&mut child);
            drop(rx);
            let _ = reader.join();
            if let Some(writer) = writer {
                let _ = writer.join();
            }
            return Err(if malformed.load(Ordering::Relaxed) {
                "引擎輸出過大或編碼無效"
            } else {
                "工作已取消"
            }
            .into());
        }
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) => {}
            Err(e) => {
                terminate(&mut child);
                drop(rx);
                let _ = reader.join();
                return Err(e.to_string());
            }
        }
        std::thread::sleep(Duration::from_millis(40));
    };
    #[cfg(unix)]
    unsafe {
        libc::kill(-(child.id() as i32), libc::SIGKILL);
    }
    if let Some(writer) = writer {
        let _ = writer.join();
    }
    // Drain through EOF before joining; a bounded reader may still be sending its final result.
    for value in rx {
        line(&value);
    }
    let _ = reader.join();
    if !status.success() {
        let log = fs::read_to_string(log_path).unwrap_or_default();
        return Err(format!(
            "引擎執行失敗：{}",
            log.chars()
                .rev()
                .take(3000)
                .collect::<String>()
                .chars()
                .rev()
                .collect::<String>()
        ));
    }
    Ok(())
}
