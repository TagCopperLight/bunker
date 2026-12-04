use crate::{
    config::{Config, RepoConfig, Target},
    restic::Restic,
};
use std::{
    collections::BTreeMap,
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};

pub fn write_file(path: &Path, content: &str, mode: u32) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, content).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

pub fn mock_restic_store(dir: &Path) -> Restic {
    let script = dir.join("mock-restic");
    let body = r#"#!/usr/bin/env python3
import json
import os
import shutil
import sys
from pathlib import Path

repo = Path(os.environ["RESTIC_REPOSITORY"])
if not repo.exists():
    sys.stderr.write(f"repository {repo} unreachable\n")
    sys.exit(1)

pw_file = Path(os.environ["RESTIC_PASSWORD_FILE"])
if not pw_file.is_file():
    sys.stderr.write("missing password file\n")
    sys.exit(1)

cmd = sys.argv[1]
args = sys.argv[2:]
index_file = repo / "snapshots.json"
snaps = json.loads(index_file.read_text()) if index_file.exists() else []

if cmd == "backup":
    tags = []
    excludes = []
    paths = []
    i = 0
    while i < len(args):
        a = args[i]
        if a in ("--tag", "--exclude", "--retry-lock"):
            val = args[i + 1]
            if a == "--tag":
                tags.append(val)
            elif a == "--exclude":
                excludes.append(val)
            i += 2
        elif a == "--json":
            i += 1
        else:
            paths.append(a)
            i += 1
    sid = f"{len(snaps) + 1:08x}" + "0" * 56
    snap_dir = repo / "data" / sid
    snap_dir.mkdir(parents=True, exist_ok=True)
    total = 0
    for p in paths:
        src = Path(p)
        dest = snap_dir / p.lstrip("/")
        if src.is_dir():
            shutil.copytree(src, dest, symlinks=True)
            for root, _, files in os.walk(dest):
                for f in files:
                    total += (Path(root) / f).stat().st_size
        elif src.exists():
            dest.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(src, dest)
            total += dest.stat().st_size
    snaps.append({
        "id": sid,
        "short_id": sid[:8],
        "time": f"2026-12-05T00:00:{len(snaps) + 1:02d}Z",
        "hostname": "testhost",
        "paths": paths,
        "tags": tags,
    })
    index_file.write_text(json.dumps(snaps))
    print(json.dumps({
        "message_type": "summary",
        "snapshot_id": sid,
        "data_added": total,
        "total_bytes_processed": total,
    }))
elif cmd == "snapshots":
    tag = None
    i = 0
    while i < len(args):
        if args[i] == "--tag":
            tag = args[i + 1]
            i += 2
        elif args[i] == "--retry-lock":
            i += 2
        else:
            i += 1
    filtered = [s for s in snaps if tag is None or tag in s.get("tags", [])]
    print(json.dumps(filtered))
elif cmd == "restore":
    sid = args[0]
    target = None
    i = 1
    while i < len(args):
        if args[i] == "--target":
            target = Path(args[i + 1])
            i += 2
        elif args[i] == "--retry-lock":
            i += 2
        else:
            i += 1
    snap_dir = repo / "data" / sid
    if not snap_dir.exists():
        sys.stderr.write(f"snapshot {sid} not found\n")
        sys.exit(1)
    shutil.copytree(snap_dir, target, dirs_exist_ok=True, symlinks=True)
else:
    sys.stderr.write(f"unknown cmd {cmd}\n")
    sys.exit(1)
"#;
    write_file(&script, body, 0o755);
    Restic::with_program(script, "1m")
}

pub fn make_repo(root: &Path, name: &str, create_dir: bool) -> RepoConfig {
    let repo_dir = root.join(format!("repo-{name}"));
    if create_dir {
        fs::create_dir_all(&repo_dir).unwrap();
    }
    let pw = root.join(format!("{name}.password"));
    write_file(&pw, "secret\n", 0o600);
    RepoConfig {
        name: name.to_owned(),
        url: repo_dir.display().to_string(),
        password_file: pw,
        env: Vec::new(),
    }
}

pub fn make_config(
    root: &Path,
    primary: RepoConfig,
    fallbacks: Vec<RepoConfig>,
    targets: Vec<Target>,
) -> Config {
    let primary_name = primary.name.clone();
    let fallback_names = fallbacks.iter().map(|r| r.name.clone()).collect();
    let mut repos = BTreeMap::new();
    repos.insert(primary.name.clone(), primary);
    for fb in fallbacks {
        repos.insert(fb.name.clone(), fb);
    }
    Config {
        primary: primary_name,
        fallbacks: fallback_names,
        staging_dir: root.join("staging"),
        lock_retry: "1m".to_owned(),
        repos,
        targets,
    }
}

pub fn path_target(root: &Path, name: &str, paths: Vec<PathBuf>) -> Target {
    Target {
        name: name.to_owned(),
        source: root.join(format!("{name}.toml")),
        paths,
        exclude: Vec::new(),
        dump: None,
        restore: None,
        user: None,
        data_paths: Vec::new(),
        allow_empty: false,
    }
}
