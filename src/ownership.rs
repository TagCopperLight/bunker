use anyhow::{Context, Result, bail};
use std::{
    fs,
    os::unix::fs::MetadataExt,
    path::{Component, Path, PathBuf},
};

pub fn check_config_file(path: &Path, as_root: bool) -> Result<()> {
    let abs = absolute_path(path)?;
    if as_root {
        check_root_chain(&abs)?;
    }
    let meta = fs::metadata(&abs).with_context(|| format!("reading {}", abs.display()))?;
    if !meta.is_file() {
        bail!("{} is not a regular file", abs.display());
    }
    Ok(())
}

pub fn check_credential_file(path: &Path, as_root: bool) -> Result<()> {
    let abs = absolute_path(path)?;
    if as_root {
        check_root_chain(&abs)?;
    }
    let meta = fs::metadata(&abs).with_context(|| format!("reading {}", abs.display()))?;
    if !meta.is_file() {
        bail!("credential file {} is not a regular file", abs.display());
    }
    let mode = meta.mode() & 0o777;
    if mode & 0o077 != 0 {
        bail!(
            "credential file {} has mode {:04o}; must be 0600 or stricter",
            abs.display(),
            mode
        );
    }
    Ok(())
}

pub fn check_existing_dir(path: &Path, as_root: bool) -> Result<()> {
    if !as_root {
        return Ok(());
    }
    let abs = absolute_path(path)?;
    let mut probe = abs.as_path();
    while !probe.exists() {
        match probe.parent() {
            Some(parent) => probe = parent,
            None => return Ok(()),
        }
    }
    check_root_chain(probe)
}

pub fn check_root_chain(path: &Path) -> Result<()> {
    check_components(path)?;
    let canonical =
        fs::canonicalize(path).with_context(|| format!("resolving {}", path.display()))?;
    if canonical != path {
        check_components(&canonical)?;
    }
    Ok(())
}

fn check_components(path: &Path) -> Result<()> {
    let mut current = PathBuf::new();
    for component in path.components() {
        current.push(component);
        if matches!(component, Component::CurDir | Component::ParentDir) {
            continue;
        }
        let meta = fs::symlink_metadata(&current)
            .with_context(|| format!("inspecting {}", current.display()))?;
        if meta.uid() != 0 {
            bail!(
                "{} is owned by uid {}, must be owned by root",
                current.display(),
                meta.uid()
            );
        }
        if !meta.file_type().is_symlink() {
            let mode = meta.mode() & 0o777;
            if mode & 0o022 != 0 {
                bail!(
                    "{} has mode {:04o}; must not be writable by group or others",
                    current.display(),
                    mode
                );
            }
        }
    }
    Ok(())
}

fn absolute_path(path: &Path) -> Result<PathBuf> {
    if path.is_absolute() {
        Ok(path.to_path_buf())
    } else {
        Ok(std::env::current_dir()?.join(path))
    }
}

#[cfg(test)]
#[path = "../tests/ownership.rs"]
mod tests;
