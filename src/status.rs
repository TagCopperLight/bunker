use crate::{
    config::Config,
    restic::{self, Restic, Snapshot},
};
use anyhow::Result;
use serde::Serialize;
use std::{collections::BTreeMap, path::PathBuf};

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct StatusReport {
    pub primary: String,
    pub fallbacks: Vec<String>,
    pub repos: Vec<RepoStatus>,
    pub targets: Vec<TargetStatus>,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct RepoStatus {
    pub name: String,
    pub role: String,
    pub url: String,
    pub reachable: Option<bool>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct TargetStatus {
    pub name: String,
    pub file: PathBuf,
    pub paths: Vec<PathBuf>,
    pub data_paths: Vec<PathBuf>,
    pub dump: bool,
    pub latest: Option<LatestSnapshot>,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct LatestSnapshot {
    pub repo: String,
    pub id: String,
    pub time: String,
    pub hostname: String,
}

pub fn run(config: &Config, json: bool, offline: bool) -> Result<()> {
    let restic = Restic::new(&config.lock_retry);
    let report = collect(config, offline, &restic);
    if json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        print!("{}", format_human(&report));
    }
    Ok(())
}

pub fn collect(config: &Config, offline: bool, restic: &Restic) -> StatusReport {
    let mut ordered_repos = vec![(config.primary_repo(), "primary")];
    for fallback in &config.fallbacks {
        if let Some(repo) = config.repos.get(fallback) {
            ordered_repos.push((repo, "fallback"));
        }
    }

    let mut repos = Vec::with_capacity(ordered_repos.len());
    let mut snapshots_by_repo = BTreeMap::<String, Vec<Snapshot>>::new();

    for (repo, role) in &ordered_repos {
        if offline {
            repos.push(RepoStatus {
                name: repo.name.clone(),
                role: (*role).to_owned(),
                url: repo.url.clone(),
                reachable: None,
                error: None,
            });
            continue;
        }
        match restic.snapshots(repo, None) {
            Ok(list) => {
                snapshots_by_repo.insert(repo.name.clone(), list);
                repos.push(RepoStatus {
                    name: repo.name.clone(),
                    role: (*role).to_owned(),
                    url: repo.url.clone(),
                    reachable: Some(true),
                    error: None,
                });
            }
            Err(err) => {
                repos.push(RepoStatus {
                    name: repo.name.clone(),
                    role: (*role).to_owned(),
                    url: repo.url.clone(),
                    reachable: Some(false),
                    error: Some(format!("{err:#}")),
                });
            }
        }
    }

    let mut targets = Vec::with_capacity(config.targets.len());
    for target in &config.targets {
        let mut latest = None;
        if !offline {
            for (repo, _) in &ordered_repos {
                if let Some(snaps) = snapshots_by_repo.get(&repo.name)
                    && let Some(snap) = restic::latest_for_target(snaps, &target.name)
                {
                    latest = Some(LatestSnapshot {
                        repo: repo.name.clone(),
                        id: snap.display_id().to_owned(),
                        time: snap.time.clone(),
                        hostname: snap.hostname.clone(),
                    });
                    break;
                }
            }
        }
        targets.push(TargetStatus {
            name: target.name.clone(),
            file: target.source.clone(),
            paths: target.paths.clone(),
            data_paths: target.data_paths.clone(),
            dump: target.dump.is_some(),
            latest,
        });
    }

    StatusReport {
        primary: config.primary.clone(),
        fallbacks: config.fallbacks.clone(),
        repos,
        targets,
    }
}

pub fn format_human(report: &StatusReport) -> String {
    let mut out = String::new();
    out.push_str("Repositories:\n");
    let repo_w = report.repos.iter().map(|r| r.name.len()).max().unwrap_or(0);
    let role_w = report.repos.iter().map(|r| r.role.len()).max().unwrap_or(0);
    for repo in &report.repos {
        let state = match (repo.reachable, &repo.error) {
            (Some(true), _) => "ok".to_owned(),
            (Some(false), Some(err)) => format!("error: {err}"),
            (Some(false), None) => "unreachable".to_owned(),
            (None, _) => "not queried".to_owned(),
        };
        out.push_str(&format!(
            "  {:repo_w$}  {:role_w$}  {}  ({state})\n",
            repo.name, repo.role, repo.url
        ));
    }

    out.push_str("\nTargets:\n");
    if report.targets.is_empty() {
        out.push_str("  (none)\n");
        return out;
    }

    let name_w = report
        .targets
        .iter()
        .map(|t| t.name.len())
        .max()
        .unwrap_or(0);
    for target in &report.targets {
        let kind = match (!target.paths.is_empty(), target.dump) {
            (true, true) => "paths+dump",
            (true, false) => "paths",
            (false, true) => "dump",
            (false, false) => "none",
        };
        let snap = match &target.latest {
            Some(latest) => {
                let host = if latest.hostname.is_empty() {
                    String::new()
                } else {
                    format!(" from {}", latest.hostname)
                };
                format!("{} {} ({}){host}", latest.id, latest.time, latest.repo)
            }
            None => "no snapshot".to_owned(),
        };
        out.push_str(&format!("  {:name_w$}  {:10}  {snap}\n", target.name, kind));
    }
    out
}

#[cfg(test)]
#[path = "../tests/status.rs"]
mod tests;
