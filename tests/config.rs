use super::*;
use crate::support::write_file;

#[test]
fn rejects_embedded_credentials_in_url() {
    assert!(url_has_embedded_credentials(
        "rest:https://alice:secret@backup.example/repo"
    ));
    assert!(url_has_embedded_credentials(
        "rest:http://alice@backup.example/repo"
    ));
    assert!(url_has_embedded_credentials(
        "s3:https://key:secret@s3.example/bucket"
    ));
    assert!(url_has_embedded_credentials(
        "sftp://alice:secret@host/repo"
    ));
    assert!(!url_has_embedded_credentials(
        "rest:https://backup.example/repo"
    ));
    assert!(!url_has_embedded_credentials("sftp:alice@host:/srv/repo"));
    assert!(!url_has_embedded_credentials("/srv/backups/repo"));
}

#[test]
fn parses_env_files() {
    let text =
        "RESTIC_REST_USERNAME=machine1\nexport RESTIC_REST_PASSWORD=\"pa\\nss\"\nPLAIN='a=b'\n";
    let vars = parse_env_file(text).unwrap();
    assert_eq!(
        vars,
        vec![
            ("RESTIC_REST_USERNAME".to_owned(), "machine1".to_owned()),
            ("RESTIC_REST_PASSWORD".to_owned(), "pa\nss".to_owned()),
            ("PLAIN".to_owned(), "a=b".to_owned()),
        ]
    );
    assert!(parse_env_file("NO_EQUALS").is_err());
    assert!(parse_env_file("KEY=\"unterminated").is_err());
}

#[test]
fn loads_valid_config_and_discovers_targets() {
    let dir = tempfile::tempdir().unwrap();
    let pw = dir.path().join("local.pw");
    let env = dir.path().join("local.env");
    write_file(&pw, "pass\n", 0o600);
    write_file(
        &env,
        "RESTIC_REST_USERNAME=u\nRESTIC_REST_PASSWORD=p\n",
        0o600,
    );

    let t1 = dir.path().join("targets.d/docs.toml");
    write_file(
        &t1,
        "name = \"docs\"\npaths = [\"/srv/docs/\"]\nexclude = [\"cache/\"]\n",
        0o644,
    );
    let t2 = dir.path().join("services/photos/backup.toml");
    write_file(
        &t2,
        "name = \"photos\"\npaths = [\"/srv/photos/lib\"]\ndata_paths = [\"/srv/photos/pg\"]\ndump = \"true\"\nrestore = \"true\"\n",
        0o644,
    );

    let cfg_path = dir.path().join("config.toml");
    write_file(
        &cfg_path,
        &format!(
            r#"
primary = "local"
targets = ["{}/targets.d/*.toml", "{}/services/*/backup.toml"]
staging_dir = "{}/staging"

[repos.local]
url = "rest:https://backup.example/repo"
password_file = "{}"
env_file = "{}"
"#,
            dir.path().display(),
            dir.path().display(),
            dir.path().display(),
            pw.display(),
            env.display(),
        ),
        0o644,
    );

    let config = Config::load_with_root(&cfg_path, false).unwrap();
    assert_eq!(config.primary, "local");
    assert_eq!(config.lock_retry, DEFAULT_LOCK_RETRY);
    assert_eq!(config.targets.len(), 2);
    assert_eq!(config.targets[0].name, "docs");
    assert_eq!(config.targets[0].paths, vec![PathBuf::from("/srv/docs")]);
    assert_eq!(config.targets[1].name, "photos");
    assert_eq!(config.primary_repo().env.len(), 2);
}

#[test]
fn rejects_duplicate_target_names_and_dump_without_restore() {
    let dir = tempfile::tempdir().unwrap();
    let pw = dir.path().join("local.pw");
    write_file(&pw, "pass\n", 0o600);

    write_file(
        &dir.path().join("t/a.toml"),
        "name = \"same\"\npaths = [\"/srv/a\"]\n",
        0o644,
    );
    write_file(
        &dir.path().join("t/b.toml"),
        "name = \"same\"\npaths = [\"/srv/b\"]\n",
        0o644,
    );

    let cfg_path = dir.path().join("config.toml");
    write_file(
        &cfg_path,
        &format!(
            "primary = \"local\"\ntargets = [\"{}/t/*.toml\"]\nstaging_dir = \"{}/s\"\n[repos.local]\nurl = \"/tmp/r\"\npassword_file = \"{}\"\n",
            dir.path().display(),
            dir.path().display(),
            pw.display()
        ),
        0o644,
    );
    let err = Config::load_with_root(&cfg_path, false)
        .unwrap_err()
        .to_string();
    assert!(err.contains("duplicate target name"), "{err}");

    fs::remove_file(dir.path().join("t/b.toml")).unwrap();
    write_file(
        &dir.path().join("t/a.toml"),
        "name = \"db\"\ndump = \"pg_dump\"\n",
        0o644,
    );
    let err = Config::load_with_root(&cfg_path, false)
        .unwrap_err()
        .to_string();
    assert!(err.contains("without restore"), "{err}");
}

#[test]
fn rejects_relative_paths_and_invalid_names() {
    let dir = tempfile::tempdir().unwrap();
    let pw = dir.path().join("local.pw");
    write_file(&pw, "pass\n", 0o600);
    let cfg_path = dir.path().join("config.toml");
    write_file(
        &cfg_path,
        &format!(
            "primary = \"local\"\ntargets = [\"{}/t/*.toml\"]\nstaging_dir = \"{}/s\"\n[repos.local]\nurl = \"/tmp/r\"\npassword_file = \"{}\"\n",
            dir.path().display(),
            dir.path().display(),
            pw.display()
        ),
        0o644,
    );

    write_file(
        &dir.path().join("t/a.toml"),
        "name = \"bad/name\"\npaths = [\"/srv/a\"]\n",
        0o644,
    );
    assert!(Config::load_with_root(&cfg_path, false).is_err());

    write_file(
        &dir.path().join("t/a.toml"),
        "name = \"good\"\npaths = [\"relative/path\"]\n",
        0o644,
    );
    assert!(Config::load_with_root(&cfg_path, false).is_err());
}
