use reelume_native::{media::Runtime, portable, workspace::Workspace};
use std::sync::atomic::AtomicBool;
#[test]
#[ignore = "requires FFprobe for actual image metadata"]
fn portable_roundtrip_checks_bytes_and_does_not_commit_corrupt_files() {
    let source = tempfile::tempdir().unwrap();
    let mut w = Workspace::open(source.path().into()).unwrap();
    let p = w.demo().unwrap();
    let pack = source.path().join("project.mycutpack");
    let cancel = AtomicBool::new(false);
    portable::export(&p, &w.media, &pack, &cancel, |_| {}).unwrap();
    let dest = tempfile::tempdir().unwrap();
    let mut restored = Workspace::open(dest.path().into()).unwrap();
    let prepared =
        portable::prepare_import(&Runtime::discover(), dest.path(), &pack, &cancel, |_| {})
            .unwrap();
    let imported = prepared.commit(&mut restored).unwrap();
    assert_ne!(imported.id, p.id);
    assert_eq!(imported.clips.len(), p.clips.len());
    assert_eq!(restored.media.len(), 1);
    assert!(restored.media[0].path.is_file());
    assert_ne!(restored.media[0].id, w.media[0].id);
    assert_eq!(
        std::fs::read(&restored.media[0].path).unwrap(),
        std::fs::read(&w.media[0].path).unwrap()
    );
    let mut bytes = std::fs::read(&pack).unwrap();
    let last = bytes.len() - 1;
    bytes[last] ^= 1;
    std::fs::write(&pack, bytes).unwrap();
    let count = std::fs::read_dir(dest.path().join("media"))
        .unwrap()
        .count();
    assert!(
        portable::prepare_import(&Runtime::discover(), dest.path(), &pack, &cancel, |_| {})
            .is_err()
    );
    assert_eq!(
        count,
        std::fs::read_dir(dest.path().join("media"))
            .unwrap()
            .count()
    );
    cancel.store(true, std::sync::atomic::Ordering::Relaxed);
    let before = std::fs::read(&pack).unwrap();
    assert!(portable::export(&p, &w.media, &pack, &cancel, |_| {}).is_err());
    assert_eq!(before, std::fs::read(&pack).unwrap());
}
