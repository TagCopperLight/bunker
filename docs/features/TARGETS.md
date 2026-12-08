# Targets

How a machine configures its repositories and declares each target to back up and restore. Part of [BUNKER](../BUNKER.md).

## Requirements

1. One machine config names the primary repository, any fallback repositories and where target files live.
2. Each target sits in its own file, so adding, changing or removing a target touches one place.
3. Target names are unique across a repository, and duplicate names on one machine are refused before any run.
4. Credentials live in separate files readable only by their owner, never inline in config or command arguments.
5. When running as root, bunker refuses any config file, target file, credential file or parent folder writable by another user.

## Machine config

`/etc/bunker/config.toml` (or `--config <path>`) sets:

- `primary`: the repository backups write to and restores try first.
- `fallbacks`: an optional ordered list of repositories that restores try when `primary` is unreachable or holds no snapshot for a target.
- `targets`: absolute glob patterns of target files. Each matching file declares one target.
- `staging_dir`: where dumps are written (default `/var/lib/bunker/staging`).
- `lock_retry`: how long a backup waits for a server-side lock (default `15m`).
- `[repos.<name>]`: restic's `url`, a `password_file`, and an optional `env_file` of `KEY=value` backend credentials. A `url` with embedded credentials is refused.

## Target files

- `name`: required, unique, made of ASCII letters, digits, `-`, `_` and `.`.
- `paths`: absolute paths backed up directly by restic.
- `exclude`: restic exclude patterns, applied only under `paths`.
- `dump`: a shell command that writes consistent data into `$BUNKER_DUMP_DIR`.
- `restore`: a shell command that loads `$BUNKER_DUMP_DIR` back. Required exactly when `dump` is set.
- `user`: the OS user that runs `dump` and `restore` (default: the user running bunker).
- `data_paths`: absolute paths holding live data that `dump` and `restore` manage, so restore can tell whether data exists.
- `allow_empty`: accept a target whose `paths` are legitimately empty (default `false`).

A target defines `paths`, `dump`, or both. No path may be `/` or contain `..`.

## Ownership checks

When running as root, the config, every target file, every credential file and their parent folders must be owned by root and not writable by group or others. Credential files must also be `0600` or stricter. Any violation aborts the run before any command or restic call.

## Choices

- **Discovery by glob.** A service keeps its `backup.toml` next to its own files without coupling bunker to a service manager.
- **Explicit `name`.** A file called `backup.toml` still carries its own identity.
- **`restore` required with `dump`.** A target is proven restorable before an outage.
- **Staging on disk.** `/tmp` and `/run` are often RAM-backed, and large dumps should not exhaust memory.
