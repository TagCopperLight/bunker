use crate::{
    config::{RepoConfig, Target},
    user,
};
use anyhow::{Context, Result, bail};
use serde::Deserialize;
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

#[derive(Clone, Debug)]
pub struct Restic {
    program: PathBuf,
    lock_retry: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackupSummary {
    pub snapshot_id: String,
    pub short_id: String,
    pub data_added: u64,
    pub total_bytes_processed: u64,
    pub files_new: u64,
    pub files_changed: u64,
    pub files_unmodified: u64,
    pub total_files_processed: u64,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Snapshot {
    pub id: String,
    #[serde(default)]
    pub short_id: String,
    pub time: String,
    #[serde(default)]
    pub hostname: String,
    #[serde(default)]
    pub paths: Vec<PathBuf>,
    #[serde(default)]
    pub tags: Vec<String>,
}

impl Snapshot {
    pub fn display_id(&self) -> &str {
        if !self.short_id.is_empty() {
            &self.short_id
        } else {
            short_id(&self.id)
        }
    }

    pub fn has_tag(&self, tag: &str) -> bool {
        self.tags.iter().any(|item| item == tag)
    }
}

impl Restic {
    pub fn new(lock_retry: impl Into<String>) -> Self {
        let program = std::env::var_os("BUNKER_RESTIC")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("restic"));
        Restic {
            program,
            lock_retry: lock_retry.into(),
        }
    }

    #[cfg(test)]
    pub fn with_program(program: PathBuf, lock_retry: impl Into<String>) -> Self {
        Restic {
            program,
            lock_retry: lock_retry.into(),
        }
    }

    pub fn backup(
        &self,
        repo: &RepoConfig,
        target: &Target,
        dump_dir: Option<&Path>,
    ) -> Result<BackupSummary> {
        let mut command = self.command(repo);
        command
            .arg("backup")
            .arg("--json")
            .arg("--tag")
            .arg(target_tag(&target.name))
            .arg("--retry-lock")
            .arg(&self.lock_retry);

        for pattern in scoped_excludes(&target.paths, &target.exclude) {
            command.arg("--exclude").arg(pattern);
        }
        for path in &target.paths {
            command.arg(path);
        }
        if let Some(dir) = dump_dir {
            command.arg(dir);
        }

        let output = command
            .output()
            .with_context(|| format!("running {}", self.program.display()))?;
        if !output.status.success() {
            bail!(
                "restic backup failed: {}",
                restic_error(&output.stderr, &output.stdout)
            );
        }
        parse_backup_summary(&output.stdout)
    }

    pub fn snapshots(&self, repo: &RepoConfig, tag: Option<&str>) -> Result<Vec<Snapshot>> {
        let mut command = self.command(repo);
        command
            .arg("snapshots")
            .arg("--json")
            .arg("--retry-lock")
            .arg(&self.lock_retry);
        if let Some(tag) = tag {
            command.arg("--tag").arg(tag);
        }

        let output = command
            .output()
            .with_context(|| format!("running {}", self.program.display()))?;
        if !output.status.success() {
            bail!(
                "restic snapshots failed: {}",
                restic_error(&output.stderr, &output.stdout)
            );
        }
        parse_snapshots(&output.stdout)
    }

    pub fn restore(&self, repo: &RepoConfig, snapshot_id: &str, dest: &Path) -> Result<()> {
        let mut command = self.command(repo);
        command
            .arg("restore")
            .arg(snapshot_id)
            .arg("--target")
            .arg(dest)
            .arg("--retry-lock")
            .arg(&self.lock_retry);

        let output = command
            .output()
            .with_context(|| format!("running {}", self.program.display()))?;
        if !output.status.success() {
            bail!(
                "restic restore failed: {}",
                restic_error(&output.stderr, &output.stdout)
            );
        }
        Ok(())
    }

    fn command(&self, repo: &RepoConfig) -> Command {
        let mut command = Command::new(&self.program);
        command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .env("RESTIC_REPOSITORY", &repo.url)
            .env("RESTIC_PASSWORD_FILE", &repo.password_file);
        if let Some(cache_dir) = default_cache_dir(|key| std::env::var_os(key), user::is_root()) {
            command.env("RESTIC_CACHE_DIR", cache_dir);
        }
        for (key, value) in &repo.env {
            command.env(key, value);
        }
        command
    }
}

fn default_cache_dir(lookup: impl Fn(&str) -> Option<OsString>, is_root: bool) -> Option<PathBuf> {
    let has = |key: &str| lookup(key).is_some_and(|value| !value.is_empty());
    if has("RESTIC_CACHE_DIR") || has("XDG_CACHE_HOME") || has("HOME") {
        return None;
    }
    if let Some(dir) = lookup("CACHE_DIRECTORY").filter(|value| !value.is_empty()) {
        return Some(PathBuf::from(dir));
    }
    if is_root {
        Some(PathBuf::from("/var/cache/bunker"))
    } else {
        Some(std::env::temp_dir().join("bunker-cache"))
    }
}

pub fn target_tag(target: &str) -> String {
    format!("target:{target}")
}

pub fn scoped_excludes(paths: &[PathBuf], exclude: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for raw in exclude {
        let pattern = raw.trim();
        if pattern.is_empty() {
            continue;
        }
        if pattern.starts_with('/') {
            out.push(pattern.to_owned());
            continue;
        }
        let mut rel = pattern;
        while let Some(stripped) = rel.strip_prefix("**/").or_else(|| rel.strip_prefix("./")) {
            rel = stripped;
        }
        if rel.is_empty() {
            continue;
        }
        for path in paths {
            let base = path.to_string_lossy();
            let base = base.trim_end_matches('/');
            out.push(format!("{base}/{rel}"));
            out.push(format!("{base}/**/{rel}"));
        }
    }
    out
}

pub fn short_id(id: &str) -> &str {
    let end = id.len().min(8);
    &id[..end]
}

pub fn latest_for_target<'a>(snapshots: &'a [Snapshot], target: &str) -> Option<&'a Snapshot> {
    let tag = target_tag(target);
    snapshots
        .iter()
        .filter(|snapshot| snapshot.has_tag(&tag))
        .max_by(|a, b| compare_time(&a.time, &b.time).then_with(|| a.id.cmp(&b.id)))
}

pub fn find_snapshot<'a>(
    snapshots: &'a [Snapshot],
    target: &str,
    wanted_id: Option<&str>,
) -> Result<Option<&'a Snapshot>> {
    let Some(wanted) = wanted_id else {
        return Ok(latest_for_target(snapshots, target));
    };
    let tag = target_tag(target);
    let matches: Vec<&Snapshot> = snapshots
        .iter()
        .filter(|snapshot| {
            snapshot.has_tag(&tag)
                && (snapshot.id == wanted
                    || snapshot.short_id == wanted
                    || snapshot.id.starts_with(wanted))
        })
        .collect();
    match matches[..] {
        [] => Ok(None),
        [only] => Ok(Some(only)),
        _ => bail!("snapshot prefix {wanted:?} matches multiple snapshots for target {target}"),
    }
}

#[derive(Deserialize)]
struct RawBackupMessage {
    message_type: String,
    #[serde(default)]
    snapshot_id: Option<String>,
    #[serde(default)]
    data_added: u64,
    #[serde(default)]
    total_bytes_processed: u64,
    #[serde(default)]
    files_new: u64,
    #[serde(default)]
    files_changed: u64,
    #[serde(default)]
    files_unmodified: u64,
    #[serde(default)]
    total_files_processed: u64,
}

fn parse_backup_summary(stdout: &[u8]) -> Result<BackupSummary> {
    let text = String::from_utf8_lossy(stdout);
    for line in text.lines().rev() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Ok(msg) = serde_json::from_str::<RawBackupMessage>(trimmed)
            && msg.message_type == "summary"
        {
            let snapshot_id = msg
                .snapshot_id
                .filter(|id| !id.is_empty())
                .context("restic summary did not include snapshot_id")?;
            let short = short_id(&snapshot_id).to_owned();
            return Ok(BackupSummary {
                snapshot_id,
                short_id: short,
                data_added: msg.data_added,
                total_bytes_processed: msg.total_bytes_processed,
                files_new: msg.files_new,
                files_changed: msg.files_changed,
                files_unmodified: msg.files_unmodified,
                total_files_processed: msg.total_files_processed,
            });
        }
    }
    bail!("restic backup produced no summary message")
}

fn parse_snapshots(stdout: &[u8]) -> Result<Vec<Snapshot>> {
    let text = String::from_utf8_lossy(stdout);
    let trimmed = text.trim();
    if trimmed.is_empty() || trimmed == "null" {
        return Ok(Vec::new());
    }
    let list: Option<Vec<Snapshot>> =
        serde_json::from_str(trimmed).context("parsing restic snapshots JSON")?;
    Ok(list.unwrap_or_default())
}

fn restic_error(stderr: &[u8], stdout: &[u8]) -> String {
    let err = String::from_utf8_lossy(stderr).trim().to_owned();
    if !err.is_empty() {
        return err.lines().take(4).collect::<Vec<_>>().join(" | ");
    }
    let out = String::from_utf8_lossy(stdout).trim().to_owned();
    if !out.is_empty() {
        return out.lines().take(4).collect::<Vec<_>>().join(" | ");
    }
    "unknown error".to_owned()
}

fn compare_time(a: &str, b: &str) -> std::cmp::Ordering {
    match (parse_rfc3339_nanos(a), parse_rfc3339_nanos(b)) {
        (Some(x), Some(y)) => x.cmp(&y),
        _ => a.cmp(b),
    }
}

pub fn parse_rfc3339_nanos(text: &str) -> Option<i128> {
    let (date, rest) = text.split_once(['T', 't', ' '])?;
    let mut date_parts = date.split('-');
    let year: i64 = date_parts.next()?.parse().ok()?;
    let month: u32 = date_parts.next()?.parse().ok()?;
    let day: u32 = date_parts.next()?.parse().ok()?;
    if date_parts.next().is_some() || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }

    let (time_part, offset_secs) = if let Some(t) = rest.strip_suffix(['Z', 'z']) {
        (t, 0i64)
    } else {
        let pos = rest.rfind(['+', '-'])?;
        let sign = if &rest[pos..=pos] == "+" { 1i64 } else { -1i64 };
        let offset = &rest[pos + 1..];
        let (oh, om) = offset.split_once(':')?;
        let hours: i64 = oh.parse().ok()?;
        let mins: i64 = om.parse().ok()?;
        (&rest[..pos], sign * (hours * 3600 + mins * 60))
    };

    let (hms, frac) = match time_part.split_once('.') {
        Some((hms, frac)) => (hms, frac),
        None => (time_part, ""),
    };
    let mut hms_parts = hms.split(':');
    let hour: i64 = hms_parts.next()?.parse().ok()?;
    let minute: i64 = hms_parts.next()?.parse().ok()?;
    let second: i64 = hms_parts.next()?.parse().ok()?;
    if hms_parts.next().is_some()
        || !(0..=23).contains(&hour)
        || !(0..=59).contains(&minute)
        || !(0..=60).contains(&second)
    {
        return None;
    }

    let mut nanos: i128 = 0;
    if !frac.is_empty() {
        let mut scale = 100_000_000i128;
        for byte in frac.bytes().take(9) {
            if !byte.is_ascii_digit() {
                return None;
            }
            nanos += i128::from(byte - b'0') * scale;
            scale /= 10;
        }
    }

    let days = days_from_civil(year, month, day);
    let secs = days * 86_400 + hour * 3600 + minute * 60 + second - offset_secs;
    Some(i128::from(secs) * 1_000_000_000 + nanos)
}

fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let y = year - if month <= 2 { 1 } else { 0 };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let m = i64::from(month);
    let d = i64::from(day);
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

#[cfg(test)]
#[path = "../tests/restic.rs"]
mod tests;
