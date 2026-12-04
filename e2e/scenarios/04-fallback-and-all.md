# Fallback repositories and full-machine restore

When the primary repository is unreachable, `bunker restore --all` pulls snapshots from the fallback repository, warns and skips a brand-new target with no snapshot yet, and fails hard when every repository is unreachable.

```console
$ printf 'primary-pw\n' | install -m 600 /dev/stdin /etc/bunker/local.password
$ printf 'offsite-pw\n' | install -m 600 /dev/stdin /etc/bunker/offsite.password
$ restic -r /backups/local --password-file /etc/bunker/local.password init >/dev/null
$ restic -r /backups/offsite --password-file /etc/bunker/offsite.password --from-repo /backups/local --from-password-file /etc/bunker/local.password init --copy-chunker-params >/dev/null
$ cat <<'EOF' > /etc/bunker/config.toml
> primary = "local"
> fallbacks = ["offsite"]
> targets = ["/etc/bunker/targets.d/*.toml"]
>
> [repos.local]
> url = "/backups/local"
> password_file = "/etc/bunker/local.password"
>
> [repos.offsite]
> url = "/backups/offsite"
> password_file = "/etc/bunker/offsite.password"
> EOF
$ mkdir -p /srv/docs && printf 'from-backup\n' > /srv/docs/note.txt
$ cat <<'EOF' > /etc/bunker/targets.d/docs.toml
> name = "docs"
> paths = ["/srv/docs"]
> EOF
$ bunker backup
\[info\] backup/docs: backup docs: snapshot [0-9a-f]{8} \(.* added in .*\) (re)
$ restic -r /backups/offsite --password-file /etc/bunker/offsite.password --from-repo /backups/local --from-password-file /etc/bunker/local.password copy >/dev/null
$ cat <<'EOF' > /etc/bunker/targets.d/newapp.toml
> name = "newapp"
> paths = ["/srv/newapp"]
> EOF
$ rm -rf /backups/local /srv/docs
$ bunker restore --all 2>&1
Restored docs from offsite \([0-9a-f]{8}\) (re)
Warning: no snapshot found for target newapp; skipping
$ cat /srv/docs/note.txt
from-backup
$ rm -rf /backups/offsite /srv/docs
$ bunker restore --all
Error: no repository reachable: .* (re)
[exit 1]
```
