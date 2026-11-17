use std::path::Path;
pub fn reveal(path: &Path) {
    #[cfg(target_os = "macos")]
    {
        let mut c = std::process::Command::new("open");
        if path.is_file() {
            c.arg("-R");
        }
        let _ = c.arg(path).spawn();
    }
    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new("explorer").arg(path).spawn();
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = std::process::Command::new("xdg-open")
            .arg(if path.is_file() {
                path.parent().unwrap_or(path)
            } else {
                path
            })
            .spawn();
    }
}

// Keep playback scheduling alive even when macOS stops drawing or naps the window.
pub struct PlaybackActivity {
    stop: std::sync::mpsc::Sender<()>,
    #[cfg(target_os = "macos")]
    activity:
        objc2::rc::Retained<objc2::runtime::ProtocolObject<dyn objc2_foundation::NSObjectProtocol>>,
}
impl PlaybackActivity {
    pub fn new(ctx: eframe::egui::Context) -> Self {
        let (stop, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            while matches!(
                receiver.recv_timeout(std::time::Duration::from_millis(100)),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout)
            ) {
                ctx.request_repaint();
            }
        });
        Self {
            stop,
            #[cfg(target_os = "macos")]
            activity: objc2_foundation::NSProcessInfo::processInfo()
                .beginActivityWithOptions_reason(
                    objc2_foundation::NSActivityOptions::UserInitiatedAllowingIdleSystemSleep,
                    &objc2_foundation::NSString::from_str("Reelume playback"),
                ),
        }
    }
}
impl Drop for PlaybackActivity {
    fn drop(&mut self) {
        let _ = self.stop.send(());
        #[cfg(target_os = "macos")]
        // The token is the retained activity returned by beginActivity, ended exactly once.
        unsafe {
            objc2_foundation::NSProcessInfo::processInfo().endActivity(&self.activity);
        }
    }
}
