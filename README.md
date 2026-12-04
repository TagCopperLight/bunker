<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/wordmark-dark.svg">
    <img src="assets/wordmark.svg" alt="bunker" width="280">
  </picture>
</p>

bunker backs up and restores a machine's declared targets through [restic](https://restic.net). Each service or folder declares its paths and optional dump and restore commands in its own small file, while bunker runs dumps, guards against empty backups, stores one snapshot stream per target, refuses to overwrite existing data on restore without asking, and falls back to another repository when the primary is gone.

[The design](docs/BUNKER.md) describes how it works.

## How a target looks

Each target lives in its own TOML file—in a drop-in folder like `/etc/bunker/targets.d/` or right next to a service's own files:

```toml
name = "photos"
paths = ["/srv/photos/library"]
exclude = ["thumbs/"]
user = "services"
data_paths = ["/srv/photos/pgdata"]
dump = "docker compose -f /var/lib/services/photos/compose.yaml exec -T db pg_dump -Fc -U postgres photos > \"$BUNKER_DUMP_DIR/db.dump\""
restore = "/etc/bunker/scripts/pg-restore photos \"$BUNKER_DUMP_DIR/db.dump\""
```

Snapshots stay in plain restic format with no custom archive or encryption layer, so stock `restic` can always restore any target on its own.

## Getting started

1. **Install `restic`** on the machine and initialize your repository.
2. **Download bunker** and verify its checksum:

   ```sh
   base=https://github.com/TagCopperLight/bunker/releases/latest/download
   curl -fLO $base/bunker-x86_64 -fLO $base/SHA256SUMS
   sha256sum -c SHA256SUMS && sudo install -m 755 bunker-x86_64 /usr/local/bin/bunker
   ```

3. **Configure `/etc/bunker/config.toml`** with your repository URL, `0600` credential files and target globs, then add target files.
4. **Run it**:

   ```sh
   sudo bunker status
   sudo bunker backup
   sudo bunker restore photos
   sudo bunker restore --all
   ```

## Design

- [Overview](docs/BUNKER.md)
- [Targets](docs/features/TARGETS.md) — machine config, repositories, credentials and target files
- [Backup](docs/features/BACKUP.md) — dumps, empty-data guards and per-target snapshots
- [Restore](docs/features/RESTORE.md) — fallback repositories, safe overwrites and machine installs
- [Reporting](docs/features/REPORTING.md) — journal outcomes, exit codes and JSON status
