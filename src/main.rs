mod backup;
mod config;
mod ownership;
mod prompt;
mod report;
mod restic;
mod restore;
mod status;
#[cfg(test)]
#[path = "../tests/support.rs"]
mod support;
mod usage;
mod user;

use anyhow::{Result, bail};
use config::{Config, DEFAULT_CONFIG_PATH};
use prompt::Prompt;
use restore::{RestoreOptions, Selection};
use std::{path::PathBuf, process::ExitCode};

fn main() -> ExitCode {
    unsafe { libc::signal(libc::SIGPIPE, libc::SIG_DFL) };
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("Error: {err:#}");
            ExitCode::FAILURE
        }
    }
}

fn run(raw_args: &[String]) -> Result<()> {
    let (config_path, args) = extract_config_flag(raw_args)?;
    let is_help = |arg: &String| matches!(arg.as_str(), "--help" | "-h" | "help");

    match &args[..] {
        [] => {
            println!("{}", usage::text());
            return Ok(());
        }
        [arg] if is_help(arg) => {
            println!("{}", usage::text());
            return Ok(());
        }
        [arg] if matches!(arg.as_str(), "version" | "--version" | "-V") => {
            println!("bunker {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        [cmd, arg] if cmd == "restore" && is_help(arg) => {
            println!("{}", usage::restore());
            return Ok(());
        }
        _ => {}
    }

    let (command, rest) = args.split_first().expect("handled empty args");
    match command.as_str() {
        "backup" => {
            for arg in rest {
                if arg.starts_with('-') {
                    bail!("usage: {}", usage::of("backup"));
                }
            }
            let config = Config::load(&config_path)?;
            backup::run(&config, rest)
        }
        "restore" => {
            let options = parse_restore_args(rest)?;
            let config = Config::load(&config_path)?;
            let mut prompt = Prompt::from_stdio();
            restore::run(&config, &options, &mut prompt)
        }
        "status" => {
            let mut json = false;
            let mut offline = false;
            for arg in rest {
                match arg.as_str() {
                    "--json" => json = true,
                    "--offline" => offline = true,
                    _ => bail!("usage: {}", usage::of("status")),
                }
            }
            let config = Config::load(&config_path)?;
            status::run(&config, json, offline)
        }
        other => bail!("bunker has no command {other}: `bunker --help` lists them"),
    }
}

fn extract_config_flag(args: &[String]) -> Result<(PathBuf, Vec<String>)> {
    let mut config_path = PathBuf::from(DEFAULT_CONFIG_PATH);
    let mut rest = Vec::with_capacity(args.len());
    let mut index = 0;
    while index < args.len() {
        let arg = &args[index];
        if arg == "--config" || arg == "-c" {
            let Some(value) = args.get(index + 1) else {
                bail!("{arg} requires a path");
            };
            config_path = PathBuf::from(value);
            index += 2;
        } else if let Some(value) = arg.strip_prefix("--config=") {
            if value.is_empty() {
                bail!("--config requires a path");
            }
            config_path = PathBuf::from(value);
            index += 1;
        } else {
            rest.push(arg.clone());
            index += 1;
        }
    }
    Ok((config_path, rest))
}

fn parse_restore_args(args: &[String]) -> Result<RestoreOptions> {
    let mut target: Option<String> = None;
    let mut all = false;
    let mut snapshot: Option<String> = None;
    let mut repo: Option<String> = None;
    let mut overwrite = false;

    let mut index = 0;
    while index < args.len() {
        let arg = &args[index];
        match arg.as_str() {
            "--all" => {
                all = true;
                index += 1;
            }
            "--overwrite" => {
                overwrite = true;
                index += 1;
            }
            "--snapshot" => {
                let Some(value) = args.get(index + 1) else {
                    bail!("--snapshot requires an ID");
                };
                if value.is_empty() {
                    bail!("--snapshot requires an ID");
                }
                snapshot = Some(value.clone());
                index += 2;
            }
            "--repo" => {
                let Some(value) = args.get(index + 1) else {
                    bail!("--repo requires a repository name");
                };
                repo = Some(value.clone());
                index += 2;
            }
            other if other.starts_with("--snapshot=") => {
                let value = &other["--snapshot=".len()..];
                if value.is_empty() {
                    bail!("--snapshot requires an ID");
                }
                snapshot = Some(value.to_owned());
                index += 1;
            }
            other if other.starts_with("--repo=") => {
                let value = &other["--repo=".len()..];
                if value.is_empty() {
                    bail!("--repo requires a repository name");
                }
                repo = Some(value.to_owned());
                index += 1;
            }
            other if other.starts_with('-') => {
                bail!("unknown restore flag {other}: `bunker restore --help` lists them");
            }
            positional => {
                if target.is_some() {
                    bail!("restore takes one target name or --all");
                }
                target = Some(positional.to_owned());
                index += 1;
            }
        }
    }

    let selection = match (all, target) {
        (true, Some(_)) => bail!("--all cannot be combined with a target name"),
        (true, None) => {
            if snapshot.is_some() {
                bail!("--snapshot cannot be combined with --all");
            }
            Selection::All
        }
        (false, Some(target)) => Selection::One { target, snapshot },
        (false, None) => bail!("usage: {}", usage::of("restore")),
    };

    Ok(RestoreOptions {
        selection,
        repo,
        overwrite,
    })
}
