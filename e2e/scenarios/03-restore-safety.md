# Safe restore, clean overwrite, rollback, and snapshot selection

Restore succeeds silently on empty directories, refuses non-interactive overwrites without `--overwrite`, replaces existing data cleanly (removing newer leftover files) with `--overwrite`, rolls back both `paths` and `data_paths` if the restore command fails, and supports restoring a specific older snapshot.

```console
$ printf 'test-password\n' | install -m 600 /dev/stdin /etc/bunker/local.password
$ restic -r /backups/local --password-file /etc/bunker/local.password init >/dev/null
$ cat <<'EOF' > /etc/bunker/config.toml
> primary = "local"
> targets = ["/var/lib/services/*/backup.toml"]
>
> [repos.local]
> url = "/backups/local"
> password_file = "/etc/bunker/local.password"
> EOF
$ install -d -o root -g services -m 750 /var/lib/services/app
$ install -d -o services -g services -m 750 /srv/app /srv/app/files /srv/app/db
$ su -s /bin/sh services -c 'printf "v1\n" > /srv/app/files/state.txt && sqlite3 /srv/app/db/app.db "CREATE TABLE k(v TEXT); INSERT INTO k VALUES (\"row1\");"'
$ cat <<'EOF' > /var/lib/services/app/backup.toml
> name = "app"
> paths = ["/srv/app/files"]
> data_paths = ["/srv/app/db"]
> user = "services"
> dump = "test \"$(id -un)\" = services && test \"$XDG_RUNTIME_DIR\" = \"/run/user/$(id -u)\" && sqlite3 /srv/app/db/app.db \".backup '$BUNKER_DUMP_DIR/app.db'\""
> restore = "test \"$(id -un)\" = services && cp \"$BUNKER_DUMP_DIR/app.db\" /srv/app/db/app.db"
> EOF
$ bunker backup
\[info\] backup/app: backup app: snapshot [0-9a-f]{8} \(.* added in .*\) (re)
$ bunker status --json | jq -r '.targets[0].latest.id' > /root/snap1
$ sleep 1
$ su -s /bin/sh services -c 'printf "v2\n" > /srv/app/files/state.txt && sqlite3 /srv/app/db/app.db "UPDATE k SET v=\"row2\";"'
$ bunker backup
\[info\] backup/app: backup app: snapshot [0-9a-f]{8} \(.* added in .*\) (re)
$ rm -rf /srv/app/files /srv/app/db && install -d -o services -g services -m 750 /srv/app/db
$ bunker restore app
Restored app from local \([0-9a-f]{8}\) (re)
$ cat /srv/app/files/state.txt
v2
$ sqlite3 /srv/app/db/app.db 'SELECT v FROM k;'
row2
$ su -s /bin/sh services -c 'printf "live\n" > /srv/app/files/state.txt && printf "extra\n" > /srv/app/files/leftover.txt && sqlite3 /srv/app/db/app.db "UPDATE k SET v=\"live-db\";"'
$ bunker restore app
Error: existing data found for target app (/srv/app/files, /srv/app/db); pass --overwrite to replace
[exit 1]
$ cat /srv/app/files/state.txt
live
$ bunker restore app --overwrite
Restored app from local \([0-9a-f]{8}\) (re)
$ cat /srv/app/files/state.txt
v2
$ test ! -e /srv/app/files/leftover.txt
$ sqlite3 /srv/app/db/app.db 'SELECT v FROM k;'
row2
$ su -s /bin/sh services -c 'printf "keep-me\n" > /srv/app/files/state.txt && sqlite3 /srv/app/db/app.db "UPDATE k SET v=\"keep-db\";"'
$ cat <<'EOF' > /var/lib/services/app/backup.toml
> name = "app"
> paths = ["/srv/app/files"]
> data_paths = ["/srv/app/db"]
> user = "services"
> dump = "true"
> restore = "echo db-load-failed >&2; exit 1"
> EOF
$ bunker restore app --overwrite
Error: restore command: exited with status 1: db-load-failed
[exit 1]
$ cat /srv/app/files/state.txt
keep-me
$ sqlite3 /srv/app/db/app.db 'SELECT v FROM k;'
keep-db
$ ls -A /var/lib/bunker/staging
.bunker.lock
$ cat <<'EOF' > /var/lib/services/app/backup.toml
> name = "app"
> paths = ["/srv/app/files"]
> data_paths = ["/srv/app/db"]
> user = "services"
> dump = "true"
> restore = "cp \"$BUNKER_DUMP_DIR/app.db\" /srv/app/db/app.db"
> EOF
$ bunker restore app --snapshot "$(cat /root/snap1)" --overwrite
Restored app from local \([0-9a-f]{8}\) (re)
$ cat /srv/app/files/state.txt
v1
$ sqlite3 /srv/app/db/app.db 'SELECT v FROM k;'
row1
```
