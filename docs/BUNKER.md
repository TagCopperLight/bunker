# bunker

bunker backs up and restores a machine's declared targets through restic. Each target lives in its own small file with its paths and optional dump and restore commands, while bunker handles dumping, snapshotting, safe restores and reporting on top of plain restic repositories.

## Requirements

1. Each target is declared in its own file and stored as its own snapshot stream in restic, identified by its name rather than its machine.
2. A target's paths and dump are saved together in one snapshot, and a failed dump or an empty target writes no snapshot.
3. Targets run independently: one target's failure never stops the others from backing up.
4. A restore never writes over existing data without asking.
5. Snapshots stay in plain restic format with no custom archive or encryption layer, so stock restic alone can restore any target using only the repository credentials.
6. Restoring can pull from a fallback repository when the primary repository is unreachable or has no snapshot for the target.
7. When running as root, bunker refuses any config, target or credential file writable by another user.
8. Every backup run records each target's outcome in the journal, and target state is readable as JSON for other tools.

## Concepts

- **Target**: one named piece of data to back up and restore, declared in its own file with paths and optional dump and restore commands.
- **Dump**: a consistent copy of live data, such as a database export, written by a target's dump command into a staging folder before restic snapshots it.
- **Repository**: a restic repository holding encrypted, deduplicated snapshots. A machine backs up to its primary repository and may list fallback repositories to restore from.

## How it fits together

```mermaid
flowchart LR
    defs["Target files"] --> bunker["bunker"]
    creds["Repo credentials"] --> bunker
    data[("Paths & live services")] -- "read / dump" --> bunker
    bunker -- "per-target snapshots" --> primary[("Primary repo")]
    primary -. "restore" .-> bunker
    fallback[("Fallback repo")] -. "fallback restore" .-> bunker
    bunker -- "safe restore" --> data
    bunker -- "outcomes" --> journal["Journal / status"]
```

## Features

| File                               | What it covers                                                                |
| ---------------------------------- | ----------------------------------------------------------------------------- |
| [TARGETS](features/TARGETS.md)     | Config, repositories, credentials, target discovery and target declarations   |
| [BACKUP](features/BACKUP.md)       | Running dumps, empty-data guards, snapshot layout and failure isolation       |
| [RESTORE](features/RESTORE.md)     | Safe single and full-machine restores, fallback repos and restore commands    |
| [REPORTING](features/REPORTING.md) | Journal outcomes, exit codes and machine-readable status                      |

## Commands

All commands accept `--config <path>` (default `/etc/bunker/config.toml`).

| Command | What it does |
| --- | --- |
| `backup [target...]` | Backs up all configured targets, or only the named ones, to the primary repository. Runs dumps, guards against empty data, cleans staging and records one journal entry per target. |
| `restore <target> [--snapshot <id>] [--repo <name>] [--overwrite]` | Restores one target from `primary` (falling back through `fallbacks` unless `--repo` is set). Prompts before overwriting existing data interactively, or refuses unless `--overwrite` is passed. |
| `restore --all [--repo <name>] [--overwrite]` | Restores every configured target through the same safety checks. Fails if no repository is reachable; warns and skips targets that have no snapshot yet. |
| `status [--json] [--offline]` | Lists configured repositories, discovered targets and each target's latest snapshot. `--offline` skips querying repositories; `--json` emits the same structure as JSON. |
| `version` | Prints bunker's version. |
