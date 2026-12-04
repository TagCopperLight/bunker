FROM debian:trixie
RUN apt-get update && apt-get install -y --no-install-recommends restic sqlite3 jq ca-certificates \
 && rm -rf /var/lib/apt/lists/* \
 && useradd -m -s /bin/sh services \
 && install -d -o root -g root -m 755 /etc/bunker /etc/bunker/targets.d /var/lib/bunker /srv /backups \
 && install -d -o root -g services -m 750 /var/lib/services
WORKDIR /root
