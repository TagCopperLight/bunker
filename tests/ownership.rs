use super::*;
use crate::support::write_file;

#[test]
fn credential_mode_checks() {
    let dir = tempfile::tempdir().unwrap();
    let ok = dir.path().join("ok.pw");
    write_file(&ok, "secret", 0o600);
    check_credential_file(&ok, false).unwrap();

    let strict = dir.path().join("strict.pw");
    write_file(&strict, "secret", 0o400);
    check_credential_file(&strict, false).unwrap();

    let group_readable = dir.path().join("bad.pw");
    write_file(&group_readable, "secret", 0o640);
    let err = check_credential_file(&group_readable, false)
        .unwrap_err()
        .to_string();
    assert!(err.contains("0600"), "{err}");
}

#[test]
fn rejects_writable_parent_or_non_root_when_root_enforced() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("config.toml");
    write_file(&file, "", 0o600);
    let err = check_config_file(&file, true).unwrap_err().to_string();
    assert!(
        err.contains("writable by group or others") || err.contains("owned by root"),
        "{err}"
    );
}
