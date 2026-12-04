# Restore

How bunker restores one target or a whole machine safely, using fallback repositories when needed. Part of [BUNKER](../BUNKER.md).

## Requirements

1. A restore never writes over existing data without explicit confirmation.
2. Single-target restores and full-machine restores go through the same safety checks.
3. Restoring falls back to configured fallback repositories when the primary is unreachable or holds no snapshot for the target.
4. A confirmed overwrite replaces a target's data cleanly rather than merging restored files with leftover newer files, and leaves the original data intact if restore fails halfway.
5. Restoring a target with a dump extracts the dump to a temporary folder, runs the target's restore command and removes the temporary folder afterward.

## Design

### Choosing the repository and snapshot

For each target to restore, bunker resolves a snapshot tagged `target:<name>`:

- By default it queries `primary` for the latest snapshot. If `primary` is unreachable or has no snapshot for `target:<name>`, bunker tries each repository in `fallbacks` in order.
- If the caller explicitly selects a repository, only that repository is queried.
- For a single target, the caller may name a specific snapshot ID instead of `latest`.
- In a full-machine restore (all configured targets), if every repository is unreachable or fails authentication, restore fails. If repositories are reachable and a declared target simply has no snapshot yet (such as a brand-new service), bunker warns and skips it rather than aborting the rest.

### Detecting existing data

Before touching anything on disk, bunker checks the target's protected paths: all entries in `paths` and `data_paths`.

- A path counts as **empty** if it does not exist or is an empty directory. Anything else counts as **existing data**.
- If a target has a `restore` command and declares neither `paths` nor `data_paths`, bunker cannot tell whether live data exists, so it treats the target as having existing data.

When existing data is present:

- In an interactive terminal, bunker lists the non-empty paths and asks for confirmation before touching that target. Declining skips the target without error.
- In a non-interactive run, bunker refuses and exits with an error unless an explicit overwrite flag was passed.
- When all protected paths are absent or empty, restore proceeds without prompting.

### Restoring paths and dumps

```mermaid
flowchart LR
    repo[("Primary or fallback repo")] --> stage["Extract to temp dir"]
    stage --> swap["Move existing data aside"]
    swap --> apply["Move paths in & run restore cmd"]
    apply -- "success" --> clean["Delete old copy & temp dir"]
    apply -- "failure" --> rollback["Put old copy back & delete temp dir"]
```

1. **Extract first.** Bunker runs `restic restore` into a fresh temporary folder on the same filesystem (or inside `staging_dir`), never directly onto live paths. If extraction fails, nothing on disk has changed.
2. **Swap aside existing data.** If a confirmed overwrite is replacing existing `paths` or `data_paths`, bunker moves the existing entries aside to a sibling backup path before writing the new data.
3. **Put `paths` in place.** Bunker moves each restored path into its destination (creating missing parent folders as needed).
4. **Run `restore` for dumps.** When the target has a `restore` command, bunker gives ownership of the extracted `<staging_dir>/<target>/` folder to `user` (mode `0700`) and runs `restore` through `/bin/sh -eu -c <cmd>` as `user` (with `HOME`, `XDG_RUNTIME_DIR`, `BUNKER_DUMP_DIR` and `BUNKER_TARGET`).
5. **Commit or roll back.** If everything succeeds, bunker removes the moved-aside old data and the temporary folder. If any step fails, bunker puts the moved-aside old data back in place, removes the temporary folder and reports the failure.

### Machine install flow

Bunker has no installer-specific coupling. During a fresh install, the machine installer deploys bunker, its config, credentials, target files and service definitions while leaving services stopped and the backup timer inactive, brings up networking, runs bunker to restore all targets (using a fallback repository when the local backup server is the machine being rebuilt), and only then starts the services and enables the backup timer.

For services with a client-server database such as Postgres, the target's `restore` command itself starts a short-lived database container against its empty `data_paths`, feeds `$BUNKER_DUMP_DIR` into it and stops the container again—keeping the full service stopped until restore completes.

## Choices

- **Stage first, move old data aside, then swap.** Extracting into a temporary folder and keeping the old copy until the restore command exits zero ensures a dropped connection or broken restore command never leaves half-written or lost data.
- **Replace instead of merge on overwrite.** Unpacking restic directly over an existing folder leaves files created after the snapshot behind, which can break an application.
- **Database restore commands manage their own temporary database process.** Keeps bunker and the machine installer unaware of Docker or Postgres while preserving the invariant that no service starts empty before restore finishes.
- **Fallback applies to restore only.** Backing up silently to a fallback could violate append-only topology or mask a broken primary server; restoring should succeed from whichever surviving copy is available.
