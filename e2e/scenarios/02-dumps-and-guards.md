# Dump guards, empty guards, and failure isolation

Broken dumps, empty dumps, missing paths, and directories containing only excluded files must abort their target without writing a snapshot, while remaining healthy targets still back up cleanly and staging folders are removed.

```console
$ printf 'test-password\n' | install -m 600 /dev/stdin /etc/bunker/local.password
$ restic -r /backups/local --password-file /etc/bunker/local.password init >/dev/null
$ cat <<'EOF' > /etc/bunker/config.toml
> primary = "local"
> targets = ["/etc/bunker/targets.d/*.toml"]
>
> [repos.local]
> url = "/backups/local"
> password_file = "/etc/bunker/local.password"
> EOF
$ mkdir -p /srv/only-excluded/thumbs && printf 't\n' > /srv/only-excluded/thumbs/a.jpg
$ mkdir -p /srv/empty-ok /srv/healthy /srv/same-name && printf 'good\n' > /srv/healthy/data.txt
$ printf 'key\n' > /srv/same-name/key.txt && sqlite3 /srv/same-name/app.db 'CREATE TABLE items(v TEXT); INSERT INTO items VALUES ("saved");'
$ mkdir -p /var/lib/bunker/staging/stale-from-crash
$ cat <<'EOF' > /etc/bunker/targets.d/01-missing.toml
> name = "a-missing"
> paths = ["/srv/does-not-exist"]
> EOF
$ cat <<'EOF' > /etc/bunker/targets.d/02-excluded.toml
> name = "b-excluded"
> paths = ["/srv/only-excluded"]
> exclude = ["thumbs/"]
> EOF
$ cat <<'EOF' > /etc/bunker/targets.d/03-bad-dump.toml
> name = "c-bad-dump"
> dump = "echo boom >&2; exit 2"
> restore = "true"
> EOF
$ cat <<'EOF' > /etc/bunker/targets.d/04-empty-dump.toml
> name = "d-empty-dump"
> dump = "touch \"$BUNKER_DUMP_DIR/zero.sql\""
> restore = "true"
> EOF
$ cat <<'EOF' > /etc/bunker/targets.d/05-empty-ok.toml
> name = "e-empty-ok"
> paths = ["/srv/empty-ok"]
> allow_empty = true
> EOF
$ cat <<'EOF' > /etc/bunker/targets.d/06-healthy.toml
> name = "f-healthy"
> paths = ["/srv/healthy"]
> EOF
$ cat <<'EOF' > /etc/bunker/targets.d/07-excluded-dump.toml
> name = "g-excluded-dump"
> exclude = ["/var/lib/bunker/staging/g-excluded-dump/dump.sql"]
> dump = "echo data > \"$BUNKER_DUMP_DIR/dump.sql\""
> restore = "true"
> EOF
$ cat <<'EOF' > /etc/bunker/targets.d/08-same-name.toml
> name = "h-same-name"
> paths = ["/srv/same-name"]
> exclude = ["app.db", "app.db-wal", "app.db-shm"]
> data_paths = ["/srv/same-name/app.db"]
> dump = "sqlite3 /srv/same-name/app.db \".backup '$BUNKER_DUMP_DIR/app.db'\""
> restore = "cp \"$BUNKER_DUMP_DIR/app.db\" /srv/same-name/app.db"
> EOF
$ bunker backup
[error] backup/a-missing: backup a-missing failed: paths guard: path /srv/does-not-exist does not exist
[error] backup/b-excluded: backup b-excluded failed: paths guard: no files found in target paths (set allow_empty = true to allow empty targets)
[error] backup/c-bad-dump: backup c-bad-dump failed: dump command: exited with status 2: boom
[error] backup/d-empty-dump: backup d-empty-dump failed: dump produced no non-empty files
\[info\] backup/e-empty-ok: backup e-empty-ok: snapshot [0-9a-f]{8} \(.* added in .*\) (re)
\[info\] backup/f-healthy: backup f-healthy: snapshot [0-9a-f]{8} \(.* added in .*\) (re)
[error] backup/g-excluded-dump: backup g-excluded-dump failed: dump output /var/lib/bunker/staging/g-excluded-dump/dump.sql is matched by exclude patterns
\[info\] backup/h-same-name: backup h-same-name: snapshot [0-9a-f]{8} \(.* added in .*\) (re)
Error: 5 target backup(s) failed
[exit 1]
$ ls -A /var/lib/bunker/staging
.bunker.lock
$ restic -r /backups/local --password-file /etc/bunker/local.password snapshots --json | jq -r 'map(.tags[0]) | sort | .[]'
target:e-empty-ok
target:f-healthy
target:h-same-name
$ restic -r /backups/local --password-file /etc/bunker/local.password restore latest --tag target:h-same-name --target /tmp/check-same-name >/dev/null
$ test ! -e /tmp/check-same-name/srv/same-name/app.db
$ test -f /tmp/check-same-name/var/lib/bunker/staging/h-same-name/app.db
$ rm -rf /srv/same-name && bunker restore h-same-name
Restored h-same-name from local \([0-9a-f]{8}\) (re)
$ cat /srv/same-name/key.txt
key
$ sqlite3 /srv/same-name/app.db 'SELECT v FROM items;'
saved
```
