# Internals

Subtle OS, restic and journald behaviour that `bunker` relies on. Check this file before simplifying a workaround, and add to it when a new quirk surfaces.

## Staging directory permissions (`0711`)

When a target sets `user`, its dump folder `<staging_dir>/<target>` is owned by `user` with mode `0700`. For that user to traverse into `<staging_dir>/<target>`, `staging_dir` itself must grant execute (`+x`) to others. Using `0711` lets target users enter their own dump folder without being able to list other targets in `staging_dir`, while keeping `staging_dir` root-owned and unwritable by non-root users.

## Dropping privileges via `pre_exec`

Target `dump` and `restore` commands run directly through `/bin/sh -eu -c` after calling `setgroups`, `setgid` and `setuid` in that order inside `pre_exec`, instead of invoking `runuser`. `setgroups` must happen before `setuid` while the process still holds `CAP_SETGID`, and skipping PAM avoids PAM modules stripping `XDG_RUNTIME_DIR` or failing in minimal containers.

## Cross-filesystem restore moves (`EXDEV`)

`restic restore` extracts into `staging_dir`, which may live on a different mount than a target's destination path. `move_path` tries `rename` first and, on `EXDEV`, copies recursively (preserving symlinks, modes and ownership when root) into a sibling temp path on the destination filesystem before atomically renaming it into place.

## Recreating `data_paths` directories on overwrite

Unlike `paths`, `data_paths` are populated by the target's `restore` command rather than extracted directly by restic. When an existing `data_path` directory is moved aside during restore, bunker recreates an empty directory at the original path with the moved-aside directory's original owner and mode so the `restore` command running as `user` can write into it immediately. If `restore` fails, rollback removes the newly written directory and renames the moved-aside copy back.

## `restic snapshots --json` output

On an empty repository, older `restic` versions emit `null` rather than `[]`, so snapshot lists are deserialized as `Option<Vec<Snapshot>>`. Snapshot timestamps can carry arbitrary timezone offsets and fractional seconds, so `parse_rfc3339_nanos` normalizes them to UTC nanoseconds before picking the latest snapshot.

## Scoping `exclude` patterns to `paths`

`restic backup` applies every `--exclude` pattern globally across all source paths passed to it, including `<staging_dir>/<target>`. An unanchored pattern like `exclude = ["app.db"]` would therefore silently exclude `$BUNKER_DUMP_DIR/app.db` as well as the live file under `paths`. `restic::scoped_excludes` anchors each relative pattern under every entry in `target.paths` (`<path>/<pattern>` and `<path>/**/<pattern>`) while passing absolute patterns through unchanged, and `backup::check_dump_not_excluded` refuses the backup if any effective exclude still matches `<staging_dir>/<target>` or a file inside it.

## Journald native protocol

`report.rs` writes directly to `/run/systemd/journal/socket` via an unbound `UnixDatagram` socket using systemd's native wire format (`KEY=value\n`, or `KEY\n<u64 le len><bytes>\n` for multiline values). When the socket is absent or refuses datagrams, the same summary is written to stderr so non-systemd and test environments never fail.

## `restic` cache directory under systemd

`restic` fails with `unable to locate cache directory: neither $XDG_CACHE_HOME nor $HOME are defined` when run from a minimal root systemd `Type=oneshot` unit that sets neither `User=` nor `HOME`. When `RESTIC_CACHE_DIR`, `XDG_CACHE_HOME` and `HOME` are all unset (or empty), `Restic::command` sets `RESTIC_CACHE_DIR` to `$CACHE_DIRECTORY` if present (populated by systemd's `CacheDirectory=`), otherwise `/var/cache/bunker` when root or `<temp_dir>/bunker-cache` when unprivileged, before applying any `repo.env` overrides.

## Explicit `LOCK_UN` on `StagingLock` drop

`StagingLock` calls `flock(LOCK_UN)` explicitly in `Drop` instead of relying on `close` alone. In multithreaded processes (such as parallel `cargo test` runs), a sibling thread calling `fork` before `exec` briefly inherits a copy of the lock's open file description despite `O_CLOEXEC`, which would keep the `flock` held past `close` and cause an immediate re-acquire on the same staging directory to fail with `EWOULDBLOCK`.
