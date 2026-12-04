use super::*;
use crate::support::{make_config, make_repo, mock_restic_store, path_target, write_file};

#[test]
fn detects_existing_data_correctly() {
    let dir = tempfile::tempdir().unwrap();
    let empty_dir = dir.path().join("empty");
    fs::create_dir_all(&empty_dir).unwrap();
    let missing = dir.path().join("missing");

    let target = path_target(dir.path(), "t", vec![empty_dir.clone(), missing]);
    assert!(detect_existing_data(&target).unwrap().is_empty());

    write_file(&empty_dir.join("file.txt"), "hi", 0o644);
    let existing = detect_existing_data(&target).unwrap();
    assert_eq!(existing.paths, vec![empty_dir]);
    assert!(!existing.unknown_live_data);

    let mut unknown = path_target(dir.path(), "dump-only", vec![]);
    unknown.dump = Some("true".into());
    unknown.restore = Some("true".into());
    let existing = detect_existing_data(&unknown).unwrap();
    assert!(existing.unknown_live_data);
    assert!(!existing.is_empty());
}

#[test]
fn restore_refuses_overwrite_non_interactively_and_replaces_cleanly_when_confirmed() {
    let dir = tempfile::tempdir().unwrap();
    let repo = make_repo(dir.path(), "primary", true);
    let restic = mock_restic_store(dir.path());

    let data = dir.path().join("app");
    write_file(&data.join("keep.txt"), "v1", 0o644);

    let target = path_target(dir.path(), "app", vec![data.clone()]);
    let config = make_config(dir.path(), repo, vec![], vec![target]);
    backup::run_with_restic(&config, &[], &restic).unwrap();

    write_file(&data.join("keep.txt"), "v2", 0o644);
    write_file(&data.join("extra.txt"), "leftover", 0o644);

    let opts = RestoreOptions {
        selection: Selection::One {
            target: "app".into(),
            snapshot: None,
        },
        repo: None,
        overwrite: false,
    };
    let err = run_with_restic(&config, &opts, &mut Prompt::non_interactive(), &restic)
        .unwrap_err()
        .to_string();
    assert!(err.contains("existing data"), "{err}");
    assert_eq!(fs::read_to_string(data.join("keep.txt")).unwrap(), "v2");

    run_with_restic(&config, &opts, &mut Prompt::answering(&["n"]), &restic).unwrap();
    assert_eq!(fs::read_to_string(data.join("keep.txt")).unwrap(), "v2");

    run_with_restic(&config, &opts, &mut Prompt::answering(&["y"]), &restic).unwrap();
    assert_eq!(fs::read_to_string(data.join("keep.txt")).unwrap(), "v1");
    assert!(!data.join("extra.txt").exists());
}

#[test]
fn failed_restore_command_rolls_back_previous_data() {
    let dir = tempfile::tempdir().unwrap();
    let repo = make_repo(dir.path(), "primary", true);
    let restic = mock_restic_store(dir.path());

    let files = dir.path().join("files");
    let db = dir.path().join("pgdata");
    write_file(&files.join("a.txt"), "backup-v1", 0o644);
    write_file(&db.join("pg.dat"), "old-db", 0o644);

    let mut target = path_target(dir.path(), "photos", vec![files.clone()]);
    target.data_paths = vec![db.clone()];
    target.dump = Some("echo sql-dump > \"$BUNKER_DUMP_DIR/db.sql\"".into());
    target.restore = Some("echo broken > /dev/null; exit 1".into());

    let config = make_config(dir.path(), repo, vec![], vec![target]);
    backup::run_with_restic(&config, &[], &restic).unwrap();

    write_file(&files.join("a.txt"), "live-v2", 0o644);
    write_file(&db.join("pg.dat"), "live-db", 0o644);

    let opts = RestoreOptions {
        selection: Selection::One {
            target: "photos".into(),
            snapshot: None,
        },
        repo: None,
        overwrite: true,
    };
    assert!(run_with_restic(&config, &opts, &mut Prompt::non_interactive(), &restic).is_err());

    assert_eq!(fs::read_to_string(files.join("a.txt")).unwrap(), "live-v2");
    assert_eq!(fs::read_to_string(db.join("pg.dat")).unwrap(), "live-db");
    assert!(!config.staging_dir.join("photos").exists());
}

#[test]
fn restore_uses_fallback_and_skips_missing_target_on_all() {
    let dir = tempfile::tempdir().unwrap();
    let primary = make_repo(dir.path(), "primary", false);
    let fallback = make_repo(dir.path(), "fallback", true);
    let restic = mock_restic_store(dir.path());

    let notes_dir = dir.path().join("notes");
    write_file(&notes_dir.join("n.md"), "from-fallback", 0o644);

    let t_notes = path_target(dir.path(), "notes", vec![notes_dir.clone()]);
    let t_brand_new = path_target(dir.path(), "brand-new", vec![dir.path().join("brand-new")]);

    let seed_cfg = make_config(dir.path(), fallback.clone(), vec![], vec![t_notes.clone()]);
    backup::run_with_restic(&seed_cfg, &[], &restic).unwrap();

    fs::remove_dir_all(&notes_dir).unwrap();

    let cfg = make_config(
        dir.path(),
        primary,
        vec![fallback],
        vec![t_notes, t_brand_new],
    );
    let opts = RestoreOptions {
        selection: Selection::All,
        repo: None,
        overwrite: false,
    };
    run_with_restic(&cfg, &opts, &mut Prompt::non_interactive(), &restic).unwrap();

    assert_eq!(
        fs::read_to_string(notes_dir.join("n.md")).unwrap(),
        "from-fallback"
    );
}

#[test]
fn restore_all_fails_when_no_repo_is_reachable() {
    let dir = tempfile::tempdir().unwrap();
    let primary = make_repo(dir.path(), "primary", false);
    let fallback = make_repo(dir.path(), "fallback", false);
    let restic = mock_restic_store(dir.path());

    let t = path_target(dir.path(), "notes", vec![dir.path().join("notes")]);
    let cfg = make_config(dir.path(), primary, vec![fallback], vec![t]);
    let opts = RestoreOptions {
        selection: Selection::All,
        repo: None,
        overwrite: false,
    };
    let err = run_with_restic(&cfg, &opts, &mut Prompt::non_interactive(), &restic)
        .unwrap_err()
        .to_string();
    assert!(err.contains("no repository reachable"), "{err}");
}

#[test]
fn restores_dump_and_specific_snapshot_and_explicit_repo() {
    let dir = tempfile::tempdir().unwrap();
    let primary = make_repo(dir.path(), "primary", true);
    let fallback = make_repo(dir.path(), "fallback", true);
    let restic = mock_restic_store(dir.path());

    let files = dir.path().join("files");
    let db = dir.path().join("db");
    write_file(&files.join("v.txt"), "v1", 0o644);
    fs::create_dir_all(&db).unwrap();

    let mut target = path_target(dir.path(), "svc", vec![files.clone()]);
    target.data_paths = vec![db.clone()];
    target.dump = Some(format!(
        "cat \"{}\" > \"$BUNKER_DUMP_DIR/state.txt\"",
        files.join("v.txt").display()
    ));
    target.restore = Some(format!(
        "cp \"$BUNKER_DUMP_DIR/state.txt\" \"{}/restored.txt\"",
        db.display()
    ));

    let cfg = make_config(dir.path(), primary.clone(), vec![fallback], vec![target]);
    backup::run_with_restic(&cfg, &[], &restic).unwrap();
    let snap1 = restic.snapshots(&primary, None).unwrap()[0]
        .short_id
        .clone();

    write_file(&files.join("v.txt"), "v2", 0o644);
    backup::run_with_restic(&cfg, &[], &restic).unwrap();

    fs::remove_dir_all(&files).unwrap();
    fs::remove_dir_all(&db).unwrap();
    fs::create_dir_all(&db).unwrap();

    let opts = RestoreOptions {
        selection: Selection::One {
            target: "svc".into(),
            snapshot: Some(snap1),
        },
        repo: None,
        overwrite: false,
    };
    run_with_restic(&cfg, &opts, &mut Prompt::non_interactive(), &restic).unwrap();
    assert_eq!(fs::read_to_string(files.join("v.txt")).unwrap(), "v1");
    assert_eq!(fs::read_to_string(db.join("restored.txt")).unwrap(), "v1");
    assert!(!cfg.staging_dir.join("svc").exists());

    let explicit_fallback = RestoreOptions {
        selection: Selection::One {
            target: "svc".into(),
            snapshot: None,
        },
        repo: Some("fallback".into()),
        overwrite: true,
    };
    let err = run_with_restic(
        &cfg,
        &explicit_fallback,
        &mut Prompt::non_interactive(),
        &restic,
    )
    .unwrap_err()
    .to_string();
    assert!(err.contains("no snapshot found"), "{err}");
}
