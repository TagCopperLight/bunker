# Backup, status, and plain restic recovery

Initialize a real restic repository, configure two targets (a plain files target and a service with a SQLite dump running as `services`), back them up, inspect JSON status, and verify stock `restic` can recover a snapshot directly without bunker.

```console
$ printf 'test-password\n' | install -m 600 /dev/stdin /etc/bunker/local.password
$ restic -r /backups/local --password-file /etc/bunker/local.password init >/dev/null
$ cat <<'EOF' > /etc/bunker/config.toml
> primary = "local"
> targets = [
>   "/etc/bunker/targets.d/*.toml",
>   "/var/lib/services/*/backup.toml",
> ]
>
> [repos.local]
> url = "/backups/local"
> password_file = "/etc/bunker/local.password"
> EOF
$ mkdir -p /srv/docs/cache && printf 'readme\n' > /srv/docs/readme.txt && printf 'junk\n' > /srv/docs/cache/tmp.dat
$ cat <<'EOF' > /etc/bunker/targets.d/docs.toml
> name = "docs"
> paths = ["/srv/docs"]
> exclude = ["cache/"]
> EOF
$ install -d -o root -g services -m 750 /var/lib/services/app
$ install -d -o services -g services -m 750 /srv/app /srv/app/uploads /srv/app/db
$ su -s /bin/sh services -c 'printf "photo-1\n" > /srv/app/uploads/a.txt && sqlite3 /srv/app/db/app.db "CREATE TABLE items(name TEXT); INSERT INTO items VALUES (\"alpha\");"'
$ cat <<'EOF' > /var/lib/services/app/backup.toml
> name = "app"
> paths = ["/srv/app/uploads"]
> data_paths = ["/srv/app/db"]
> user = "services"
> dump = "sqlite3 /srv/app/db/app.db \".backup '$BUNKER_DUMP_DIR/app.db'\""
> restore = "cp \"$BUNKER_DUMP_DIR/app.db\" /srv/app/db/app.db"
> EOF
$ bunker status --offline
Repositories:
  local  primary  /backups/local  (not queried)

Targets:
  app   paths+dump  no snapshot
  docs  paths       no snapshot
$ bunker backup
\[info\] backup/app: backup app: snapshot [0-9a-f]{8} \(.* added in .*\) (re)
\[info\] backup/docs: backup docs: snapshot [0-9a-f]{8} \(.* added in .*\) (re)
$ ls -A /var/lib/bunker/staging
.bunker.lock
$ bunker status --json | jq -r '.targets[] | "\(.name) dump=\(.dump) repo=\(.latest.repo) host=\(.latest.hostname)"'
app dump=true repo=local host=server1
docs dump=false repo=local host=server1
$ restic -r /backups/local --password-file /etc/bunker/local.password snapshots --json | jq -r 'map(.tags[0]) | sort | .[]'
target:app
target:docs
$ restic -r /backups/local --password-file /etc/bunker/local.password restore latest --tag target:docs --target /tmp/manual-docs >/dev/null
$ cat /tmp/manual-docs/srv/docs/readme.txt
readme
$ test ! -e /tmp/manual-docs/srv/docs/cache/tmp.dat
$ restic -r /backups/local --password-file /etc/bunker/local.password restore latest --tag target:app --target /tmp/manual-app >/dev/null
$ sqlite3 /tmp/manual-app/var/lib/bunker/staging/app/app.db 'SELECT name FROM items;'
alpha
```
