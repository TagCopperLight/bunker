# Restore

How bunker restores one target or a whole machine safely, using fallback repositories when needed. Part of [BUNKER](../BUNKER.md).

## Requirements

1. A restore never writes over existing data without explicit confirmation.
2. Single-target and full-machine restores go through the same safety checks.
3. Restore falls back to the configured fallback repositories when the primary is unreachable or holds no snapshot for the target.
4. A confirmed overwrite replaces a target's data instead of merging into it, and leaves the original data intact if the restore fails halfway.
5. A target with a dump gets its dump back in `$BUNKER_DUMP_DIR`, its `restore` command runs on it, and the dump is removed afterwards.

## Choosing the snapshot

- By default bunker takes the latest snapshot of `target:<name>` from `primary`, then from each fallback in order.
- `--repo <name>` queries only that repository. `--snapshot <id>` picks a snapshot by ID or prefix for a single target.
- `--all` fails if no repository is reachable. A target with no snapshot yet is skipped with a warning.

## Existing data

Bunker checks every entry in `paths` and `data_paths`. A path that is missing or an empty folder is empty; anything else is existing data. A target with a `restore` command and neither `paths` nor `data_paths` always counts as having existing data.

When existing data is found, an interactive run lists it and asks before touching the target (declining skips it). A non-interactive run fails unless `--overwrite` is passed.

## Applying a restore

```mermaid
flowchart LR
    repo[("Primary or fallback repo")] --> stage["Extract to temp dir"]
    stage --> swap["Move existing data aside"]
    swap --> apply["Move paths in & run restore cmd"]
    apply -- "success" --> clean["Delete old copy & temp dir"]
    apply -- "failure" --> rollback["Put old copy back & delete temp dir"]
```

The `restore` command runs as `user` with the same environment as `dump`. Existing `data_paths` folders are left empty, with their owner and mode, for it to fill.

## Machine install

A fresh install deploys bunker, its config, credentials and target files with services stopped, runs `bunker restore --all`, and only then starts services and the backup timer. A database target's `restore` command starts a short-lived database against its empty `data_paths`, loads the dump and stops it.

## Choices

- **Stage, move aside, then swap.** A dropped connection or a broken restore command never leaves half-written or lost data.
- **Replace instead of merge.** Files created after the snapshot would otherwise linger and can break an application.
- **Fallback only for restore.** Backing up to a fallback could break an append-only topology or hide a broken primary.
