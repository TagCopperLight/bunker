use super::*;

#[test]
fn parses_rfc3339_across_timezones() {
    let utc = parse_rfc3339_nanos("2026-12-05T10:00:00Z").unwrap();
    let offset = parse_rfc3339_nanos("2026-12-05T12:00:00+02:00").unwrap();
    assert_eq!(utc, offset);

    let later = parse_rfc3339_nanos("2026-12-05T10:00:00.500Z").unwrap();
    assert!(later > utc);
}

#[test]
fn picks_latest_and_finds_by_prefix() {
    let snaps = vec![
        Snapshot {
            id: "1111aaaa0000".into(),
            short_id: "1111aaaa".into(),
            time: "2026-12-04T10:00:00Z".into(),
            hostname: "host-a".into(),
            paths: vec![],
            tags: vec!["target:photos".into()],
        },
        Snapshot {
            id: "2222bbbb0000".into(),
            short_id: "2222bbbb".into(),
            time: "2026-12-05T08:00:00+02:00".into(),
            hostname: "host-b".into(),
            paths: vec![],
            tags: vec!["target:photos".into()],
        },
        Snapshot {
            id: "2222cccc0000".into(),
            short_id: "2222cccc".into(),
            time: "2026-12-05T09:00:00Z".into(),
            hostname: "host-b".into(),
            paths: vec![],
            tags: vec!["target:notes".into()],
        },
    ];

    let latest = latest_for_target(&snaps, "photos").unwrap();
    assert_eq!(latest.short_id, "2222bbbb");

    let by_prefix = find_snapshot(&snaps, "photos", Some("1111"))
        .unwrap()
        .unwrap();
    assert_eq!(by_prefix.short_id, "1111aaaa");

    assert!(
        find_snapshot(&snaps, "photos", Some("2222cc"))
            .unwrap()
            .is_none()
    );
}

#[test]
fn parses_backup_summary_json() {
    let raw = br#"{"message_type":"status","percent_done":0.5}
{"message_type":"summary","snapshot_id":"abcdef1234567890","data_added":4096,"total_bytes_processed":8192,"files_new":3,"files_changed":2,"files_unmodified":10,"total_files_processed":15}
"#;
    let summary = parse_backup_summary(raw).unwrap();
    assert_eq!(summary.short_id, "abcdef12");
    assert_eq!(summary.data_added, 4096);
    assert_eq!(summary.total_bytes_processed, 8192);
    assert_eq!(summary.files_new, 3);
    assert_eq!(summary.files_changed, 2);
    assert_eq!(summary.files_unmodified, 10);
    assert_eq!(summary.total_files_processed, 15);
}

#[test]
fn scopes_relative_excludes_to_target_paths() {
    let paths = vec![PathBuf::from("/srv/app"), PathBuf::from("/srv/extra/")];
    let exclude = vec![
        "app.db".into(),
        "thumbs/".into(),
        "**/cache/".into(),
        "./tmp/*.log".into(),
        "/srv/app/pinned.db".into(),
        "   ".into(),
    ];
    let scoped = scoped_excludes(&paths, &exclude);
    assert_eq!(
        scoped,
        vec![
            "/srv/app/app.db",
            "/srv/app/**/app.db",
            "/srv/extra/app.db",
            "/srv/extra/**/app.db",
            "/srv/app/thumbs/",
            "/srv/app/**/thumbs/",
            "/srv/extra/thumbs/",
            "/srv/extra/**/thumbs/",
            "/srv/app/cache/",
            "/srv/app/**/cache/",
            "/srv/extra/cache/",
            "/srv/extra/**/cache/",
            "/srv/app/tmp/*.log",
            "/srv/app/**/tmp/*.log",
            "/srv/extra/tmp/*.log",
            "/srv/extra/**/tmp/*.log",
            "/srv/app/pinned.db",
        ]
    );
}

#[test]
fn picks_default_cache_dir_only_when_env_lacks_cache_and_home() {
    let env = |pairs: &[(&str, &str)]| {
        let pairs: Vec<(String, OsString)> = pairs
            .iter()
            .map(|(k, v)| ((*k).into(), OsString::from(v)))
            .collect();
        move |key: &str| pairs.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone())
    };

    assert_eq!(default_cache_dir(env(&[("HOME", "/root")]), true), None);
    assert_eq!(
        default_cache_dir(env(&[("XDG_CACHE_HOME", "/cache")]), true),
        None
    );
    assert_eq!(
        default_cache_dir(env(&[("RESTIC_CACHE_DIR", "/custom")]), true),
        None
    );
    assert_eq!(
        default_cache_dir(env(&[("CACHE_DIRECTORY", "/var/cache/custom")]), true),
        Some(PathBuf::from("/var/cache/custom"))
    );
    assert_eq!(
        default_cache_dir(env(&[("HOME", "")]), true),
        Some(PathBuf::from("/var/cache/bunker"))
    );
    assert_eq!(
        default_cache_dir(env(&[]), false),
        Some(std::env::temp_dir().join("bunker-cache"))
    );
}
