# Backup

How bunker runs dumps, guards against empty backups and writes per-target snapshots to restic. Part of [BUNKER](../BUNKER.md).

## Requirements

1. Each target produces its own restic snapshot tagged with its target name.
2. A target's paths and dump output are captured together in one snapshot.
3. A failed dump command, an empty dump output, or missing or empty paths abort that target without writing a snapshot.
4. One target's failure never prevents the remaining targets in the same run from backing up.
5. Temporary dump files are removed after each target finishes, whether the backup succeeded or failed.

## Design

### Per-target runs

A backup run loads all configured targets (or only the ones named on the command line) and backs them up one by one to the `primary` repository. Each target runs independently: a dump failure, empty-data refusal or restic error marks that target failed, cleans up its staging folder, records the outcome ([REPORTING](REPORTING.md)) and continues to the next target.

At startup, bunker clears any leftover folders inside `staging_dir` from an interrupted earlier run.

### Running a dump

When a target defines `dump`:

1. Bunker creates a fresh empty folder `<staging_dir>/<target>/`, owned by the target's `user` with mode `0700`.
2. It runs `dump` through `/bin/sh -eu -c <cmd>` as `user`, with that user's groups, `HOME`, and `XDG_RUNTIME_DIR` (`/run/user/<uid>`) set, plus:
   - `BUNKER_DUMP_DIR`: `<staging_dir>/<target>`
   - `BUNKER_TARGET`: `<target>`
3. If the command exits non-zero, or if `<staging_dir>/<target>/` contains no non-empty file, bunker treats the dump as failed and aborts that target.

### Empty-target guard

When a target defines `paths` and `allow_empty` is `false`:

- Every declared path must exist.
- Across those paths (accounting for `exclude`), at least one file must be present.

If a path is missing or nothing exists to back up, bunker aborts that target without creating a snapshot. This prevents a freshly installed or unmounted service from uploading an empty snapshot that becomes the latest one.

### Writing the snapshot

Bunker calls `restic backup` against `primary` with:

- `--tag target:<name>` to identify the target's snapshot stream independently of hostname;
- `--retry-lock <lock_retry>` so backups wait cleanly when the backup server holds an exclusive lock for `prune` or `check`;
- `--exclude` for each pattern in the target's `exclude` list;
- the target's `paths` and, when `dump` ran, `<staging_dir>/<target>`.

No custom archive or wrapper encryption is added. Restoring a snapshot with stock `restic` recovers the target's exact paths and its dump folder directly.

Once `restic backup` finishes or fails, bunker deletes `<staging_dir>/<target>/` so unencrypted dumps never linger on disk.

## Choices

- **Stable staging path per target.** Using `<staging_dir>/<target>/` instead of a random temp path keeps the dump location predictable during manual recovery with plain `restic` and lets restic match parent snapshots across runs.
- **Setting `XDG_RUNTIME_DIR` when switching users.** Rootless user services place their sockets under `/run/user/<uid>`; providing it lets target dump commands stay one-liners.
- **Refusing empty dumps and empty paths by default.** A broken redirect producing a zero-byte file or an un-restored service directory should fail loudly rather than overwriting the latest snapshot.
- **Server maintenance stays outside bunker.** Clients hold append-only credentials; `restic forget --group-by tags --prune`, `restic copy` and `restic check` run on the backup servers with stock restic, where `--group-by tags` applies retention independently to each `target:<name>` stream.
