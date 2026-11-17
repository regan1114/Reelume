use reelume_native::{
    jobs::{self, Job},
    media::Runtime,
    render::ExportSettings,
    workspace::Workspace,
};
use std::sync::atomic::{AtomicBool, Ordering};
#[test]
fn damaged_records_do_not_hide_healthy_jobs_or_overwrite_originals() {
    let dir = tempfile::tempdir().unwrap();
    let mut project = reelume_native::project::Project::default();
    project.clips.push(reelume_native::editing::new_clip(
        "shape", "main", 0, 60, "測試",
    ));
    let mut job = Job::new(
        project,
        vec![],
        ExportSettings {
            resolution: 360,
            high_quality: false,
            hardware: false,
        },
        dir.path().join("output.mp4"),
    )
    .unwrap();
    job.state = "running".into();
    job.save(dir.path()).unwrap();
    let broken = dir.path().join("exports/broken.json");
    let mismatch = dir.path().join("exports/wrong-id.json");
    let bytes = serde_json::to_vec(&job).unwrap();
    std::fs::write(&broken, b"{unfinished").unwrap();
    std::fs::write(&mismatch, &bytes).unwrap();
    let (jobs, warnings) = jobs::list_with_warnings(dir.path(), true).unwrap();
    assert_eq!(jobs.len(), 1);
    assert_eq!(jobs[0].id, job.id);
    assert_eq!(jobs[0].state, "paused");
    assert_eq!(warnings.len(), 2);
    assert_eq!(std::fs::read(&broken).unwrap(), b"{unfinished");
    assert_eq!(std::fs::read(&mismatch).unwrap(), bytes);
    assert_eq!(jobs::list(dir.path(), false).unwrap().len(), 1);
}
#[test]
#[ignore = "requires actual FFmpeg and fonts"]
fn interrupted_export_reuses_completed_segments_and_survives_restart() {
    let dir = tempfile::tempdir().unwrap();
    let mut w = Workspace::open(dir.path().into()).unwrap();
    let p = w.demo().unwrap();
    let rt = Runtime::discover();
    let output = dir.path().join("final.mp4");
    std::fs::write(&output, b"keep previous output").unwrap();
    let mut job = Job::new(
        p,
        w.media.clone(),
        ExportSettings {
            resolution: 360,
            high_quality: false,
            hardware: false,
        },
        output.clone(),
    )
    .unwrap();
    job.save(dir.path()).unwrap();
    let cancel = AtomicBool::new(false);
    assert!(
        job.run(&rt, dir.path(), &cancel, |v| {
            if v >= 0.2 {
                cancel.store(true, Ordering::Relaxed);
            }
        })
        .is_err()
    );
    assert_eq!(std::fs::read(&output).unwrap(), b"keep previous output");
    let work = dir.path().join("exports").join(job.id.to_string());
    let complete = std::fs::read_dir(&work)
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| {
            e.file_name().to_string_lossy().starts_with("segment-")
                && !e.file_name().to_string_lossy().contains("partial")
        })
        .count();
    assert!(complete > 0);
    let mut restored = jobs::list(dir.path(), true).unwrap().remove(0);
    assert_eq!(restored.state, "paused");
    cancel.store(false, Ordering::Relaxed);
    restored.run(&rt, dir.path(), &cancel, |_| {}).unwrap();
    assert_eq!(restored.state, "completed");
    assert!(!work.exists());
    assert!((rt.probe(&output).unwrap().duration - 12.0).abs() < 0.1);
    restored.remove(dir.path()).unwrap();
    assert!(jobs::list(dir.path(), false).unwrap().is_empty());
    assert!(
        output.is_file(),
        "removing a job must preserve the finished video"
    );
}
