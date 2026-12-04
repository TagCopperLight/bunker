use crate::{ownership, user};
use anyhow::{Context, Result, bail};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Component, Path, PathBuf},
};

pub const DEFAULT_CONFIG_PATH: &str = "/etc/bunker/config.toml";
pub const DEFAULT_STAGING_DIR: &str = "/var/lib/bunker/staging";
pub const DEFAULT_LOCK_RETRY: &str = "15m";

#[derive(Clone, Debug)]
pub struct Config {
    pub primary: String,
    pub fallbacks: Vec<String>,
    pub staging_dir: PathBuf,
    pub lock_retry: String,
    pub repos: BTreeMap<String, RepoConfig>,
    pub targets: Vec<Target>,
}

#[derive(Clone, Debug)]
pub struct RepoConfig {
    pub name: String,
    pub url: String,
    pub password_file: PathBuf,
    pub env: Vec<(String, String)>,
}

#[derive(Clone, Debug)]
pub struct Target {
    pub name: String,
    pub source: PathBuf,
    pub paths: Vec<PathBuf>,
    pub exclude: Vec<String>,
    pub dump: Option<String>,
    pub restore: Option<String>,
    pub user: Option<String>,
    pub data_paths: Vec<PathBuf>,
    pub allow_empty: bool,
}

impl Config {
    pub fn load(path: &Path) -> Result<Self> {
        Self::load_with_root(path, user::is_root())
    }

    pub fn load_with_root(path: &Path, as_root: bool) -> Result<Self> {
        ownership::check_config_file(path, as_root)?;
        let raw_text =
            fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        let raw: RawConfig =
            toml::from_str(&raw_text).with_context(|| format!("parsing {}", path.display()))?;

        let staging_dir = normalize_path(
            raw.staging_dir
                .unwrap_or_else(|| PathBuf::from(DEFAULT_STAGING_DIR)),
            "staging_dir",
        )?;
        let lock_retry = raw
            .lock_retry
            .unwrap_or_else(|| DEFAULT_LOCK_RETRY.to_owned());
        if lock_retry.trim().is_empty() {
            bail!("lock_retry must not be empty");
        }

        if raw.repos.is_empty() {
            bail!("config defines no repositories");
        }
        if !raw.repos.contains_key(&raw.primary) {
            bail!(
                "primary repository {:?} is not defined in [repos]",
                raw.primary
            );
        }

        let mut seen_repos = BTreeSet::new();
        seen_repos.insert(raw.primary.clone());
        for fallback in &raw.fallbacks {
            if !raw.repos.contains_key(fallback) {
                bail!(
                    "fallback repository {:?} is not defined in [repos]",
                    fallback
                );
            }
            if !seen_repos.insert(fallback.clone()) {
                bail!("repository {:?} is listed more than once", fallback);
            }
        }

        let mut repos = BTreeMap::new();
        for (name, raw_repo) in raw.repos {
            let repo = build_repo(name.clone(), raw_repo, as_root)?;
            repos.insert(name, repo);
        }

        ownership::check_existing_dir(&staging_dir, as_root)?;

        let target_files = discover_target_files(&raw.targets, as_root)?;
        let mut targets = Vec::new();
        let mut names = BTreeMap::<String, PathBuf>::new();

        for file in target_files {
            ownership::check_config_file(&file, as_root)?;
            let text = fs::read_to_string(&file)
                .with_context(|| format!("reading target {}", file.display()))?;
            let raw_target: RawTarget = toml::from_str(&text)
                .with_context(|| format!("parsing target {}", file.display()))?;
            let target = build_target(file.clone(), raw_target)?;
            if let Some(previous) = names.insert(target.name.clone(), file.clone()) {
                bail!(
                    "duplicate target name {:?} in {} and {}",
                    target.name,
                    previous.display(),
                    file.display()
                );
            }
            targets.push(target);
        }

        targets.sort_by(|a, b| a.name.cmp(&b.name));

        Ok(Config {
            primary: raw.primary,
            fallbacks: raw.fallbacks,
            staging_dir,
            lock_retry,
            repos,
            targets,
        })
    }

    pub fn primary_repo(&self) -> &RepoConfig {
        self.repos
            .get(&self.primary)
            .expect("primary repository validated at load")
    }

    pub fn repo(&self, name: &str) -> Result<&RepoConfig> {
        self.repos
            .get(name)
            .with_context(|| format!("unknown repository {name}"))
    }

    pub fn restore_repos(&self, explicit: Option<&str>) -> Result<Vec<&RepoConfig>> {
        if let Some(name) = explicit {
            return Ok(vec![self.repo(name)?]);
        }
        let mut list = vec![self.primary_repo()];
        for name in &self.fallbacks {
            list.push(self.repo(name)?);
        }
        Ok(list)
    }

    pub fn select_targets(&self, wanted: &[String]) -> Result<Vec<&Target>> {
        if wanted.is_empty() {
            return Ok(self.targets.iter().collect());
        }
        let mut selected = Vec::with_capacity(wanted.len());
        let mut seen = BTreeSet::new();
        for name in wanted {
            let target = self
                .targets
                .iter()
                .find(|target| target.name == *name)
                .with_context(|| format!("unknown target {name}"))?;
            if seen.insert(name.as_str()) {
                selected.push(target);
            }
        }
        Ok(selected)
    }

    pub fn target(&self, name: &str) -> Result<&Target> {
        self.targets
            .iter()
            .find(|target| target.name == name)
            .with_context(|| format!("unknown target {name}"))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawConfig {
    primary: String,
    #[serde(default)]
    fallbacks: Vec<String>,
    #[serde(default)]
    targets: Vec<String>,
    staging_dir: Option<PathBuf>,
    lock_retry: Option<String>,
    #[serde(default)]
    repos: BTreeMap<String, RawRepo>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawRepo {
    url: String,
    password_file: PathBuf,
    env_file: Option<PathBuf>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawTarget {
    name: String,
    #[serde(default)]
    paths: Vec<PathBuf>,
    #[serde(default)]
    exclude: Vec<String>,
    dump: Option<String>,
    restore: Option<String>,
    user: Option<String>,
    #[serde(default)]
    data_paths: Vec<PathBuf>,
    #[serde(default)]
    allow_empty: bool,
}

fn build_repo(name: String, raw: RawRepo, as_root: bool) -> Result<RepoConfig> {
    let url = raw.url.trim().to_owned();
    if url.is_empty() {
        bail!("repository {name} has an empty url");
    }
    if url_has_embedded_credentials(&url) {
        bail!("repository {name} embeds credentials in url; use env_file instead");
    }
    if !raw.password_file.is_absolute() {
        bail!(
            "repository {name} password_file {} must be absolute",
            raw.password_file.display()
        );
    }
    ownership::check_credential_file(&raw.password_file, as_root)?;

    let mut env = Vec::new();
    if let Some(env_file) = &raw.env_file {
        if !env_file.is_absolute() {
            bail!(
                "repository {name} env_file {} must be absolute",
                env_file.display()
            );
        }
        ownership::check_credential_file(env_file, as_root)?;
        let text = fs::read_to_string(env_file)
            .with_context(|| format!("reading {}", env_file.display()))?;
        env = parse_env_file(&text).with_context(|| format!("parsing {}", env_file.display()))?;
    }

    Ok(RepoConfig {
        name,
        url,
        password_file: raw.password_file,
        env,
    })
}

fn build_target(source: PathBuf, raw: RawTarget) -> Result<Target> {
    validate_target_name(&raw.name)
        .with_context(|| format!("in target file {}", source.display()))?;

    let paths = raw
        .paths
        .into_iter()
        .map(|path| normalize_path(path, "paths"))
        .collect::<Result<Vec<_>>>()
        .with_context(|| format!("in target {}", raw.name))?;
    let data_paths = raw
        .data_paths
        .into_iter()
        .map(|path| normalize_path(path, "data_paths"))
        .collect::<Result<Vec<_>>>()
        .with_context(|| format!("in target {}", raw.name))?;

    let dump = non_empty(raw.dump, "dump", &raw.name)?;
    let restore = non_empty(raw.restore, "restore", &raw.name)?;

    if paths.is_empty() && dump.is_none() {
        bail!("target {} must define paths or dump", raw.name);
    }
    if dump.is_some() && restore.is_none() {
        bail!("target {} defines dump without restore", raw.name);
    }
    if restore.is_some() && dump.is_none() {
        bail!("target {} defines restore without dump", raw.name);
    }

    if let Some(name) = &raw.user
        && user::by_name(name)?.is_none()
    {
        bail!("target {} references unknown user {name}", raw.name);
    }

    Ok(Target {
        name: raw.name,
        source,
        paths,
        exclude: raw.exclude,
        dump,
        restore,
        user: raw.user,
        data_paths,
        allow_empty: raw.allow_empty,
    })
}

fn non_empty(value: Option<String>, field: &str, target: &str) -> Result<Option<String>> {
    match value {
        Some(text) if text.trim().is_empty() => {
            bail!("target {target} has empty {field}")
        }
        other => Ok(other),
    }
}

fn validate_target_name(name: &str) -> Result<()> {
    if name.is_empty() || name == "." || name == ".." {
        bail!("invalid target name {name:?}");
    }
    if !name
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    {
        bail!("invalid target name {name:?}; use only ASCII letters, digits, '-', '_' and '.'");
    }
    Ok(())
}

fn normalize_path(path: PathBuf, field: &str) -> Result<PathBuf> {
    if !path.is_absolute() {
        bail!("{field} entry {} must be absolute", path.display());
    }
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::RootDir => normalized.push("/"),
            Component::Normal(part) => normalized.push(part),
            Component::CurDir => {}
            Component::ParentDir => {
                bail!("{field} entry {} must not contain '..'", path.display());
            }
            Component::Prefix(_) => normalized.push(component),
        }
    }
    if normalized == Path::new("/") {
        bail!("{field} entry must not be '/'");
    }
    Ok(normalized)
}

fn discover_target_files(patterns: &[String], as_root: bool) -> Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    let mut seen = BTreeSet::new();
    for pattern in patterns {
        if !Path::new(pattern).is_absolute() {
            bail!("target glob {pattern:?} must be absolute");
        }
        if as_root && let Some(prefix) = static_glob_prefix(pattern) {
            ownership::check_existing_dir(&prefix, true)?;
        }
        let entries =
            glob::glob(pattern).with_context(|| format!("invalid target glob {pattern:?}"))?;
        for entry in entries {
            let path = entry.with_context(|| format!("expanding target glob {pattern:?}"))?;
            if seen.insert(path.clone()) {
                files.push(path);
            }
        }
    }
    files.sort();
    Ok(files)
}

fn static_glob_prefix(pattern: &str) -> Option<PathBuf> {
    let mut prefix = PathBuf::new();
    for component in Path::new(pattern).components() {
        let text = component.as_os_str().to_string_lossy();
        if text.contains(['*', '?', '[']) {
            break;
        }
        prefix.push(component);
    }
    if prefix.as_os_str().is_empty() {
        None
    } else {
        Some(prefix)
    }
}

pub fn url_has_embedded_credentials(url: &str) -> bool {
    let stripped = url
        .strip_prefix("rest:")
        .or_else(|| url.strip_prefix("s3:"))
        .or_else(|| url.strip_prefix("swift:"))
        .unwrap_or(url);
    let Some((scheme, rest)) = stripped.split_once("://") else {
        return false;
    };
    let authority = rest.split('/').next().unwrap_or("");
    let Some((userinfo, _)) = authority.split_once('@') else {
        return false;
    };
    if matches!(scheme, "http" | "https") {
        return !userinfo.is_empty();
    }
    userinfo.contains(':')
}

pub fn parse_env_file(text: &str) -> Result<Vec<(String, String)>> {
    let mut vars = Vec::new();
    for (index, raw_line) in text.lines().enumerate() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.strip_prefix("export ").map_or(line, str::trim_start);
        let Some((key, raw_value)) = line.split_once('=') else {
            bail!("line {}: expected KEY=VALUE", index + 1);
        };
        let key = key.trim();
        if key.is_empty() || !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            bail!("line {}: invalid variable name {key:?}", index + 1);
        }
        let value = unquote_env(raw_value.trim())
            .with_context(|| format!("line {}: invalid value for {key}", index + 1))?;
        vars.push((key.to_owned(), value));
    }
    Ok(vars)
}

fn unquote_env(value: &str) -> Result<String> {
    if let Some(inner) = value.strip_prefix('\'') {
        let Some(inner) = inner.strip_suffix('\'') else {
            bail!("unterminated single quote");
        };
        return Ok(inner.to_owned());
    }
    if let Some(inner) = value.strip_prefix('"') {
        let Some(inner) = inner.strip_suffix('"') else {
            bail!("unterminated double quote");
        };
        let mut out = String::with_capacity(inner.len());
        let mut chars = inner.chars();
        while let Some(c) = chars.next() {
            if c == '\\' {
                match chars.next() {
                    Some('n') => out.push('\n'),
                    Some('r') => out.push('\r'),
                    Some('t') => out.push('\t'),
                    Some('\\') => out.push('\\'),
                    Some('"') => out.push('"'),
                    Some(other) => {
                        out.push('\\');
                        out.push(other);
                    }
                    None => out.push('\\'),
                }
            } else {
                out.push(c);
            }
        }
        return Ok(out);
    }
    Ok(value.to_owned())
}

#[cfg(test)]
#[path = "../tests/config.rs"]
mod tests;
