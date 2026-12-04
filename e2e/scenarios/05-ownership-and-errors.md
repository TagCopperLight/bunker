# Root ownership, credential permissions, and config validation

When running as root, bunker refuses any config, target, credential file, or parent folder owned by or writable by another user before executing any command.

```console
$ printf 'secret\n' | install -m 600 /dev/stdin /etc/bunker/local.password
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
$ cat <<'EOF' > /var/lib/services/app/backup.toml
> name = "app"
> dump = "touch /tmp/pwned"
> restore = "true"
> EOF
$ chmod 770 /var/lib/services/app
$ bunker backup
Error: /var/lib/services/app has mode 0770; must not be writable by group or others
[exit 1]
$ test ! -e /tmp/pwned
$ chmod 750 /var/lib/services/app
$ chown services:services /var/lib/services/app/backup.toml
$ bunker backup
Error: /var/lib/services/app/backup.toml is owned by uid .*, must be owned by root (re)
[exit 1]
$ test ! -e /tmp/pwned
$ chown root:root /var/lib/services/app/backup.toml
$ chmod 640 /etc/bunker/local.password
$ bunker status --offline
Error: credential file /etc/bunker/local.password has mode 0640; must be 0600 or stricter
[exit 1]
$ chmod 600 /etc/bunker/local.password
$ cat <<'EOF' > /etc/bunker/config.toml
> primary = "local"
> targets = ["/var/lib/services/*/backup.toml"]
>
> [repos.local]
> url = "rest:https://user:pass@backup.example/repo"
> password_file = "/etc/bunker/local.password"
> EOF
$ bunker status --offline
Error: repository local embeds credentials in url; use env_file instead
[exit 1]
```
