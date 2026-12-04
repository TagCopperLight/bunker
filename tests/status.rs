use super::*;
use crate::{
    backup,
    support::{make_config, make_repo, mock_restic_store, path_target, write_file},
};

#[test]
fn collects_status_online_and_offline() {
    let dir = tempfile::tempdir().unwrap();
    let primary = make_repo(dir.path(), "local", true);
    let fallback = make_repo(dir.path(), "offsite", false);
    let restic = mock_restic_store(dir.path());

    let notes = dir.path().join("notes");
    write_file(&notes.join("a.txt"), "hello", 0o644);
    let t = path_target(dir.path(), "notes", vec![notes]);
    let config = make_config(dir.path(), primary, vec![fallback], vec![t]);

    backup::run_with_restic(&config, &[], &restic).unwrap();

    let online = collect(&config, false, &restic);
    assert_eq!(online.repos[0].reachable, Some(true));
    assert_eq!(online.repos[1].reachable, Some(false));
    let latest = online.targets[0].latest.as_ref().unwrap();
    assert_eq!(latest.repo, "local");
    assert_eq!(latest.hostname, "testhost");

    let human = format_human(&online);
    assert!(human.contains("local"), "{human}");
    assert!(human.contains("notes"), "{human}");

    let offline = collect(&config, true, &restic);
    assert_eq!(offline.repos[0].reachable, None);
    assert!(offline.targets[0].latest.is_none());
}
