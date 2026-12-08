# Backup

How bunker runs dumps, guards against empty backups and writes per-target snapshots to restic. Part of [BUNKER](../BUNKER.md).

## Requirements

1. Each target produces its own restic snapshot tagged `target:<name>`.
2. A target's paths and dump output are captured together in one snapshot.
3. A failed dump command, an empty dump, or missing or empty paths abort that target without writing a snapshot.
4. One target's failure never prevents the remaining targets in the same run from backing up.
5. Dump files are removed after each target finishes, whether the backup succeeded or failed.
6. Only one bunker command runs at a time on a machine.

## Behaviour

`bunker backup` backs up every target, or only the named ones, to `primary`. A failing target is reported ([REPORTING](REPORTING.md)) and the run continues with the next one.

### Dumps

When a target defines `dump`, bunker runs it with `/bin/sh -eu` as the target's `user`, with that user's groups, `HOME` and `XDG_RUNTIME_DIR=/run/user/<uid>`, plus:

- `BUNKER_DUMP_DIR`: an empty folder `<staging_dir>/<name>`, readable only by `user`;
- `BUNKER_TARGET`: the target name.

The dump fails if the command exits non-zero, if it writes no non-empty file, or if an `exclude` pattern would drop part of it.

### Empty-target guard

Unless `allow_empty` is set, every declared path must exist and, after excludes, contain at least one file. This keeps a freshly installed or unmounted service from uploading an empty snapshot that becomes the latest one.

### Snapshot

The snapshot holds the target's `paths` and, when a dump ran, `<staging_dir>/<name>`. It is plain restic, so stock `restic restore` recovers both. A backup waits up to `lock_retry` for a server-side lock.

## Choices

- **Stable staging path per target.** A predictable dump location helps manual recovery and lets restic match parent snapshots across runs.
- **`XDG_RUNTIME_DIR` set for the target user.** Rootless services keep their sockets there, so dump commands stay one-liners.
- **Refuse empty data by default.** A broken redirect or an unrestored service should fail loudly instead of replacing the latest snapshot.
- **Server maintenance stays outside bunker.** Clients hold append-only credentials. `restic forget --group-by tags --prune`, `copy` and `check` run on the backup servers.
