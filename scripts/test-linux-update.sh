#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 Thrainkrilleve
# SPDX-License-Identifier: AGPL-3.0-only

# `sovrel update`, `rollback`, `restore` and automatic updates (docs/design/bare-metal.md,
# slice 9), for real, in a container with systemd as PID 1.
#
# Four releases are served from a local web server laid out like GitHub's release downloads:
#
#   v9.9.1  the tree, built with core-api/test-unsigned (the test server's SHA256SUMS is unsigned)
#   v9.9.2  the same plus one extra migration
#   v9.9.3  v9.9.2 whose `sovrel serve` fails on purpose
#   v9.9.4  v9.9.1 under another name: an update with no migrations
#
# v9.9.1 is installed, then: the broken update must roll back with the data intact; the
# migrating update must work and `rollback` must restore the backup taken before it; a
# non-migrating update and its rollback must lose nothing; `restore` must round-trip; automatic
# updates must wait outside their window and update inside it; PostgreSQL must go 18 → 19 → 18
# with nothing lost (`sovrel upgrade postgres`); and old releases are removed.
#
#   scripts/test-linux-update.sh [old dist folder] [new dist folder]
#
# The folders hold the tarballs that become v9.9.1 and v9.9.2, for this machine's architecture, built by
# docker/linux/Dockerfile with CARGO_FEATURES=core-api/test-unsigned; without them the script
# builds both. IMAGE picks the distribution (debian:13). Needs Docker, containers with systemd
# (--privileged), and network access for apt.

set -euo pipefail

REPO=$(git rev-parse --show-toplevel)
# Under $HOME, not /tmp: Docker Desktop shares only some host folders, and /home is one.
WORK=$(mktemp -d "${SOVREL_TEST_TMP:-$HOME}/.sovrel-test.XXXXXX")
NET=sovrel-updatetest
WEB=sovrel-updatetest-web
WEB_IMAGE=busybox:1.37
BOX=sovrel-updatetest-1
TAG=sovrel-updatetest-systemd:1
IMAGE=${IMAGE:-debian:13}
# Placeholder EVE application for the test. Not a real application.
EVE_ID=updatetest
EVE_SECRET=updatetest-secret
MIGRATION=99990101000000_update_test.sql

step() { printf '\n=== %s\n' "$*"; }
fail() { printf 'FAIL: %s\n' "$*" >&2; exit 1; }

cleanup() {
    local rc=$?
    if [ "$rc" -ne 0 ]; then
        echo "--- $BOX: journal ---" >&2
        docker exec "$BOX" journalctl --no-pager -n 60 -u sovrel -u sovrel-backup -u sovrel-update >&2 || true
        docker exec "$BOX" sh -c 'ls -la /opt/sovrel /opt/sovrel/releases; cat /var/lib/sovrel/state/updates.log' >&2 || true
    fi
    docker rm -f "$BOX" "$WEB" >/dev/null 2>&1 || true
    docker rmi "$TAG" >/dev/null 2>&1 || true
    docker network rm "$NET" >/dev/null 2>&1 || true
    rm -rf "$WORK"
    exit "$rc"
}
trap cleanup EXIT

case "$(uname -m)" in
    x86_64|amd64) ARCH=amd64 ;;
    aarch64|arm64) ARCH=arm64 ;;
    *) fail "no Linux release for $(uname -m)" ;;
esac

# The tarball must name the binary's own version; relabel() below gives each test release its
# own name afterwards.
VERSION=v$(sed -n 's/^version = "\(.*\)"$/\1/p' "$REPO/Cargo.toml" | head -n 1)
build() { # <context> <dest>
    docker buildx build -f "$1/docker/linux/Dockerfile" --platform "linux/$ARCH" \
        --build-arg "SOVREL_VERSION=$VERSION" --build-arg CARGO_FEATURES=core-api/test-unsigned \
        --output "type=local,dest=$2" "$1"
}

OLD=${1:-}
NEW=${2:-}
if [ -z "$OLD" ] || [ -z "$NEW" ]; then
    step "building v9.9.1 and v9.9.2"
    OLD="$WORK/old" NEW="$WORK/new"
    build "$REPO" "$OLD"
    mkdir "$WORK/tree"
    # Tracked files and new ones not yet added (ignored files stay out).
    git -C "$REPO" ls-files -z --cached --others --exclude-standard | (cd "$REPO" && xargs -0 tar -cf - --no-recursion) | tar -C "$WORK/tree" -xf -
    printf -- '-- The update test only.\nCREATE TABLE update_test (id INT PRIMARY KEY);\n' \
        > "$WORK/tree/migrations/$MIGRATION"
    build "$WORK/tree" "$NEW"
    rm -rf "$WORK/tree"
fi

# One release folder per version, laid out as GitHub serves them: download/<tag>/<file>.
www="$WORK/www"
publish() { # <version> <tarball>
    local d="$www/download/$1" name="sovrel-$1-linux-$ARCH.tar.gz"
    mkdir -p "$d"
    cp "$2" "$d/$name"
    (cd "$d" && sha256sum "$name" > SHA256SUMS)
}
relabel() { # <tarball> <version> <out> [broken]: the same files under another version
    local t="$WORK/relabel" old
    rm -rf "$t" && mkdir -p "$t"
    tar -C "$t" -xzf "$1"
    old=$(ls "$t")
    mv "$t/$old" "$t/sovrel-$2-linux-$ARCH"
    printf '%s\n' "$2" > "$t/sovrel-$2-linux-$ARCH/VERSION"
    if [ "${4:-}" = broken ]; then
        local d="$t/sovrel-$2-linux-$ARCH"
        mv "$d/sovrel" "$d/sovrel.real"
        # shellcheck disable=SC2016 # the wrapper's own $1 and $0, not this script's
        printf '#!/bin/sh\n# Broken on purpose: migrates and writes units, but never serves.\ncase "$1" in\n    serve) echo "broken on purpose" >&2; exit 1 ;;\nesac\nexec "$(dirname "$0")/sovrel.real" "$@"\n' > "$d/sovrel"
        chmod 755 "$d/sovrel"
    fi
    tar -C "$t" -czf "$3" "sovrel-$2-linux-$ARCH"
    rm -rf "$t"
}
A=$(find "$OLD" -maxdepth 1 -name "sovrel-v*-linux-$ARCH.tar.gz" | head -n 1)
B=$(find "$NEW" -maxdepth 1 -name "sovrel-v*-linux-$ARCH.tar.gz" | head -n 1)
[ -n "$A" ] && [ -n "$B" ] || fail "no tarballs for $ARCH in $OLD and $NEW"
relabel "$A" v9.9.1 "$WORK/a.tar.gz"
relabel "$B" v9.9.2 "$WORK/b.tar.gz"
relabel "$B" v9.9.3 "$WORK/c.tar.gz" broken
relabel "$A" v9.9.4 "$WORK/d.tar.gz"
publish v9.9.1 "$WORK/a.tar.gz"
publish v9.9.2 "$WORK/b.tar.gz"
publish v9.9.3 "$WORK/c.tar.gz"
publish v9.9.4 "$WORK/d.tar.gz"
cp "$REPO/docker/linux/install.sh" "$www/download/v9.9.1/"
(cd "$www/download/v9.9.1" && sha256sum ./*.tar.gz install.sh | sed 's# \./# #' > SHA256SUMS)
latest() { rm -rf "$www/latest" && mkdir -p "$www/latest" && cp -r "$www/download/$1" "$www/latest/download"; }
latest v9.9.2
chmod -R a+rX "$www"

docker network create "$NET" >/dev/null
docker run -d --name "$WEB" --network "$NET" -v "$www:/www:ro" \
    "$WEB_IMAGE" httpd -f -p 8000 -h /www >/dev/null
URL=http://$WEB:8000

step "$IMAGE: a host with systemd"
docker build -q -t "$TAG" - >/dev/null <<EOF
FROM $IMAGE
ENV container=docker
RUN apt-get update -qq && DEBIAN_FRONTEND=noninteractive apt-get upgrade -y -qq >/dev/null \
    && DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends \
        systemd systemd-sysv dbus curl ca-certificates >/dev/null \
    && rm -rf /var/lib/apt/lists/*
STOPSIGNAL SIGRTMIN+3
CMD ["/bin/sh", "-c", "mount --make-rshared / && exec /sbin/init"]
EOF
docker run -d --name "$BOX" --network "$NET" --privileged --cgroupns=private \
    --tmpfs /run --tmpfs /run/lock "$TAG" >/dev/null
for _ in $(seq 1 60); do
    state=$(docker exec "$BOX" systemctl is-system-running 2>/dev/null || true)
    case "$state" in running|degraded) break ;; esac
    sleep 1
done

on_box() { docker exec -e "SOVREL_RELEASES_URL=$URL" "$BOX" "$@"; }
# SQL on standard input, as root (sovrel_owner through peer authentication).
sql() { printf '%s\n' "$1" | docker exec -i "$BOX" psql -X -q -A -t -h /run/postgresql -p "$PGP" -U sovrel_owner -d sovrel; }
current() { on_box readlink /opt/sovrel/current; }
record() { on_box sh -c "sed -n 's/^  \"$1\": \"\(.*\)\",\{0,1\}$/\1/p' /var/lib/sovrel/state/last-update.json"; }
has_table() { [ "$(sql "SELECT count(*) FROM pg_tables WHERE tablename = 'update_test'")" = 1 ]; }
marker() { sql "SELECT value #>> '{}' FROM system_config WHERE key = 'test.marker.$1'"; }
set_marker() { sql "INSERT INTO system_config (key, value) VALUES ('test.marker.$1', '\"$1\"')" >/dev/null; }
pg_major() { sql "SELECT current_setting('server_version_num')::int / 10000"; }
# The roles as setup made them: the app role signs in only as the sovrel user, and can't create.
roles_ok() { # <after what>
    if on_box runuser -u sovrel -- psql -X -h /run/postgresql -p "$PGP" -U sovrel_app -d sovrel \
        -c 'CREATE TABLE app_may_not (id INT)' 2>/dev/null; then
        fail "after $1, the app role can create tables"
    fi
    on_box runuser -u sovrel -- psql -X -h /run/postgresql -p "$PGP" -U sovrel_app -d sovrel -c 'SELECT 1' >/dev/null \
        || fail "after $1, the app role can't sign in"
    if on_box runuser -u nobody -- psql -X -h /run/postgresql -p "$PGP" -U sovrel_app -d sovrel -c 'SELECT 1' 2>/dev/null; then
        fail "after $1, anyone can sign in as the app role"
    fi
}

step "install v9.9.1"
on_box sh -c "curl -fsSL $URL/download/v9.9.1/install.sh | EVE_CLIENT_ID=$EVE_ID EVE_CLIENT_SECRET=$EVE_SECRET \
    SOVREL_RELEASE_URL=$URL/download/v9.9.1 sh -s -- --public-url http://localhost:8080 --https none --yes" \
    </dev/null > "$WORK/setup.txt"
key=$(grep -o 'AGE-SECRET-KEY-[A-Z0-9-]*' "$WORK/setup.txt" | head -n 1)
[ -n "$key" ] || fail "setup showed no backup secret key"
printf '%s\n' "$key" | docker exec -i "$BOX" sh -c 'umask 077; cat > /root/backup.key'
[ "$(current)" = releases/v9.9.1 ] || fail "not on v9.9.1"
PGP=$(on_box sh -c "sed -n 's/.*port=\([0-9]*\).*/\1/p' /etc/sovrel/sovrel.env")
set_marker before
before=$(sql "SELECT count(*) FROM _sqlx_migrations")

step "the IT page knows the install kind, and root reaches the account commands"
on_box systemctl show sovrel -p Environment | grep -q 'SOVREL_INSTALL=bare-metal' ||
    fail "the unit doesn't set SOVREL_INSTALL=bare-metal"
on_box sovrel admin status > "$WORK/admin.txt" 2>&1 || { cat "$WORK/admin.txt"; fail "sovrel admin status as root"; }
cat "$WORK/admin.txt"
grep -q 'sudo sovrel admin init' "$WORK/admin.txt" || fail "admin status doesn't name the Linux command"
out=$(on_box sovrel backup) || fail "sovrel backup"
[[ $out == *'backup sovrel-'* ]] || fail "sovrel backup named no backup: $out"
out=$(on_box sovrel mfa-reset "Nobody Here" 2>&1) && fail "mfa-reset of an unknown name worked"
case $out in *DATABASE_URL*|*"can't reach"*) fail "mfa-reset as root: $out" ;; esac
echo "mfa-reset as root reached the database: $out"

step "a release whose start fails rolls back in the same run, data intact"
if on_box sovrel update v9.9.3 --yes; then fail "the broken update succeeded"; fi
[ "$(current)" = releases/v9.9.1 ] || fail "not back on v9.9.1: $(current)"
on_box sovrel status
[ "$(record result)" = "rolled back" ] || fail "record: $(record result)"
[ "$(marker before)" = before ] || fail "the marker is gone"
if has_table; then fail "the broken release's migration is still there"; fi
[ "$(sql "SELECT count(*) FROM _sqlx_migrations")" = "$before" ] || fail "migrations changed"

step "a migrating update"
on_box sovrel update v9.9.2 --check
on_box sovrel update v9.9.2 --yes
[ "$(current)" = releases/v9.9.2 ] || fail "not on v9.9.2"
has_table || fail "the new migration didn't run"
[ "$(record result)" = updated ] || fail "record: $(record result)"
sql "SELECT value->'last'->>'to' FROM system_config WHERE key = 'update.last'" | grep -qx v9.9.2 \
    || fail "the IT page's record isn't v9.9.2"
on_box sovrel doctor
set_marker after

step "rollback after a migrating update restores the backup taken before it"
if on_box sovrel rollback --yes </dev/null; then fail "rollback ran without the backup key"; fi
on_box sovrel rollback --yes --key-file /root/backup.key
[ "$(current)" = releases/v9.9.1 ] || fail "not back on v9.9.1"
if has_table; then fail "the rolled-back migration's table is still there"; fi
[ "$(marker before)" = before ] || fail "data from before the update is gone"
[ -z "$(marker after)" ] || fail "data written after the update survived the restore"
[ "$(record result)" = undone ] || fail "record: $(record result)"
if on_box sovrel rollback --yes --key-file /root/backup.key; then fail "rolled back twice"; fi
on_box sovrel doctor

step "an update without migrations, and its rollback, lose nothing"
on_box sovrel update v9.9.4 --yes
[ "$(current)" = releases/v9.9.4 ] || fail "not on v9.9.4"
set_marker kept
on_box sovrel rollback --yes </dev/null
[ "$(current)" = releases/v9.9.1 ] || fail "not back on v9.9.1"
[ "$(marker kept)" = kept ] || fail "a rollback without migrations lost data"

step "an update cut off after the switch is finished by running it again, and can be undone"
# shellcheck disable=SC2016 # the container's shell expands these
on_box sh -c 'sovrel update v9.9.2 --yes > /tmp/cut.log 2>&1 & p=$!
    until [ "$(readlink /opt/sovrel/current)" = releases/v9.9.2 ]; do
        kill -0 "$p" 2>/dev/null || { cat /tmp/cut.log; exit 1; }
        sleep 0.02
    done
    kill -9 "$p"' || fail "the update ended before it could be cut off"
[ "$(record result)" = started ] || fail "record after the cut: $(record result)"
out=$(on_box sovrel update v9.9.2 --check)
[[ $out == *'was interrupted'* ]] || fail "update --check doesn't say it was interrupted: $out"
on_box sovrel update v9.9.2 --yes
[ "$(record result)" = updated ] || fail "record after finishing: $(record result)"
on_box sovrel status
has_table || fail "the finished update's migration is missing"
on_box sovrel rollback --yes --key-file /root/backup.key
[ "$(current)" = releases/v9.9.1 ] || fail "not back on v9.9.1"
if has_table; then fail "the rolled-back migration's table is still there"; fi
[ "$(marker kept)" = kept ] || fail "undoing the finished update lost data"

step "restore round trip"
on_box systemctl start sovrel-backup.service
name=$(on_box sh -c 'ls -t /var/lib/sovrel/backups | head -n 1')
set_marker gone
on_box sovrel restore
on_box sovrel restore "$name" --yes --key-file /root/backup.key
[ -z "$(marker gone)" ] || fail "the restore kept data written after the backup"
[ "$(marker kept)" = kept ] || fail "the restore lost data in the backup"
roles_ok "a restore"

step "automatic updates wait for their window, then update"
now=$(date -u +%H)
away=$(( (10#$now + 12) % 24 ))
on_box sovrel update policy patch --window "$(printf '%02d:00-%02d:30' "$away" "$away")"
on_box systemctl is-enabled sovrel-update.timer
on_box sovrel update auto
[ "$(current)" = releases/v9.9.1 ] || fail "updated outside the window"
# Two hours, so the steps below can't run out of it.
on_box sovrel update policy patch --window "$(printf '%02d:00-%02d:00' "$now" $(( (10#$now + 2) % 24 )))"
# v9.9.2 was rolled back by hand above, so the timer leaves it alone.
out=$(on_box sovrel update auto)
[[ $out == *'rolled back by hand'* ]] || fail "auto doesn't say why it skips v9.9.2: $out"
[ "$(current)" = releases/v9.9.1 ] || fail "auto installed a release that was rolled back by hand"
# With another release tried since, v9.9.2 is as good as new.
on_box sovrel update v9.9.4 --yes
on_box sovrel rollback --yes </dev/null
# What the IT page's switch writes (crates/core-api/src/installer_update.rs).
sql "UPDATE system_config SET value = value || jsonb_build_object('paused', true) WHERE key = 'update.last'" >/dev/null
for run in auto "v9.9.2 --auto"; do
    # shellcheck disable=SC2086 # two words, on purpose
    out=$(on_box sovrel update $run)
    [[ $out == *"turned off on Sovrel's IT page"* ]] || fail "sovrel update $run ignored the switch: $out"
    [ "$(current)" = releases/v9.9.1 ] || fail "sovrel update $run updated with the switch off"
done
out=$(on_box sovrel status)
[[ $out == *"patch, turned off on the IT page"* ]] || fail "status doesn't show the switch: $out"
sql "UPDATE system_config SET value = value || jsonb_build_object('paused', false) WHERE key = 'update.last'" >/dev/null
on_box sovrel update auto
[ "$(current)" = releases/v9.9.2 ] || fail "auto didn't update inside the window: $(current)"
[ "$(record by)" = auto ] || fail "record by: $(record by)"
on_box sovrel update policy off
if on_box systemctl is-enabled sovrel-update.timer; then fail "the timer is still enabled"; fi

step "PostgreSQL 18 to 19 and back, nothing lost"
[ "$(pg_major)" = 18 ] || fail "not on PostgreSQL 18: $(pg_major)"
set_marker pg
on_box sovrel upgrade postgres --check
on_box sovrel upgrade postgres 19 --yes
[ "$(pg_major)" = 19 ] || fail "not on PostgreSQL 19 after the upgrade"
[ "$(marker pg)" = pg ] || fail "the upgrade lost data"
roles_ok "the upgrade"
on_box sovrel status | grep -q 'PostgreSQL 18 kept' || fail "status doesn't show the kept cluster"
on_box systemctl start sovrel-backup.service
on_box sovrel doctor
if on_box sovrel upgrade postgres 19 --yes; then fail "upgraded again with 18 still kept"; fi
set_marker on19
on_box sovrel upgrade postgres --rollback --yes
[ "$(pg_major)" = 18 ] || fail "not back on PostgreSQL 18"
[ "$(marker on19)" = on19 ] || fail "the rollback lost data written on 19"
[ "$(marker pg)" = pg ] || fail "the rollback lost older data"
roles_ok "the rollback"
on_box sovrel upgrade postgres --forget-old --yes
if on_box sh -c 'pg_lsclusters --no-header | grep -q "^19 "'; then fail "PostgreSQL 19 is still there"; fi
on_box systemctl start sovrel-backup.service
on_box sovrel doctor

step "old releases are removed"
releases=$(on_box ls /opt/sovrel/releases | tr '\n' ' ')
[ "$releases" = "v9.9.1 v9.9.2 " ] || fail "releases left: $releases"
on_box sovrel doctor
on_box sovrel status --json

echo "sovrel update ok: $IMAGE"
