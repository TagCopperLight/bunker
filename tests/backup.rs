use super::*;
use crate::support::{make_config, make_repo, mock_restic_store, path_target, write_file};

#[test]
fn empty_paths_guard_respects_excludes_and_allow_empty() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("data");
    fs::create_dir_all(root.join("thumbs")).unwrap();
    write_file(&root.join("thumbs/a.jpg"), "thumb", 0o644);

    assert!(check_paths_non_empty(std::slice::from_ref(&root), &["thumbs/".into()]).is_err());

    write_file(&root.join("photo.jpg"), "real", 0o644);
    check_paths_non_empty(std::slice::from_ref(&root), &["thumbs/".into()]).unwrap();

    assert!(check_paths_non_empty(&[dir.path().join("missing")], &[]).is_err());
}

#[test]
fn backup_isolates_failures_and_cleans_staging() {
    let dir = tempfile::tempdir().unwrap();
    let repo = make_repo(dir.path(), "primary", true);
    let restic = mock_restic_store(dir.path());

    let good_dir = dir.path().join("good");
    write_file(&good_dir.join("hello.txt"), "hello", 0o644);

    let mut bad = path_target(dir.path(), "a-bad-dump", vec![]);
    bad.dump = Some("printf '' > \"$BUNKER_DUMP_DIR/empty.sql\"".into());
    bad.restore = Some("true".into());

    let mut good = path_target(dir.path(), "b-good", vec![good_dir]);
    good.dump = Some("echo dumpdata > \"$BUNKER_DUMP_DIR/db.dump\"".into());
    good.restore = Some("true".into());

    let config = make_config(dir.path(), repo.clone(), vec![], vec![bad, good]);
    fs::create_dir_all(config.staging_dir.join("stale-leftover")).unwrap();

    let err = run_with_restic(&config, &[], &restic).unwrap_err();
    assert!(err.to_string().contains("1 target backup(s) failed"));

    assert!(!config.staging_dir.join("stale-leftover").exists());
    assert!(!config.staging_dir.join("a-bad-dump").exists());
    assert!(!config.staging_dir.join("b-good").exists());

    let snaps = restic.snapshots(&repo, None).unwrap();
    assert_eq!(snaps.len(), 1);
    assert!(snaps[0].has_tag("target:b-good"));
}

#[test]
fn allow_empty_target_and_subset_selection_and_lock() {
    let dir = tempfile::tempdir().unwrap();
    let repo = make_repo(dir.path(), "primary", true);
    let restic = mock_restic_store(dir.path());

    let empty_dir = dir.path().join("empty");
    fs::create_dir_all(&empty_dir).unwrap();
    let mut allowed = path_target(dir.path(), "empty-ok", vec![empty_dir]);
    allowed.allow_empty = true;

    let other_dir = dir.path().join("other");
    write_file(&other_dir.join("x.txt"), "x", 0o644);
    let other = path_target(dir.path(), "other", vec![other_dir]);

    let config = make_config(dir.path(), repo.clone(), vec![], vec![allowed, other]);

    run_with_restic(&config, &["empty-ok".to_owned()], &restic).unwrap();
    let snaps = restic.snapshots(&repo, None).unwrap();
    assert_eq!(snaps.len(), 1);
    assert!(snaps[0].has_tag("target:empty-ok"));

    assert!(run_with_restic(&config, &["nonexistent".to_owned()], &restic).is_err());

    let _lock = acquire_staging(&config.staging_dir).unwrap();
    let err = acquire_staging(&config.staging_dir)
        .err()
        .unwrap()
        .to_string();
    assert!(err.contains("another bunker command is running"), "{err}");
}

#[test]
fn dump_guard_rejects_excluded_dump_and_allows_scoped_relative_excludes() {
    let dir = tempfile::tempdir().unwrap();
    let live = dir.path().join("srv/app");
    let dump = dir.path().join("staging/app");
    write_file(&live.join("app.db"), "live", 0o644);
    write_file(&dump.join("app.db"), "dump", 0o644);

    let scoped = restic::scoped_excludes(std::slice::from_ref(&live), &["app.db".into()]);
    check_dump_not_excluded(&dump, &scoped).unwrap();

    let abs_file = dump.join("app.db").to_string_lossy().into_owned();
    let err = check_dump_not_excluded(&dump, &[abs_file])
        .unwrap_err()
        .to_string();
    assert!(err.contains("is matched by exclude patterns"), "{err}");

    let abs_parent = format!("{}/", dir.path().join("staging").display());
    let err = check_dump_not_excluded(&dump, &[abs_parent])
        .unwrap_err()
        .to_string();
    assert!(err.contains("is matched by exclude patterns"), "{err}");
}
