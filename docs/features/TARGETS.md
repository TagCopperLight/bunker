# Targets

How a machine configures its repositories and declares each target to back up and restore. Part of [BUNKER](../BUNKER.md).

## Requirements

1. One machine config names the primary repository, any fallback repositories and where target files live.
2. Each target sits in its own file, so adding, changing or removing a target touches one place.
3. Target names are unique across a repository, and duplicate names on one machine are refused before any run.
4. Credentials live in separate files readable only by their owner, never inline in config or command arguments.
5. When running as root, bunker refuses any config file, target file, credential file or parent folder writable by another user.

## Design

### Machine config

One file, `/etc/bunker/config.toml`, holds the machine's settings:

```toml
primary = "local"
fallbacks = ["offsite"]
targets = [
    "/etc/bunker/targets.d/*.toml",
    "/var/lib/services/*/backup.toml",
]
staging_dir = "/var/lib/bunker/staging"
lock_retry = "15m"

[repos.local]
url = "rest:https://backup-local.example/repo"
password_file = "/etc/bunker/local.password"
env_file = "/etc/bunker/local.env"

[repos.offsite]
url = "rest:https://backup-offsite.example/repo"
password_file = "/etc/bunker/offsite.password"
env_file = "/etc/bunker/offsite.env"
```

- `primary` names the repository backups write to and restores try first.
- `fallbacks` is an optional ordered list of repository names that restores try when `primary` is unreachable or holds no snapshot for a target.
- `targets` lists glob patterns of target files to load. Each matching file declares one target.
- `staging_dir` is where dump output is written during a backup (default `/var/lib/bunker/staging`).
- `lock_retry` is passed to restic (`--retry-lock`), so a backup that overlaps a server-side `prune` or `check` waits instead of failing immediately.
- Each `[repos.<name>]` entry gives restic's repository `url`, a `password_file` holding the restic repository password, and an optional `env_file` holding backend credentials (such as `RESTIC_REST_USERNAME` and `RESTIC_REST_PASSWORD`). Bunker refuses credentials embedded in `url`.

### Target files

Each target file declares one named piece of data:

```toml
name = "photos"
paths = ["/srv/photos/library"]
exclude = ["thumbs/"]
user = "services"
data_paths = ["/srv/photos/pgdata"]
dump = "docker compose -f /var/lib/services/photos/compose.yaml exec -T db pg_dump -Fc -U postgres photos > \"$BUNKER_DUMP_DIR/db.dump\""
restore = "/etc/bunker/scripts/pg-restore photos \"$BUNKER_DUMP_DIR/db.dump\""
```

- `name`: globally unique target name within the repository (required).
- `paths`: absolute paths of files or folders backed up directly by restic.
- `exclude`: optional restic exclude patterns for `paths` (for example excluding live SQLite files when a dump saves them cleanly).
- `dump`: optional shell command that writes consistent data into `$BUNKER_DUMP_DIR`.
- `restore`: shell command that loads `$BUNKER_DUMP_DIR` back into place. Required whenever `dump` is set.
- `user`: optional OS user to run `dump` and `restore` as (defaults to the user running bunker).
- `data_paths`: absolute paths holding live data that `dump`/`restore` manage outside `paths`, so restore can check whether data already exists on disk before writing.
- `allow_empty`: optional boolean (default `false`), allowing a target whose `paths` are legitimately empty.

A target must define at least one of `paths` or `dump`. All paths in `paths` and `data_paths` must be absolute.

### Ownership checks

Because bunker runs as root on servers and executes shell commands from target files, it verifies before running that the config file, every matched target file, every credential file and their parent folders are owned by root and not writable by group or others. Credential files must additionally be unreadable by group and others (`0600` or stricter). Any violation aborts the run before any command or restic call executes.

## Choices

- **Target discovery by glob.** Listing globs in `config.toml` lets a service keep its `backup.toml` next to its own files while non-service targets live in `/etc/bunker/targets.d/`, without coupling bunker to any service manager.
- **Explicit `name` in every target file.** A file named `backup.toml` inside a service folder carries its own name regardless of folder layout.
- **`restore` is required whenever `dump` is set.** Writing the restore path alongside the dump ensures a target is actually restorable before an outage.
- **Staging on disk, not `/tmp` or `/run`.** `/tmp` and `/run` are often RAM-backed tmpfs; large database dumps should not risk exhausting memory.
- **Backend credentials in `env_file`.** Keeps secrets out of `url` and process lists while supporting `rest-server` auth and any other restic backend uniformly.
