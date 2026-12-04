use crate::{
    backup::{self, DirGuard, remove_if_exists},
    config::{Config, RepoConfig, Target},
    prompt::Prompt,
    restic::{self, Restic, Snapshot},
    user,
};
use anyhow::{Context, Result, bail};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{self, Write},
    os::unix::fs::{MetadataExt, PermissionsExt, lchown, symlink},
    path::{Path, PathBuf},
};

#[derive(Clone, Debug)]
pub enum Selection {
    One {
        target: String,
        snapshot: Option<String>,
    },
    All,
}

#[derive(Clone, Debug)]
pub struct RestoreOptions {
    pub selection: Selection,
    pub repo: Option<String>,
    pub overwrite: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExistingData {
    pub paths: Vec<PathBuf>,
    pub unknown_live_data: bool,
}

impl ExistingData {
    pub fn is_empty(&self) -> bool {
        self.paths.is_empty() && !self.unknown_live_data
    }
}

pub fn run(config: &Config, options: &RestoreOptions, prompt: &mut Prompt) -> Result<()> {
    let restic = Restic::new(&config.lock_retry);
    run_with_restic(config, options, prompt, &restic)
}

pub fn run_with_restic(
    config: &Config,
    options: &RestoreOptions,
    prompt: &mut Prompt,
    restic: &Restic,
) -> Result<()> {
    let repos = config.restore_repos(options.repo.as_deref())?;
    let staging = backup::acquire_staging(&config.staging_dir)?;
    let mut cache = RepoCache::new(&repos, restic);

    match &options.selection {
        Selection::One { target, snapshot } => {
            let target = config.target(target)?;
            match cache.resolve(target, snapshot.as_deref())? {
                Resolved::Found { repo, snapshot } => restore_one(
                    config,
                    target,
                    &repo,
                    &snapshot,
                    staging.dir(),
                    options.overwrite,
                    restic,
                    prompt,
                ),
                Resolved::NotFound { reachable, errors } => {
                    if reachable == 0 {
                        bail!(
                            "no repository reachable for target {}: {}",
                            target.name,
                            format_repo_errors(&errors)
                        );
                    }
                    match snapshot {
                        Some(id) => bail!("snapshot {id} not found for target {}", target.name),
                        None => bail!("no snapshot found for target {}", target.name),
                    }
                }
            }
        }
        Selection::All => {
            if config.targets.is_empty() {
                return Ok(());
            }
            let mut resolved = Vec::with_capacity(config.targets.len());
            for target in &config.targets {
                let found = cache.resolve(target, None)?;
                resolved.push((target, found));
            }
            if cache.reachable_count() == 0 {
                bail!(
                    "no repository reachable: {}",
                    format_repo_errors(&cache.errors())
                );
            }

            let mut failed = 0usize;
            for (target, found) in resolved {
                match found {
                    Resolved::Found { repo, snapshot } => {
                        if let Err(err) = restore_one(
                            config,
                            target,
                            &repo,
                            &snapshot,
                            staging.dir(),
                            options.overwrite,
                            restic,
                            prompt,
                        ) {
                            failed += 1;
                            eprintln!("Error: restore {} failed: {err:#}", target.name);
                        }
                    }
                    Resolved::NotFound { .. } => {
                        eprintln!(
                            "Warning: no snapshot found for target {}; skipping",
                            target.name
                        );
                    }
                }
            }
            if failed > 0 {
                bail!("{failed} target restore(s) failed");
            }
            Ok(())
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn restore_one(
    config: &Config,
    target: &Target,
    repo: &RepoConfig,
    snapshot: &Snapshot,
    staging_dir: &Path,
    overwrite: bool,
    restic: &Restic,
    prompt: &mut Prompt,
) -> Result<()> {
    let existing = detect_existing_data(target)?;
    if !existing.is_empty() && !overwrite {
        if !prompt.is_interactive() {
            if existing.unknown_live_data {
                bail!(
                    "target {} has a restore command without paths or data_paths; pass --overwrite to restore non-interactively",
                    target.name
                );
            }
            let list = existing
                .paths
                .iter()
                .map(|p| p.display().to_string())
                .collect::<Vec<_>>()
                .join(", ");
            bail!(
                "existing data found for target {} ({list}); pass --overwrite to replace",
                target.name
            );
        }
        if existing.unknown_live_data {
            println!(
                "Target {} has a restore command and declares no paths or data_paths.",
                target.name
            );
        } else {
            println!("Existing data found for target {}:", target.name);
            for path in &existing.paths {
                println!("  {}", path.display());
            }
        }
        if !prompt.confirm(&format!("Overwrite existing data for {}?", target.name))? {
            println!("Skipped {}.", target.name);
            return Ok(());
        }
    }

    let extract_dir =
        DirGuard::new(staging_dir.join(format!(".restore-{}-{}", target.name, std::process::id())));
    remove_if_exists(extract_dir.path())?;
    fs::create_dir(extract_dir.path())
        .with_context(|| format!("creating extract dir {}", extract_dir.path().display()))?;

    restic
        .restore(repo, &snapshot.id, extract_dir.path())
        .with_context(|| {
            format!(
                "extracting snapshot {} from {}",
                snapshot.display_id(),
                repo.name
            )
        })?;

    let extracted_dump = if target.restore.is_some() {
        let dump_src =
            locate_extracted_dump(extract_dir.path(), &config.staging_dir, target, snapshot)
                .with_context(|| format!("locating dump in snapshot {}", snapshot.display_id()))?;
        Some(dump_src)
    } else {
        None
    };

    for path in &target.paths {
        let extracted = extracted_path(extract_dir.path(), path);
        if fs::symlink_metadata(&extracted).is_err() {
            bail!(
                "snapshot {} does not contain expected path {}",
                snapshot.display_id(),
                path.display()
            );
        }
    }

    let dump_stage = if let Some(dump_src) = extracted_dump {
        let stage = DirGuard::new(staging_dir.join(&target.name));
        remove_if_exists(stage.path())?;
        move_path(&dump_src, stage.path())?;
        let run_user = user::resolve(target.user.as_deref())?;
        run_user.own_recursive(stage.path())?;
        fs::set_permissions(stage.path(), fs::Permissions::from_mode(0o700))
            .with_context(|| format!("setting permissions on {}", stage.path().display()))?;
        Some((stage, run_user))
    } else {
        None
    };

    let mut tx = SwapTransaction::new();
    let apply_result = apply_restore(target, extract_dir.path(), dump_stage.as_ref(), &mut tx);
    match apply_result {
        Ok(()) => {
            tx.commit()?;
            if let Some((stage, _)) = dump_stage {
                let _ = stage.cleanup();
            }
            let _ = extract_dir.cleanup();
            println!(
                "Restored {} from {} ({})",
                target.name,
                repo.name,
                snapshot.display_id()
            );
            let _ = io::stdout().flush();
            Ok(())
        }
        Err(err) => {
            let rollback_err = tx.rollback().err();
            if let Some((stage, _)) = dump_stage {
                let _ = stage.cleanup();
            }
            let _ = extract_dir.cleanup();
            match rollback_err {
                Some(rb) => Err(err.context(format!("rollback also encountered an error: {rb:#}"))),
                None => Err(err),
            }
        }
    }
}

fn apply_restore(
    target: &Target,
    extract_dir: &Path,
    dump_stage: Option<&(DirGuard, user::User)>,
    tx: &mut SwapTransaction,
) -> Result<()> {
    for path in &target.paths {
        tx.move_aside(path, false)?;
    }
    for data_path in &target.data_paths {
        if is_covered_by(data_path, &target.paths) {
            continue;
        }
        tx.move_aside(data_path, true)?;
    }

    for path in &target.paths {
        let src = extracted_path(extract_dir, path);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .with_context(|| format!("creating parent dir {}", parent.display()))?;
        }
        move_path(&src, path)?;
        tx.record_placed(path);
    }

    for data_path in &target.data_paths {
        if let Some(parent_path) = covering_path(data_path, &target.paths)
            && data_path != parent_path
            && let Some(backup_parent) = tx.backup_of(parent_path)
            && let Ok(rel) = data_path.strip_prefix(parent_path)
        {
            let old_nested = backup_parent.join(rel);
            if let Ok(meta) = fs::symlink_metadata(&old_nested)
                && meta.file_type().is_dir()
                && fs::symlink_metadata(data_path).is_err()
            {
                recreate_empty_dir(data_path, &meta)?;
            }
        }
        if !is_covered_by(data_path, &target.paths) && !tx.was_moved_aside(data_path) {
            tx.record_placed(data_path);
        }
    }

    if let (Some(restore_cmd), Some((stage, run_user))) = (&target.restore, dump_stage) {
        let dump_dir_str = stage.path().to_string_lossy().into_owned();
        let env = [
            ("BUNKER_DUMP_DIR", dump_dir_str.as_str()),
            ("BUNKER_TARGET", target.name.as_str()),
        ];
        run_user
            .run_shell(restore_cmd, &env)
            .context("restore command")?;
    }

    Ok(())
}

pub fn detect_existing_data(target: &Target) -> Result<ExistingData> {
    if target.restore.is_some() && target.paths.is_empty() && target.data_paths.is_empty() {
        return Ok(ExistingData {
            paths: Vec::new(),
            unknown_live_data: true,
        });
    }
    let mut existing = Vec::new();
    let mut seen = BTreeSet::new();
    for path in target.paths.iter().chain(target.data_paths.iter()) {
        if !seen.insert(path) {
            continue;
        }
        if path_has_data(path)? {
            existing.push(path.clone());
        }
    }
    Ok(ExistingData {
        paths: existing,
        unknown_live_data: false,
    })
}

fn path_has_data(path: &Path) -> Result<bool> {
    let meta = match fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e).with_context(|| format!("inspecting {}", path.display())),
        Ok(meta) => meta,
    };
    if meta.file_type().is_dir() {
        let mut entries =
            fs::read_dir(path).with_context(|| format!("reading {}", path.display()))?;
        return Ok(entries.next().transpose()?.is_some());
    }
    Ok(true)
}

fn extracted_path(extract_dir: &Path, abs: &Path) -> PathBuf {
    let rel = abs.strip_prefix("/").unwrap_or(abs);
    extract_dir.join(rel)
}

fn locate_extracted_dump(
    extract_dir: &Path,
    staging_dir: &Path,
    target: &Target,
    snapshot: &Snapshot,
) -> Result<PathBuf> {
    let expected = extracted_path(extract_dir, &staging_dir.join(&target.name));
    if expected.is_dir() {
        return Ok(expected);
    }
    for path in &snapshot.paths {
        if target.paths.contains(path) {
            continue;
        }
        let candidate = extracted_path(extract_dir, path);
        if candidate.is_dir()
            && path.file_name().and_then(|n| n.to_str()) == Some(target.name.as_str())
        {
            return Ok(candidate);
        }
    }
    for path in &snapshot.paths {
        if target.paths.contains(path) {
            continue;
        }
        let candidate = extracted_path(extract_dir, path);
        if candidate.is_dir() {
            return Ok(candidate);
        }
    }
    bail!(
        "dump directory for target {} not found in snapshot",
        target.name
    )
}

fn is_covered_by(path: &Path, parents: &[PathBuf]) -> bool {
    covering_path(path, parents).is_some()
}

fn covering_path<'a>(path: &Path, parents: &'a [PathBuf]) -> Option<&'a PathBuf> {
    parents.iter().find(|parent| path.starts_with(parent))
}

struct MovedAside {
    original: PathBuf,
    backup: PathBuf,
}

struct SwapTransaction {
    moved: Vec<MovedAside>,
    placed: Vec<PathBuf>,
    counter: usize,
}

impl SwapTransaction {
    fn new() -> Self {
        SwapTransaction {
            moved: Vec::new(),
            placed: Vec::new(),
            counter: 0,
        }
    }

    fn move_aside(&mut self, path: &Path, recreate_dir: bool) -> Result<()> {
        let meta = match fs::symlink_metadata(path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e).with_context(|| format!("inspecting {}", path.display())),
            Ok(meta) => meta,
        };
        let backup = self.sibling_backup(path)?;
        fs::rename(path, &backup)
            .with_context(|| format!("moving {} aside to {}", path.display(), backup.display()))?;
        self.moved.push(MovedAside {
            original: path.to_path_buf(),
            backup,
        });
        if recreate_dir && meta.file_type().is_dir() {
            recreate_empty_dir(path, &meta)?;
        }
        Ok(())
    }

    fn record_placed(&mut self, path: &Path) {
        self.placed.push(path.to_path_buf());
    }

    fn was_moved_aside(&self, path: &Path) -> bool {
        self.moved.iter().any(|entry| entry.original == path)
    }

    fn backup_of(&self, path: &Path) -> Option<&Path> {
        self.moved
            .iter()
            .find(|entry| entry.original == path)
            .map(|entry| entry.backup.as_path())
    }

    fn sibling_backup(&mut self, path: &Path) -> Result<PathBuf> {
        let parent = path
            .parent()
            .with_context(|| format!("{} has no parent directory", path.display()))?;
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .with_context(|| format!("{} has invalid file name", path.display()))?;
        let pid = std::process::id();
        loop {
            let id = self.counter;
            self.counter += 1;
            let candidate = parent.join(format!(".{name}.bunker-old.{pid}.{id}"));
            if fs::symlink_metadata(&candidate).is_err() {
                return Ok(candidate);
            }
        }
    }

    fn commit(self) -> Result<()> {
        for entry in self.moved {
            remove_if_exists(&entry.backup)?;
        }
        Ok(())
    }

    fn rollback(self) -> Result<()> {
        let mut first_err: Option<anyhow::Error> = None;
        for path in self.placed.into_iter().rev() {
            if let Err(e) = remove_if_exists(&path)
                && first_err.is_none()
            {
                first_err = Some(e);
            }
        }
        for entry in self.moved.into_iter().rev() {
            if let Err(e) = remove_if_exists(&entry.original)
                && first_err.is_none()
            {
                first_err = Some(e);
            }
            if let Err(e) = fs::rename(&entry.backup, &entry.original).with_context(|| {
                format!(
                    "restoring {} from {}",
                    entry.original.display(),
                    entry.backup.display()
                )
            }) && first_err.is_none()
            {
                first_err = Some(e);
            }
        }
        match first_err {
            Some(err) => Err(err),
            None => Ok(()),
        }
    }
}

fn recreate_empty_dir(path: &Path, meta: &fs::Metadata) -> Result<()> {
    fs::create_dir(path).with_context(|| format!("recreating {}", path.display()))?;
    if user::is_root() {
        lchown(path, Some(meta.uid()), Some(meta.gid()))
            .with_context(|| format!("restoring owner of {}", path.display()))?;
    }
    fs::set_permissions(path, fs::Permissions::from_mode(meta.mode() & 0o7777))
        .with_context(|| format!("restoring permissions on {}", path.display()))?;
    Ok(())
}

fn move_path(src: &Path, dst: &Path) -> Result<()> {
    match fs::rename(src, dst) {
        Ok(()) => Ok(()),
        Err(err) if err.raw_os_error() == Some(libc::EXDEV) => {
            let parent = dst
                .parent()
                .with_context(|| format!("{} has no parent directory", dst.display()))?;
            let name = dst
                .file_name()
                .and_then(|n| n.to_str())
                .with_context(|| format!("{} has invalid file name", dst.display()))?;
            let staging = parent.join(format!(".{name}.bunker-new.{}", std::process::id()));
            remove_if_exists(&staging)?;
            let guard = DirGuard::new(staging.clone());
            copy_recursive(src, &staging)?;
            fs::rename(&staging, dst)
                .with_context(|| format!("placing {} into {}", staging.display(), dst.display()))?;
            std::mem::forget(guard);
            remove_if_exists(src)?;
            Ok(())
        }
        Err(err) => {
            Err(err).with_context(|| format!("moving {} to {}", src.display(), dst.display()))
        }
    }
}

fn copy_recursive(src: &Path, dst: &Path) -> Result<()> {
    let meta =
        fs::symlink_metadata(src).with_context(|| format!("inspecting {}", src.display()))?;
    let file_type = meta.file_type();
    if file_type.is_symlink() {
        let target =
            fs::read_link(src).with_context(|| format!("reading symlink {}", src.display()))?;
        symlink(&target, dst).with_context(|| format!("creating symlink {}", dst.display()))?;
        if user::is_root() {
            lchown(dst, Some(meta.uid()), Some(meta.gid()))
                .with_context(|| format!("setting owner on {}", dst.display()))?;
        }
        return Ok(());
    }
    if file_type.is_dir() {
        fs::create_dir(dst).with_context(|| format!("creating {}", dst.display()))?;
        for entry in fs::read_dir(src).with_context(|| format!("reading {}", src.display()))? {
            let entry = entry?;
            copy_recursive(&entry.path(), &dst.join(entry.file_name()))?;
        }
        if user::is_root() {
            lchown(dst, Some(meta.uid()), Some(meta.gid()))
                .with_context(|| format!("setting owner on {}", dst.display()))?;
        }
        fs::set_permissions(dst, fs::Permissions::from_mode(meta.mode() & 0o7777))
            .with_context(|| format!("setting permissions on {}", dst.display()))?;
        return Ok(());
    }
    fs::copy(src, dst)
        .with_context(|| format!("copying {} to {}", src.display(), dst.display()))?;
    if user::is_root() {
        lchown(dst, Some(meta.uid()), Some(meta.gid()))
            .with_context(|| format!("setting owner on {}", dst.display()))?;
    }
    fs::set_permissions(dst, fs::Permissions::from_mode(meta.mode() & 0o7777))
        .with_context(|| format!("setting permissions on {}", dst.display()))?;
    Ok(())
}

enum Resolved {
    Found {
        repo: Box<RepoConfig>,
        snapshot: Box<Snapshot>,
    },
    NotFound {
        reachable: usize,
        errors: Vec<(String, String)>,
    },
}

struct RepoCache<'a> {
    repos: Vec<&'a RepoConfig>,
    restic: &'a Restic,
    entries: BTreeMap<String, Result<Vec<Snapshot>, String>>,
}

impl<'a> RepoCache<'a> {
    fn new(repos: &[&'a RepoConfig], restic: &'a Restic) -> Self {
        RepoCache {
            repos: repos.to_vec(),
            restic,
            entries: BTreeMap::new(),
        }
    }

    fn resolve(&mut self, target: &Target, snapshot_id: Option<&str>) -> Result<Resolved> {
        let mut reachable = 0usize;
        let mut errors = Vec::new();
        for repo in self.repos.clone() {
            let result = self.fetch(repo);
            match result {
                Ok(snapshots) => {
                    reachable += 1;
                    if let Some(snapshot) =
                        restic::find_snapshot(snapshots, &target.name, snapshot_id)?
                    {
                        return Ok(Resolved::Found {
                            repo: Box::new(repo.clone()),
                            snapshot: Box::new(snapshot.clone()),
                        });
                    }
                }
                Err(err) => {
                    errors.push((repo.name.clone(), err));
                }
            }
        }
        Ok(Resolved::NotFound { reachable, errors })
    }

    fn fetch(&mut self, repo: &RepoConfig) -> Result<&[Snapshot], String> {
        if !self.entries.contains_key(&repo.name) {
            let fetched = self
                .restic
                .snapshots(repo, None)
                .map_err(|err| format!("{err:#}"));
            self.entries.insert(repo.name.clone(), fetched);
        }
        match self.entries.get(&repo.name).expect("entry inserted") {
            Ok(list) => Ok(list.as_slice()),
            Err(err) => Err(err.clone()),
        }
    }

    fn reachable_count(&self) -> usize {
        self.entries.values().filter(|entry| entry.is_ok()).count()
    }

    fn errors(&self) -> Vec<(String, String)> {
        self.entries
            .iter()
            .filter_map(|(name, result)| match result {
                Err(err) => Some((name.clone(), err.clone())),
                Ok(_) => None,
            })
            .collect()
    }
}

fn format_repo_errors(errors: &[(String, String)]) -> String {
    errors
        .iter()
        .map(|(name, err)| format!("{name}: {err}"))
        .collect::<Vec<_>>()
        .join("; ")
}

#[cfg(test)]
#[path = "../tests/restore.rs"]
mod tests;
