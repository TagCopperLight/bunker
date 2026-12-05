use crate::{
    config::{Config, RepoConfig, Target},
    report::{self, Level},
    restic::{self, BackupSummary, Restic},
    user,
};
use anyhow::{Context, Result, bail};
use globset::{Glob, GlobSet, GlobSetBuilder};
use std::{
    fs::{self, File},
    os::{fd::AsRawFd, unix::fs::PermissionsExt},
    path::{Path, PathBuf},
    time::Instant,
};

const LOCK_FILE: &str = ".bunker.lock";

pub struct StagingLock {
    lock: File,
    dir: PathBuf,
}

impl StagingLock {
    pub fn dir(&self) -> &Path {
        &self.dir
    }
}

impl Drop for StagingLock {
    fn drop(&mut self) {
        unsafe {
            libc::flock(self.lock.as_raw_fd(), libc::LOCK_UN);
        }
    }
}

pub struct DirGuard {
    path: PathBuf,
    armed: bool,
}

impl DirGuard {
    pub fn new(path: PathBuf) -> Self {
        DirGuard { path, armed: true }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn cleanup(mut self) -> Result<()> {
        self.armed = false;
        remove_if_exists(&self.path)
    }
}

impl Drop for DirGuard {
    fn drop(&mut self) {
        if self.armed {
            let _ = remove_if_exists(&self.path);
        }
    }
}

pub fn remove_if_exists(path: &Path) -> Result<()> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e).with_context(|| format!("inspecting {}", path.display())),
        Ok(meta) if meta.file_type().is_dir() => {
            fs::remove_dir_all(path).with_context(|| format!("removing {}", path.display()))
        }
        Ok(_) => fs::remove_file(path).with_context(|| format!("removing {}", path.display())),
    }
}

pub fn acquire_staging(staging_dir: &Path) -> Result<StagingLock> {
    fs::create_dir_all(staging_dir)
        .with_context(|| format!("creating staging dir {}", staging_dir.display()))?;
    fs::set_permissions(staging_dir, fs::Permissions::from_mode(0o711))
        .with_context(|| format!("setting permissions on {}", staging_dir.display()))?;

    let lock_path = staging_dir.join(LOCK_FILE);
    let file = File::options()
        .create(true)
        .write(true)
        .truncate(false)
        .open(&lock_path)
        .with_context(|| format!("opening {}", lock_path.display()))?;
    fs::set_permissions(&lock_path, fs::Permissions::from_mode(0o600))
        .with_context(|| format!("setting permissions on {}", lock_path.display()))?;

    let rc = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
    if rc != 0 {
        let err = std::io::Error::last_os_error();
        if err.kind() == std::io::ErrorKind::WouldBlock {
            bail!("another bunker command is running");
        }
        return Err(err).context("acquiring bunker lock");
    }

    clear_leftover_staging(staging_dir)?;

    Ok(StagingLock {
        lock: file,
        dir: staging_dir.to_path_buf(),
    })
}

fn clear_leftover_staging(staging_dir: &Path) -> Result<()> {
    for entry in fs::read_dir(staging_dir)
        .with_context(|| format!("reading staging dir {}", staging_dir.display()))?
    {
        let entry = entry?;
        if entry.file_name() == LOCK_FILE {
            continue;
        }
        remove_if_exists(&entry.path())?;
    }
    Ok(())
}

pub fn run(config: &Config, wanted: &[String]) -> Result<()> {
    let restic = Restic::new(&config.lock_retry);
    run_with_restic(config, wanted, &restic)
}

pub fn run_with_restic(config: &Config, wanted: &[String], restic: &Restic) -> Result<()> {
    let targets = config.select_targets(wanted)?;
    let staging = acquire_staging(&config.staging_dir)?;
    let primary = config.primary_repo();

    let mut failed = 0usize;
    for target in targets {
        let started = Instant::now();
        match backup_one(primary, target, staging.dir(), restic) {
            Ok(summary) => {
                let elapsed = report::format_duration(started.elapsed());
                let line = format!(
                    "Snapshot {} — {} added in {}",
                    summary.short_id,
                    report::format_bytes(summary.data_added),
                    elapsed,
                );
                let body = success_body(primary, target, &summary, &elapsed);
                report::backup_outcome(&target.name, Level::Info, &line, Some(&body));
            }
            Err(err) => {
                failed += 1;
                let detail = format!("{err:#}");
                let first = detail.lines().next().unwrap_or("unknown error");
                let line = format!("Backup failed: {first}");
                let body = failure_body(primary, target, &detail);
                report::backup_outcome(&target.name, Level::Error, &line, Some(&body));
            }
        }
    }

    if failed > 0 {
        bail!("{failed} target backup(s) failed");
    }
    Ok(())
}

fn success_body(
    repo: &RepoConfig,
    target: &Target,
    summary: &BackupSummary,
    elapsed: &str,
) -> String {
    let mut lines = vec![
        format!("Snapshot: {}", summary.snapshot_id),
        format!("Repository: {}", repo.name),
        format!(
            "Files: {} new, {} changed, {} unchanged ({} total)",
            summary.files_new,
            summary.files_changed,
            summary.files_unmodified,
            summary.total_files_processed,
        ),
        format!(
            "Data: {} added / {} processed",
            report::format_bytes(summary.data_added),
            report::format_bytes(summary.total_bytes_processed),
        ),
        format!("Duration: {elapsed}"),
    ];
    append_sources(&mut lines, target);
    lines.join("\n")
}

fn failure_body(repo: &RepoConfig, target: &Target, detail: &str) -> String {
    let mut lines = vec![format!("Repository: {}", repo.name)];
    append_sources(&mut lines, target);
    lines.push(format!("Error: {detail}"));
    lines.join("\n")
}

fn append_sources(lines: &mut Vec<String>, target: &Target) {
    if !target.paths.is_empty() {
        let paths: Vec<String> = target
            .paths
            .iter()
            .map(|p| p.display().to_string())
            .collect();
        lines.push(format!("Paths: {}", paths.join(", ")));
    }
    if target.dump.is_some() {
        lines.push("Dump: included".to_owned());
    }
}

fn backup_one(
    repo: &RepoConfig,
    target: &Target,
    staging_dir: &Path,
    restic: &Restic,
) -> Result<BackupSummary> {
    if !target.paths.is_empty() && !target.allow_empty {
        check_paths_non_empty(&target.paths, &target.exclude).context("paths guard")?;
    }

    let dump_guard = if let Some(dump_cmd) = &target.dump {
        let dir = staging_dir.join(&target.name);
        remove_if_exists(&dir)?;
        fs::create_dir(&dir).with_context(|| format!("creating dump dir {}", dir.display()))?;
        let guard = DirGuard::new(dir);

        let run_user = user::resolve(target.user.as_deref())?;
        run_user.own(guard.path())?;
        fs::set_permissions(guard.path(), fs::Permissions::from_mode(0o700))
            .with_context(|| format!("setting permissions on {}", guard.path().display()))?;

        let dump_dir_str = guard.path().to_string_lossy().into_owned();
        let env = [
            ("BUNKER_DUMP_DIR", dump_dir_str.as_str()),
            ("BUNKER_TARGET", target.name.as_str()),
        ];
        run_user.run_shell(dump_cmd, &env).context("dump command")?;

        if !has_non_empty_file(guard.path())? {
            bail!("dump produced no non-empty files");
        }
        let effective_excludes = restic::scoped_excludes(&target.paths, &target.exclude);
        check_dump_not_excluded(guard.path(), &effective_excludes)?;
        Some(guard)
    } else {
        None
    };

    let dump_path = dump_guard.as_ref().map(DirGuard::path);
    let result = restic.backup(repo, target, dump_path);
    if let Some(guard) = dump_guard {
        let _ = guard.cleanup();
    }
    result
}

pub fn check_paths_non_empty(paths: &[PathBuf], exclude: &[String]) -> Result<()> {
    for path in paths {
        if fs::symlink_metadata(path).is_err() {
            bail!("path {} does not exist", path.display());
        }
    }
    let matcher = ExcludeMatcher::compile(exclude)?;
    for path in paths {
        if contains_included_file(path, &matcher)? {
            return Ok(());
        }
    }
    bail!("no files found in target paths (set allow_empty = true to allow empty targets)")
}

fn contains_included_file(path: &Path, matcher: &ExcludeMatcher) -> Result<bool> {
    let meta =
        fs::symlink_metadata(path).with_context(|| format!("inspecting {}", path.display()))?;
    let is_dir = meta.file_type().is_dir();
    if matcher.is_excluded(path, is_dir) {
        return Ok(false);
    }
    if !is_dir {
        return Ok(true);
    }
    for entry in fs::read_dir(path).with_context(|| format!("reading {}", path.display()))? {
        let entry = entry?;
        if contains_included_file(&entry.path(), matcher)? {
            return Ok(true);
        }
    }
    Ok(false)
}

pub fn check_dump_not_excluded(dir: &Path, exclude: &[String]) -> Result<()> {
    let matcher = ExcludeMatcher::compile(exclude)?;
    for ancestor in dir.ancestors() {
        if matcher.is_excluded(ancestor, true) {
            bail!(
                "dump directory {} is matched by exclude patterns",
                ancestor.display()
            );
        }
    }
    ensure_tree_not_excluded(dir, &matcher)
}

fn ensure_tree_not_excluded(dir: &Path, matcher: &ExcludeMatcher) -> Result<()> {
    for entry in fs::read_dir(dir).with_context(|| format!("reading {}", dir.display()))? {
        let entry = entry?;
        let path = entry.path();
        let meta = fs::symlink_metadata(&path)
            .with_context(|| format!("inspecting {}", path.display()))?;
        let is_dir = meta.file_type().is_dir();
        if matcher.is_excluded(&path, is_dir) {
            bail!(
                "dump output {} is matched by exclude patterns",
                path.display()
            );
        }
        if is_dir {
            ensure_tree_not_excluded(&path, matcher)?;
        }
    }
    Ok(())
}

pub fn has_non_empty_file(dir: &Path) -> Result<bool> {
    for entry in fs::read_dir(dir).with_context(|| format!("reading {}", dir.display()))? {
        let entry = entry?;
        let path = entry.path();
        let meta = fs::symlink_metadata(&path)
            .with_context(|| format!("inspecting {}", path.display()))?;
        if meta.file_type().is_dir() {
            if has_non_empty_file(&path)? {
                return Ok(true);
            }
        } else if meta.file_type().is_file() && meta.len() > 0 {
            return Ok(true);
        }
    }
    Ok(false)
}

struct ExcludeMatcher {
    any_path: GlobSet,
    dir_path: GlobSet,
    any_name: GlobSet,
    dir_name: GlobSet,
}

impl ExcludeMatcher {
    fn compile(patterns: &[String]) -> Result<Self> {
        let mut any_path = GlobSetBuilder::new();
        let mut dir_path = GlobSetBuilder::new();
        let mut any_name = GlobSetBuilder::new();
        let mut dir_name = GlobSetBuilder::new();

        for raw in patterns {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                continue;
            }
            let dir_only = trimmed.ends_with('/');
            let pattern = trimmed.trim_end_matches('/');
            if pattern.is_empty() {
                continue;
            }
            let path_builder = if dir_only {
                &mut dir_path
            } else {
                &mut any_path
            };
            let name_builder = if dir_only {
                &mut dir_name
            } else {
                &mut any_name
            };

            if pattern.starts_with('/') {
                path_builder.add(Glob::new(pattern)?);
            } else if pattern.contains('/') {
                path_builder.add(Glob::new(&format!("**/{pattern}"))?);
            } else {
                name_builder.add(Glob::new(pattern)?);
            }
        }

        Ok(ExcludeMatcher {
            any_path: any_path.build()?,
            dir_path: dir_path.build()?,
            any_name: any_name.build()?,
            dir_name: dir_name.build()?,
        })
    }

    fn is_excluded(&self, path: &Path, is_dir: bool) -> bool {
        if self.any_path.is_match(path) || (is_dir && self.dir_path.is_match(path)) {
            return true;
        }
        if let Some(name) = path.file_name()
            && (self.any_name.is_match(name) || (is_dir && self.dir_name.is_match(name)))
        {
            return true;
        }
        false
    }
}

#[cfg(test)]
#[path = "../tests/backup.rs"]
mod tests;
