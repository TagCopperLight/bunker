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
$ mkdir -p /srv/empty-ok /srv/healthy && printf 'good\n' > /srv/healthy/data.txt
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
$ bunker backup
[error] backup/a-missing: backup a-missing failed: paths guard: path /srv/does-not-exist does not exist
[error] backup/b-excluded: backup b-excluded failed: paths guard: no files found in target paths (set allow_empty = true to allow empty targets)
[error] backup/c-bad-dump: backup c-bad-dump failed: dump command: exited with status 2: boom
[error] backup/d-empty-dump: backup d-empty-dump failed: dump produced no non-empty files
\[info\] backup/e-empty-ok: backup e-empty-ok: snapshot [0-9a-f]{8} \(.* added in .*\) (re)
\[info\] backup/f-healthy: backup f-healthy: snapshot [0-9a-f]{8} \(.* added in .*\) (re)
Error: 4 target backup(s) failed
[exit 1]
$ ls -A /var/lib/bunker/staging
.bunker.lock
$ restic -r /backups/local --password-file /etc/bunker/local.password snapshots --json | jq -r 'map(.tags[0]) | sort | .[]'
target:e-empty-ok
target:f-healthy
```
