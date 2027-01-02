#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 Thrainkrilleve
# SPDX-License-Identifier: AGPL-3.0-only

# The installer's update, rollback, export, doctor and update policy, end to end, as a pull
# request can run it. It needs real
# signed images, so it makes its own: a local registry, a throwaway cosign key, and eight fake
# releases built from this tree.
#
# Automatic updates run as they do on a server: from the schedule the installer wrote, with the
# command it printed to turn it on, then the newest installer from the registry. On a CI runner
# that is the real systemd timer's service; elsewhere the service's own command runs without
# systemd, so this test never adds a unit to a developer's computer.
#
#   v0.0.1  the install it starts from
#   v0.0.2  a good update
#   v0.0.3  a broken update: its "Sovrel" adds a migration row and a table, then never turns
#           healthy, so the installer must roll back the images and the database
#   v0.0.4  an update whose Sovrel image is not signed: the installer must refuse it before
#           anything changes
#   v0.0.5  a good update whose own restore program always fails, as an older release's can when
#           the database has tables it doesn't know
#   v0.0.7  broken like v0.0.3, for an automatic update
#   v0.1.0  more than a patch release, which the `patch` policy leaves for a person
#   v0.0.6  a good update that adds a table linked to an older one. It is cut off halfway, finished,
#           and rolled back to v0.0.5, which must not run v0.0.5's restore program
#
# The Sovrel image is the published release named in docker-compose.yml: this test is about the
# installer, not the app. The installer runs with --network host so it reaches the registry,
# and with the test-signing feature, which accepts the throwaway key.
#
#   scripts/test-installer-update.sh
#
# Needs Linux, Docker with Compose 2.23.1 or newer, and Python 3.

set -euo pipefail

REPO=$(git rev-parse --show-toplevel)
APP_TAG=$(sed -n 's|.*ghcr\.io/thrainkrilleve/sovrel:\(v[^@}]*\).*|\1|p' "$REPO/docker-compose.yml" | head -n 1)
REG_PORT=5555
REG=localhost:$REG_PORT
COSIGN=ghcr.io/sigstore/cosign/cosign:v3.1.6@sha256:7d08ec40d6f6fd9ced81a498c367ee6d4dd90d73218f58a791f78661bdbef769
# Under $HOME, not /tmp: Docker Desktop shares only some host folders, and /home is one.
WORK=$(mktemp -d "${SOVREL_TEST_TMP:-$HOME}/.sovrel-test.XXXXXX")
INSTALL=$WORK/install
PROJECT=ci-update

# Only a CI runner gets the schedule as systemd units; cleanup removes them.
SYSTEMD=no
if [ "${GITHUB_ACTIONS:-}" = true ]; then SYSTEMD=yes; fi
UNITS=(/etc/systemd/system/sovrel-update.service /etc/systemd/system/sovrel-update.timer)

step() { printf '\n=== %s\n' "$*"; }
fail() { printf 'FAIL: %s\n' "$*" >&2; exit 1; }
compose() { (cd "$INSTALL" && docker compose "$@"); }

remove_schedule() {
    sudo systemctl disable --now sovrel-update.timer >/dev/null 2>&1 || true
    sudo rm -f "${UNITS[@]}"
    sudo systemctl daemon-reload || true
}
cleanup() {
    local rc=$?
    if [ "$rc" -ne 0 ] && [ -f "$INSTALL/docker-compose.yml" ]; then
        compose ps -a >&2 || true
        compose logs --tail 30 >&2 || true
    fi
    if [ -f "$INSTALL/docker-compose.yml" ]; then
        compose down -v >/dev/null 2>&1 || true
    fi
    if [ "$SYSTEMD" = yes ]; then remove_schedule; fi
    docker rm -f sovrel-test-registry sovrel-test-cut >/dev/null 2>&1 || true
    docker run --rm -v "$WORK:/w" --entrypoint sh alpine:3.25 -c 'rm -rf /w/install/backups' >/dev/null 2>&1 || true
    rm -rf "$WORK" "$REPO/docker/installer/release-compose.yml"
    # The trap's own commands must not decide the exit code.
    exit "$rc"
}
trap cleanup EXIT

# The install below is named, so it can't touch a real one, but `down -v` at the end deletes its
# project's volumes: refuse to start if that project is already there.
if [ -n "$(docker ps -aq --filter "label=com.docker.compose.project=$PROJECT")" ]; then
    INSTALL=/nonexistent
    fail "containers of project $PROJECT already exist; remove them first"
fi

installer() {
    local tag=$1
    shift
    docker run --rm --network host ${INSTALLER_NAME:+--name "$INSTALLER_NAME"} \
        -v "$INSTALL:/work" -v /var/run/docker.sock:/var/run/docker.sock -v "$WORK/keys:/keys:ro" \
        -e SOVREL_DIR="$INSTALL" -e SOVREL_TEST_COSIGN_KEY=/keys/cosign.pub -e SOVREL_TEST_REGISTRY="$REG/" \
        -e BACKUP_KEY \
        "sovrel-installer:$tag" "$@"
}

sql() { compose exec -T postgres sh -c "psql -X -U \"\$POSTGRES_USER\" -d \"\$POSTGRES_DB\" -tAc \"$1\""; }

step "local registry and a throwaway signing key"
docker run -d --name sovrel-test-registry -p 127.0.0.1:$REG_PORT:5000 registry:3@sha256:478f5cb50b0be69cec368703677c25cfc92f69b47dc35ad0d79f797f461f00d2 >/dev/null
mkdir -p "$WORK/keys"
# The cosign image runs as a user of its own, so it runs as this one to write and read the keys.
docker run --rm --user "$(id -u):$(id -g)" -v "$WORK/keys:/k" -w /k -e COSIGN_PASSWORD= "$COSIGN" generate-key-pair >/dev/null

push() { # push SOURCE NAME TAG -> prints the pushed digest
    docker tag "$1" "$REG/$2:$3"
    docker push -q "$REG/$2:$3" >/dev/null
    docker buildx imagetools inspect "$REG/$2:$3" --format '{{.Manifest.Digest}}'
}
sign() {
    docker run --rm --network host --user "$(id -u):$(id -g)" -v "$WORK/keys:/k:ro" -e COSIGN_PASSWORD= "$COSIGN" \
        sign --yes --key /k/cosign.key --use-signing-config=false --tlog-upload=false --allow-insecure-registry "$1" >/dev/null
}

step "images"
# The fake releases run a real Sovrel image. On a release PR the compose file already pins a tag
# that is published only after the merge, so fall back to the newest released one.
SRC_TAG=$APP_TAG
if ! docker pull -q "ghcr.io/thrainkrilleve/sovrel:$SRC_TAG" >/dev/null 2>&1; then
    SRC_TAG=$(sed -n 's/^## \[\([0-9][0-9.]*\)\].*/v\1/p' "$REPO/CHANGELOG.md" | grep -vxF "$APP_TAG" | head -n 1)
    [ -n "$SRC_TAG" ] || fail "sovrel:$APP_TAG isn't published and the changelog names no earlier release"
    echo "sovrel:$APP_TAG isn't published yet; the fake releases run sovrel:$SRC_TAG"
    docker pull -q "ghcr.io/thrainkrilleve/sovrel:$SRC_TAG" >/dev/null
fi
# Migrations are their own step (the migrate service runs `core-api migrate`). A published image
# from before that has no such command: it would start the server instead and never exit, and it
# still wants the owner's URL itself. Until a release with the command exists, the fake releases
# use the old way: migrate does nothing and the app gets DATABASE_MIGRATE_URL. The installer's
# handling of the migrate service (run it again, accept it as finished) is tested either way.
probe=$(docker run --rm --entrypoint core-api "ghcr.io/thrainkrilleve/sovrel:$SRC_TAG" migrate 2>&1 || true)
if grep -q "DATABASE_MIGRATE_URL is not set" <<<"$probe"; then
    MIGRATE_STEP=yes
else
    MIGRATE_STEP=no
    echo "sovrel:$SRC_TAG has no migrate command; its fake releases migrate at start, as before"
fi
docker build -q -t sovrel-test-backup -f "$REPO/docker/backup/Dockerfile" "$REPO" >/dev/null
docker build -q -t sovrel-test-cloudflared -f "$REPO/docker/cloudflared/Dockerfile" "$REPO" >/dev/null
# A release whose migration runs and whose app never gets healthy. Its core-api writes a table
# and a migration row, as a real migration would: from `core-api migrate`, or at start when the
# app has the owner's URL (the old way).
docker build -q -t sovrel-test-broken - >/dev/null <<'EOF'
FROM postgres:18.7-alpine
COPY --chmod=755 <<'SH' /usr/local/bin/core-api
#!/bin/sh
probe() {
    psql "$DATABASE_MIGRATE_URL" -c "CREATE TABLE rollback_probe (x int); INSERT INTO _sqlx_migrations (version, description, success, checksum, execution_time) VALUES (999999, 'probe', true, '\x00', 0)"
}
if [ "$1" = migrate ]; then probe; exit $?; fi
if [ -n "$DATABASE_MIGRATE_URL" ]; then probe || exit 1; fi
exec sleep 3600
SH
HEALTHCHECK --interval=2s --timeout=2s --start-period=0s --retries=2 CMD ["false"]
CMD ["core-api"]
EOF
# The same, but healthy: a newer release whose table links to one an older release has. Run twice,
# as when an update is finished after it was cut off, it changes nothing more.
docker build -q -t sovrel-test-newer - >/dev/null <<'EOF'
FROM postgres:18.7-alpine
COPY --chmod=755 <<'SH' /usr/local/bin/core-api
#!/bin/sh
probe() {
    psql "$DATABASE_MIGRATE_URL" -v ON_ERROR_STOP=1 -c "CREATE TABLE IF NOT EXISTS newer_probe (client_id uuid REFERENCES oidc_clients(id)); INSERT INTO _sqlx_migrations (version, description, success, checksum, execution_time) VALUES (999998, 'newer', true, '\x00', 0) ON CONFLICT DO NOTHING"
}
if [ "$1" = migrate ]; then probe; exit $?; fi
if [ -n "$DATABASE_MIGRATE_URL" ]; then probe || exit 1; fi
exec sleep 3600
SH
HEALTHCHECK --interval=2s --timeout=2s --start-period=0s --retries=2 CMD ["true"]
CMD ["core-api"]
EOF
docker build -q -t sovrel-test-old-backup - >/dev/null <<'EOF'
FROM sovrel-test-backup
COPY --chmod=755 <<'SH' /usr/local/bin/restore.sh
#!/bin/sh
echo "the older release's restore program ran" >&2
exit 1
SH
EOF
docker build -q -f "$REPO/docker/installer/tool.Dockerfile" --build-arg INSTALLER_FEATURES=test-signing \
    -t sovrel-test-installer-tool "$REPO" >/dev/null
mkdir -p "$WORK/ctx-backup/usr/bin" "$WORK/ctx-tool"
cid=$(docker create sovrel-test-backup)
docker cp -L "$cid:/usr/bin/age" "$WORK/ctx-backup/usr/bin/age"
docker cp -L "$cid:/usr/bin/age-keygen" "$WORK/ctx-backup/usr/bin/age-keygen"
docker rm "$cid" >/dev/null
cid=$(docker create sovrel-test-installer-tool true)
docker cp "$cid:/sovrel-installer" "$WORK/ctx-tool/sovrel-installer"
docker rm "$cid" >/dev/null

# release VERSION SOVREL_SOURCE SIGN_SOVREL [BACKUP_SOURCE]: pushes the three images under VERSION, signs them,
# writes that release's compose file and builds its installer image.
release() {
    local v=$1 app_src=$2 sign_app=$3 backup_src=${4:-sovrel-test-backup} app backup cf
    app=$(push "$app_src" sovrel "$v")
    backup=$(push "$backup_src" sovrel-backup "$v")
    cf=$(push sovrel-test-cloudflared sovrel-cloudflared "$v")
    [ "$sign_app" = yes ] && sign "$REG/sovrel@$app"
    sign "$REG/sovrel-backup@$backup"
    sign "$REG/sovrel-cloudflared@$cf"
    python3 "$REPO/scripts/release_compose.py" write "$APP_TAG" "$WORK/release.yml" \
        --sovrel "$app" --backup "$backup" --cloudflared "$cf"
    if [ "$MIGRATE_STEP" = no ]; then
        sed -i -e 's|command: \["core-api", "migrate"\]|command: ["true"]|' \
            -e '/DATABASE_URL: postgres:\/\/sovrel_app:/a\      DATABASE_MIGRATE_URL: postgres://sovrel_owner:${POSTGRES_PASSWORD}@postgres:5432/sovrel' \
            "$WORK/release.yml"
        grep -q 'command: \["true"\]' "$WORK/release.yml" || fail "the old-way patch didn't apply"
    fi
    sed -e "s|ghcr.io/thrainkrilleve/|$REG/|g" -e "s|:$APP_TAG@|:$v@|g" \
        "$WORK/release.yml" >"$REPO/docker/installer/release-compose.yml"
    docker buildx build -q --load -t "sovrel-installer:$v" \
        --build-context "backup=$WORK/ctx-backup" --build-context "tool=$WORK/ctx-tool" \
        -f "$REPO/docker/installer/Dockerfile" "$REPO" >/dev/null
}
release v0.0.1 "ghcr.io/thrainkrilleve/sovrel:$SRC_TAG" yes
release v0.0.2 "ghcr.io/thrainkrilleve/sovrel:$SRC_TAG" yes
release v0.0.3 sovrel-test-broken yes
# A different digest from the signed one, so no earlier signature applies to it.
printf 'FROM ghcr.io/thrainkrilleve/sovrel:%s\nLABEL org.sovrel.test=unsigned\n' "$SRC_TAG" |
    docker build -q -t sovrel-test-unsigned - >/dev/null
release v0.0.4 sovrel-test-unsigned no
release v0.1.0 "ghcr.io/thrainkrilleve/sovrel:$SRC_TAG" yes
release v0.0.5 "ghcr.io/thrainkrilleve/sovrel:$SRC_TAG" yes sovrel-test-old-backup
release v0.0.6 sovrel-test-newer yes
release v0.0.7 sovrel-test-broken yes

# newest VERSION [unsigned]: makes VERSION's installer the registry's :latest, as a release does.
# An automatic update starts that image itself, so the test's key and registry are in it.
newest() {
    local digest
    cp "$WORK/keys/cosign.pub" "$WORK/ctx-newest/"
    docker build -q -t sovrel-test-newest "$WORK/ctx-newest" --build-arg "BASE=sovrel-installer:$1" \
        --build-arg "REG=$REG" --label "org.sovrel.test=${2:-signed}" >/dev/null
    digest=$(push sovrel-test-newest sovrel-installer latest)
    [ "${2:-}" = unsigned ] || sign "$REG/sovrel-installer@$digest"
}
mkdir -p "$WORK/ctx-newest"
cat >"$WORK/ctx-newest/Dockerfile" <<'EOF'
ARG BASE
FROM $BASE
ARG REG
COPY --chmod=644 cosign.pub /cosign.pub
ENV SOVREL_TEST_COSIGN_KEY=/cosign.pub SOVREL_TEST_REGISTRY=$REG/ \
    SOVREL_TEST_INSTALLER=$REG/sovrel-installer SOVREL_TEST_NETWORK=host
EOF

step "install v0.0.1 and start it"
mkdir -p "$INSTALL"
docker run --rm -v "$INSTALL:/work" \
    -e EVE_CLIENT_ID=ci-client -e EVE_CLIENT_SECRET=ci-secret -e PUBLIC_URL=http://localhost:8099 \
    -e HTTPS=none -e INSTALL_NAME=$PROJECT -e INSTALL_PORT=8099 \
    sovrel-installer:v0.0.1 init >"$WORK/init.log"
grep -q "^COMPOSE_PROJECT_NAME=$PROJECT$" "$INSTALL/.env" || fail "init did not name the test install"
installer v0.0.1 start
compose ps --format '{{.Service}} {{.State}} {{.Health}}'
[ "$(compose ps -q sovrel | wc -l)" = 1 ] || fail "the test install's project is not $PROJECT"
sql "CREATE TABLE keep_me (x int); INSERT INTO keep_me VALUES (42)"

step "status and backup commands"
installer v0.0.1 status >"$WORK/status.json"
grep -q '"version": "v0.0.1"' "$WORK/status.json" || fail "status does not show v0.0.1"
installer v0.0.1 backup

step "update --check changes nothing"
installer v0.0.2 update --check
grep -q "sovrel:v0.0.1@" "$INSTALL/docker-compose.yml" || fail "--check changed the compose file"

step "automatic updates wait for one update by hand"
installer v0.0.1 update policy patch >/dev/null
installer v0.0.1 update auto | tee "$WORK/auto.log"
grep -q "Waiting for one update by hand" "$WORK/auto.log" || fail "update auto didn't wait for an update by hand"
installer v0.0.1 update policy off >/dev/null

step "a good update"
installer v0.0.2 update --yes
grep -q "sovrel:v0.0.2@" "$INSTALL/docker-compose.yml" || fail "the update did not move to v0.0.2"
grep -q "v0.0.1 -> v0.0.2: updated" "$INSTALL/updates.log" || fail "updates.log has no entry"
[ "$(sql 'SELECT x FROM keep_me')" = 42 ] || fail "data was lost in the update"
[ "$(sql "SELECT value->'last'->>'result' FROM system_config WHERE key = 'update.last'")" = updated ] \
    || fail "the IT page's update record was not written"

step "rollback undoes a finished update"
installer v0.0.2 rollback --check
sql "INSERT INTO keep_me VALUES (43)"
installer v0.0.2 rollback --yes
grep -q "sovrel:v0.0.1@" "$INSTALL/docker-compose.yml" || fail "rollback did not put v0.0.1 back"
grep -q "v0.0.2 -> v0.0.1: undone by rollback" "$INSTALL/updates.log" || fail "updates.log has no rollback entry"
# The update ran no migrations, so the database was kept, with what was written after it.
[ "$(sql 'SELECT count(*) FROM keep_me')" = 2 ] || fail "the rollback lost data although the update changed no schema"
compose ps --format '{{.Service}} {{.State}} {{.Health}}' | tee "$WORK/ps.txt"
grep -q '^sovrel running healthy' "$WORK/ps.txt" || fail "Sovrel is not healthy after the rollback"
if installer v0.0.2 rollback --yes >"$WORK/rollback2.log" 2>&1; then fail "a second rollback ran"; fi
sql "DELETE FROM keep_me WHERE x = 43"
installer v0.0.2 update --yes
grep -q "sovrel:v0.0.2@" "$INSTALL/docker-compose.yml" || fail "the update after the rollback did not move to v0.0.2"

step "a broken update rolls back"
if installer v0.0.3 update --yes; then fail "the broken update reported success"; fi
grep -q "sovrel:v0.0.2@" "$INSTALL/docker-compose.yml" || fail "the compose file was not put back"
grep -q "v0.0.2 -> v0.0.3: rolled back" "$INSTALL/updates.log" || fail "updates.log has no rollback"
[ -z "$(sql "SELECT 1 FROM pg_tables WHERE tablename = 'rollback_probe'")" ] || fail "the database was not put back"
[ -z "$(sql 'SELECT 1 FROM _sqlx_migrations WHERE version = 999999')" ] || fail "the broken migration row is still there"
[ "$(sql 'SELECT x FROM keep_me')" = 42 ] || fail "data from before the update was lost"
compose ps --format '{{.Service}} {{.State}} {{.Health}}' | tee "$WORK/ps.txt"
grep -q '^sovrel running healthy' "$WORK/ps.txt" || fail "Sovrel is not healthy after the rollback"
if ls /dev/shm/sovrel-rollback-* >/dev/null 2>&1; then fail "a rollback key was left behind"; fi

step "an unsigned image is refused before anything changes"
if installer v0.0.4 update --yes >"$WORK/unsigned.log" 2>&1; then fail "an unsigned image was accepted"; fi
grep -q "signature check failed" "$WORK/unsigned.log" || { cat "$WORK/unsigned.log"; fail "no signature error"; }
grep -q "sovrel:v0.0.2@" "$INSTALL/docker-compose.yml" || fail "the refused update changed the compose file"

step "restore"
key=$(grep -oE 'AGE-SECRET-KEY-[0-9A-Z-]+' "$WORK/init.log" | head -n 1)
[ -n "$key" ] || fail "init did not print the backup secret key"
# Restore a backup taken here, not whichever is newest: the daily backup (BACKUP_HOUR, 03:00 UTC)
# can fire during the broken update above, while its migration is in the database, and a
# release without that migration won't start on it.
installer v0.0.2 restore >"$WORK/backups-before.txt"
installer v0.0.2 backup
installer v0.0.2 restore >"$WORK/backups.txt"
name=$(cut -d' ' -f1 "$WORK/backups.txt" | grep -vxF -f <(cut -d' ' -f1 "$WORK/backups-before.txt") | head -n 1) || true
case "$name" in sovrel-*.dump.age) ;; *) cat "$WORK/backups.txt"; fail "restore lists no new encrypted backup" ;; esac
before=$(wc -l <"$WORK/backups.txt")
sql "UPDATE keep_me SET x = 7"

# No key and no terminal: refused before anything runs.
if installer v0.0.2 restore "$name" --yes >"$WORK/nokey.log" 2>&1; then fail "a restore without a key ran"; fi
grep -q "BACKUP_KEY" "$WORK/nokey.log" || { cat "$WORK/nokey.log"; fail "no hint about BACKUP_KEY"; }

# The wrong key: the restore fails, the database is as it was, and Sovrel runs again.
wrong=$(docker run --rm --entrypoint age-keygen sovrel-installer:v0.0.2 2>/dev/null | grep -oE 'AGE-SECRET-KEY-[0-9A-Z-]+')
if BACKUP_KEY=$wrong installer v0.0.2 restore "$name" --yes; then fail "a restore with the wrong key reported success"; fi
[ "$(sql 'SELECT x FROM keep_me')" = 7 ] || fail "a failed restore changed the database"
grep -q "restore of $name failed" "$INSTALL/restores.log" || fail "restores.log has no failed restore"
compose ps --format '{{.Service}} {{.State}} {{.Health}}' | tee "$WORK/ps.txt"
grep -q '^sovrel running healthy' "$WORK/ps.txt" || fail "Sovrel is not running after a failed restore"

# The right key: the data from the backup is back, and a backup of the replaced database exists.
BACKUP_KEY=$key installer v0.0.2 restore "$name" --yes
[ "$(sql 'SELECT x FROM keep_me')" = 42 ] || fail "the restore did not bring the backup's data back"
grep -q "restored $name" "$INSTALL/restores.log" || fail "restores.log has no entry"
compose ps --format '{{.Service}} {{.State}} {{.Health}}' | tee "$WORK/ps.txt"
grep -q '^sovrel running healthy' "$WORK/ps.txt" || fail "Sovrel is not healthy after the restore"
installer v0.0.2 restore >"$WORK/backups-after.txt"
[ "$(wc -l <"$WORK/backups-after.txt")" -ge $((before + 2)) ] || fail "no backup was taken before each restore"
if grep -rqF "$key" "$INSTALL"; then fail "the backup secret key was written to the install folder"; fi
[ -z "$(docker ps -aq --filter "label=com.docker.compose.project=$PROJECT" --filter label=com.docker.compose.oneoff=True)" ] \
    || fail "a restore container was left behind"

step "backup list and export"
installer v0.0.2 backup list >"$WORK/list.txt"
grep -q "^$name " "$WORK/list.txt" || fail "backup list does not show $name"
installer v0.0.2 backup export "$name"
# Backups are root's (mode 600, written by the backup container), so the original is hashed in
# there. The copy belongs to the folder's owner, this user, who must be able to read it.
orig=$(compose exec -T backup sha256sum "/backups/$name" | cut -d' ' -f1)
copy=$(sha256sum "$INSTALL/exports/$name" | cut -d' ' -f1) || fail "the exported copy isn't readable by the folder's owner"
[ -n "$orig" ] && [ "$orig" = "$copy" ] || fail "the exported copy differs from the backup"
if installer v0.0.2 backup export "$name" >"$WORK/export2.log" 2>&1; then fail "an export overwrote an existing file"; fi
if installer v0.0.2 backup export "$name" ../outside >/dev/null 2>&1; then fail "an export outside the folder was accepted"; fi

step "doctor"
# Exit code aside (the runner's network decides the clock check), the local checks must pass.
installer v0.0.2 doctor --json >"$WORK/doctor.json" || true
python3 - "$WORK/doctor.json" <<'PY' || { cat "$WORK/doctor.json"; fail "doctor's checks"; }
import json, sys
checks = json.load(open(sys.argv[1]))["checks"]
def level(name, text=""):
    return [c["level"] for c in checks if c["name"] == name and text in c["text"]]
assert "ok" in level("vault"), "vault"
assert "ok" in level("settings"), "settings"
assert "ok" in level("services"), "services"
assert "ok" in level("images", "signed"), "images"
assert "fail" not in level("backups"), "backups"
PY

step "update policy"
installer v0.0.2 update policy patch --window 03:00-05:00
grep -q "^UPDATE_POLICY=patch$" "$INSTALL/.env" || fail "the policy was not saved"
grep -q "^UPDATE_WINDOW=03:00-05:00$" "$INSTALL/.env" || fail "the window was not saved"
grep -q " update auto$" "$INSTALL/sovrel-update.service" || fail "no schedule was written"
[ "$(sql "SELECT value->>'policy' FROM system_config WHERE key = 'update.last'")" = patch ] \
    || fail "the IT page does not show the policy"
if installer v0.0.2 update policy weekly >/dev/null 2>&1; then fail "an unknown policy was accepted"; fi
installer v0.0.2 update policy off
grep -q "^UPDATE_POLICY=off$" "$INSTALL/.env" || fail "the policy was not turned off"
installer v0.0.2 update auto >"$WORK/auto.log"
grep -q "off" "$WORK/auto.log" || { cat "$WORK/auto.log"; fail "update auto ran with the policy off"; }

step "automatic updates: the schedule as an operator sets it up"
on_version() { grep -q "sovrel:$1@" "$INSTALL/docker-compose.yml" || fail "not on $1: $2"; }
now=$((10#$(date -u +%H)))
away=$(printf '%02d:00-%02d:30' $(((now + 12) % 24)) $(((now + 12) % 24)))
# Two hours, so the steps below can't run out of it.
here=$(printf '%02d:00-%02d:00' "$now" $(((now + 2) % 24)))
newest v0.0.2
# As the docs say to run it: the published image, on Docker's own network.
policy() {
    docker run --rm -v "$INSTALL:/work" -v /var/run/docker.sock:/var/run/docker.sock \
        "$REG/sovrel-installer:latest" update policy "$@"
}
policy patch --window "$away" | tee "$WORK/policy.log"
unit=$INSTALL/sovrel-update.service
# Pinned, so a moved tag can't put something else in the schedule.
grep -qE "^ExecStart=.* $REG/sovrel-installer@sha256:[0-9a-f]{64} update auto$" "$unit" \
    || { cat "$unit"; fail "the schedule isn't pinned to the installer's digest"; }
# The one change for the test: its registry is on this machine's localhost.
sed -i 's/docker run --rm /docker run --rm --network host /' "$unit"
# What is set up stays as it is when the policy changes later, as on a server.
cp "$unit" "$WORK/schedule.service"
if [ "$SYSTEMD" = yes ]; then
    for u in "${UNITS[@]}"; do [ ! -e "$u" ] || fail "$u is already there"; done
    enable=$(grep -o 'sudo cp ".*' "$WORK/policy.log") || fail "no command to turn the schedule on"
    printf 'Running the printed command: %s\n' "$enable"
    eval "$enable"
    systemctl is-enabled sovrel-update.timer
    systemctl is-active sovrel-update.timer
    systemctl show -p NextElapseUSecRealtime --value sovrel-update.timer | grep -q . || fail "the timer has no next run"
    # From here the steps start the service themselves, so the hour turning can't run it twice.
    sudo systemctl stop sovrel-update.timer
fi
# scheduled LOG: one hourly run. Returns its exit code.
scheduled() {
    local rc=0
    if [ "$SYSTEMD" = yes ]; then
        sudo systemctl start sovrel-update.service || rc=$?
        sudo journalctl --sync
        # shellcheck disable=SC2024 # the log is this user's file, on purpose
        sudo journalctl -q -a -o cat -u sovrel-update.service --cursor-file="$WORK/journal-cursor" >"$1"
    else
        sh -c "$(sed -n 's/^ExecStart=//p' "$WORK/schedule.service")" >"$1" 2>&1 || rc=$?
    fi
    cat "$1"
    return "$rc"
}

step "automatic updates: nothing happens outside the window, or with an unsigned installer"
newest v0.0.5
scheduled "$WORK/auto.log" || fail "a run outside the window failed"
grep -q "Outside the update window" "$WORK/auto.log" || fail "the window was ignored"
on_version v0.0.2 "updated outside the window"
policy patch --window "$here" >/dev/null
newest v0.0.5 unsigned
if scheduled "$WORK/auto.log"; then fail "an unsigned installer was accepted"; fi
grep -q "signature check failed" "$WORK/auto.log" || fail "no signature error"
if grep -q "Handing over" "$WORK/auto.log"; then fail "the unsigned installer was started"; fi
on_version v0.0.2 "an unsigned installer changed it"

step "automatic updates: more than a patch release waits for a person"
newest v0.1.0
scheduled "$WORK/auto.log" || fail "a release that waits for a person is not a failure"
grep -q "Not updating to v0.1.0 automatically" "$WORK/auto.log" || fail "the patch policy let v0.1.0 through"
grep -qx v0.1.0 "$INSTALL/.sovrel/auto-notice" || fail "nobody was told about v0.1.0"
on_version v0.0.2 "the patch policy let v0.1.0 through"

step "automatic updates: the IT page's switch stops them"
newest v0.0.5
# What the page's switch writes (crates/core-api/src/installer_update.rs).
sql "UPDATE system_config SET value = value || jsonb_build_object('paused', true) WHERE key = 'update.last'" >/dev/null
scheduled "$WORK/auto.log" || fail "a run with the switch off failed"
grep -q "turned off on Sovrel's IT page" "$WORK/auto.log" || fail "the run ignored the switch"
if grep -q "Looking for a newer release" "$WORK/auto.log"; then fail "it looked for a release with the switch off"; fi
on_version v0.0.2 "updated with the switch off"
# A schedule written by an older installer doesn't know the switch and hands over anyway.
docker run --rm --network host -v "$INSTALL:/work" -v /var/run/docker.sock:/var/run/docker.sock \
    -e "SOVREL_DIR=$INSTALL" "$REG/sovrel-installer:latest" update --auto >"$WORK/auto.log" 2>&1 \
    || { cat "$WORK/auto.log"; fail "update --auto with the switch off failed"; }
grep -q "turned off on Sovrel's IT page" "$WORK/auto.log" || { cat "$WORK/auto.log"; fail "update --auto ignored the switch"; }
on_version v0.0.2 "update --auto ignored the switch"
# When the database can't say, nothing is updated.
compose stop postgres
if scheduled "$WORK/auto.log"; then fail "a run that couldn't read the switch reported success"; fi
grep -q "can't tell whether automatic updates are turned off" "$WORK/auto.log" || fail "no reason for stopping"
on_version v0.0.2 "updated without knowing about the switch"
compose up -d --wait postgres
# Setting the policy on the server turns them on again.
policy patch --window "$here" >/dev/null
[ "$(sql "SELECT value->>'paused' FROM system_config WHERE key = 'update.last'")" = false ] \
    || fail "update policy left the switch off"

step "automatic updates: a good release is installed with nobody there"
files=$(compose exec -T backup sh -c 'ls /backups' | grep -c '\.dump\.age$')
scheduled "$WORK/auto.log" || fail "the automatic update failed"
on_version v0.0.5 "the automatic update did nothing"
compose ps --format '{{.Service}} {{.State}} {{.Health}} {{.Image}}' | tee "$WORK/ps.txt"
grep -q "^sovrel running healthy .*sovrel:v0.0.5" "$WORK/ps.txt" || fail "Sovrel is not healthy on v0.0.5"
[ "$(compose exec -T backup sh -c 'ls /backups' | grep -c '\.dump\.age$')" -gt "$files" ] || fail "no backup was taken first"
[ "$(sql 'SELECT x FROM keep_me')" = 42 ] || fail "data was lost"
grep -q "v0.0.2 -> v0.0.5: updated" "$INSTALL/updates.log" || fail "updates.log has no automatic update"
[ "$(sql "SELECT value->'last'->>'by' FROM system_config WHERE key = 'update.last'")" = auto ] \
    || fail "the IT page doesn't say the update was automatic"
scheduled "$WORK/auto.log" || fail "a run with nothing to do failed"
grep -q "Already on v0.0.5" "$WORK/auto.log" || fail "the run after it doesn't say it's up to date"

step "automatic updates: a release that fails is rolled back, and not tried again"
newest v0.0.7
if scheduled "$WORK/auto.log"; then fail "the broken update reported success"; fi
on_version v0.0.5 "the broken update was not rolled back"
[ -z "$(sql "SELECT 1 FROM pg_tables WHERE tablename = 'rollback_probe'")" ] || fail "the database was not put back"
[ "$(sql 'SELECT x FROM keep_me')" = 42 ] || fail "data was lost"
compose ps --format '{{.Service}} {{.State}} {{.Health}}' | tee "$WORK/ps.txt"
grep -q '^sovrel running healthy' "$WORK/ps.txt" || fail "Sovrel is not healthy after the rollback"
tries=$(grep -c "v0.0.7: rolled back" "$INSTALL/updates.log")
scheduled "$WORK/auto.log" || fail "leaving a failed release alone is not a failure"
grep -q "it failed here and was rolled back" "$WORK/auto.log" || fail "no reason for leaving v0.0.7 alone"
[ "$(grep -c "v0.0.7: rolled back" "$INSTALL/updates.log")" = "$tries" ] || fail "the failed release was tried again"
policy off >/dev/null
if [ "$SYSTEMD" = yes ]; then remove_schedule; fi

step "an update cut off halfway is finished by running it again"
# Starts the update to v0.0.6 and kills it as soon as the files have moved, before Sovrel starts.
cut_off() {
    INSTALLER_NAME=sovrel-test-cut installer v0.0.6 update --yes >"$WORK/cut.log" 2>&1 &
    for _ in $(seq 1 1800); do
        if grep -q "sovrel:v0.0.6@" "$INSTALL/docker-compose.yml"; then break; fi
        sleep 0.1
    done
    docker kill sovrel-test-cut >/dev/null || { cat "$WORK/cut.log"; fail "the update ended before it could be cut off"; }
    wait || true
    grep -q '"result": "started"' "$INSTALL/.sovrel/last-update.json" || fail "the cut-off update left no record"
}
newer_table() { [ "$(sql "SELECT count(*) FROM pg_tables WHERE tablename = 'newer_probe'")" = 1 ]; }
healthy_on() { # VERSION
    compose ps --format '{{.Service}} {{.State}} {{.Health}} {{.Image}}' | tee "$WORK/ps.txt"
    grep -q "^sovrel running healthy .*sovrel:$1" "$WORK/ps.txt" || fail "Sovrel is not healthy on $1"
}
cut_off
installer v0.0.6 update --check >"$WORK/cut-check.log" 2>&1
grep -q "was interrupted" "$WORK/cut-check.log" || { cat "$WORK/cut-check.log"; fail "--check does not say the update was interrupted"; }
installer v0.0.6 update --yes
healthy_on v0.0.6
newer_table || fail "the finished update did not run its migration"
grep -q "v0.0.5 -> v0.0.6: updated" "$INSTALL/updates.log" || fail "updates.log has no finished update"
installer v0.0.6 update --yes 2>&1 | tee "$WORK/again.log"
grep -q "Already on v0.0.6" "$WORK/again.log" || fail "a finished update is not reported as done"

step "rollback after an update that added tables"
sql "INSERT INTO keep_me VALUES (43)"
BACKUP_KEY=$key installer v0.0.6 rollback --yes
healthy_on v0.0.5
if newer_table; then fail "the newer release's table is still there"; fi
[ "$(sql 'SELECT x FROM keep_me')" = 42 ] || fail "the rollback did not restore the backup taken before the update"

step "rollback of an update cut off halfway"
cut_off
BACKUP_KEY=$key installer v0.0.6 rollback --yes
healthy_on v0.0.5
if newer_table; then fail "the cut-off update's table is still there"; fi
[ "$(sql 'SELECT x FROM keep_me')" = 42 ] || fail "undoing the cut-off update lost data"

echo
echo "installer update: all checks passed"
