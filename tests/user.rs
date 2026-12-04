use super::*;

#[test]
fn parses_passwd_and_groups() {
    let passwd = "root:x:0:0:root:/root:/bin/bash\nservices:x:990:990:svc:/var/lib/services:/usr/bin/nologin\n";
    let users = parse_passwd_file(passwd).unwrap();
    assert_eq!(users.len(), 2);
    assert_eq!(users[1].name, "services");
    assert_eq!(users[1].uid, 990);
    assert_eq!(users[1].gid, 990);
    assert_eq!(users[1].home, PathBuf::from("/var/lib/services"));

    let group = "wheel:x:10:alice,services\ndocker:x:980:services\nother:x:100:bob\n";
    let gids = parse_groups_for(group, "services", 990).unwrap();
    assert_eq!(gids, vec![10, 980, 990]);
}

#[test]
fn runs_shell_with_expected_env() {
    let me = current().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let out_file = dir.path().join("env.txt");
    let script = format!(
        "printf '%s|%s|%s|%s' \"$BUNKER_TARGET\" \"$BUNKER_DUMP_DIR\" \"$HOME\" \"$XDG_RUNTIME_DIR\" > \"{}\"",
        out_file.display()
    );
    me.run_shell(
        &script,
        &[("BUNKER_TARGET", "photos"), ("BUNKER_DUMP_DIR", "/tmp/d")],
    )
    .unwrap();
    let got = fs::read_to_string(&out_file).unwrap();
    assert_eq!(
        got,
        format!("photos|/tmp/d|{}|/run/user/{}", me.home.display(), me.uid)
    );
}

#[test]
fn fails_on_nonzero_shell_exit() {
    let me = current().unwrap();
    let err = me
        .run_shell("echo bad >&2; exit 7", &[])
        .unwrap_err()
        .to_string();
    assert!(err.contains("exited with status 7"), "{err}");
    assert!(err.contains("bad"), "{err}");
}
