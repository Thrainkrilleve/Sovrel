#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 Thrainkrilleve
# SPDX-License-Identifier: AGPL-3.0-only

# A full install with the installer image, without a terminal, as a pull request can run it:
# build the backup and installer images here, run `init` in an empty folder, start Postgres
# and the backup service from the compose file it wrote, take a backup, and decrypt it with
# the secret key `init` printed. Then check the healthcheck rules and `upgrade`.
#
#   scripts/test-installer.sh
#
# Needs Docker with Compose 2.23.1 or newer. Sovrel itself is not started: the release image
# for this tree doesn't exist yet, and the installer doesn't change it.

set -euo pipefail

REPO=$(git rev-parse --show-toplevel)
VERSION=$(sed -n 's|.*ghcr\.io/thrainkrilleve/sovrel:\(v[^@}]*\).*|\1|p' "$REPO/docker-compose.yml" | head -n 1)
BACKUP_IMAGE=ghcr.io/thrainkrilleve/sovrel-backup:$VERSION
INSTALLER=sovrel-installer:test
# Under $HOME, not /tmp: Docker Desktop shares only some host folders, and /home is one.
WORK=$(mktemp -d "${SOVREL_TEST_TMP:-$HOME}/.sovrel-test.XXXXXX")
OUT="$WORK/init.log"

step() { printf '\n=== %s\n' "$*"; }
fail() { printf 'FAIL: %s\n' "$*" >&2; exit 1; }

# Its own project name and network ranges, so it can never touch a real install on the same
# Docker (whose project is "sovrel"): `down -v` at the end deletes the project's volumes.
PROJECT=sovrel-installer-test
compose() {
    (cd "$WORK/install" && COMPOSE_PROJECT_NAME=$PROJECT SOVREL_EDGE_NET=172.31.240 \
        SOVREL_INTERNAL_NET=172.31.241 docker compose "$@")
}

cleanup() {
    local rc=$?
    if [ "$rc" -ne 0 ] && [ -d "$WORK/install" ]; then
        compose logs --tail 40 >&2 || true
    fi
    if [ -f "$WORK/install/docker-compose.yml" ]; then
        compose down -v >/dev/null 2>&1 || true
    fi
    # Files the backup service wrote belong to root.
    docker run --rm -v "$WORK:/w" --entrypoint sh "$BACKUP_IMAGE" -c 'rm -rf /w/install/backups' \
        >/dev/null 2>&1 || true
    rm -rf "$WORK" "$REPO/docker/installer/release-compose.yml"
    # The trap's own commands must not decide the exit code.
    exit "$rc"
}
trap cleanup EXIT

if [ -n "$(docker ps -aq --filter "label=com.docker.compose.project=$PROJECT")" ]; then
    WORK=/nonexistent
    fail "containers of project $PROJECT already exist; remove them first"
fi

command -v docker >/dev/null || fail "docker is required"
docker compose version

step "compose files"
python3 "$REPO/scripts/compose_inline.py"
python3 "$REPO/scripts/release_compose.py" check "$VERSION"
python3 "$REPO/scripts/release_compose.py" write "$VERSION" "$REPO/docker/installer/release-compose.yml" --local

step "build the backup and installer images"
docker build -q -t "$BACKUP_IMAGE" -f "$REPO/docker/backup/Dockerfile" "$REPO" >/dev/null
docker build -q -t sovrel-installer-tool:test -f "$REPO/docker/installer/tool.Dockerfile" "$REPO" >/dev/null
# The release passes the backup image and the installer program as docker-image://…; here
# they are the files the installer takes from them, copied out of the images just built.
mkdir -p "$WORK/backup-ctx/usr/bin" "$WORK/tool-ctx"
cid=$(docker create "$BACKUP_IMAGE")
docker cp -L "$cid:/usr/bin/age" "$WORK/backup-ctx/usr/bin/age"
docker cp -L "$cid:/usr/bin/age-keygen" "$WORK/backup-ctx/usr/bin/age-keygen"
docker rm "$cid" >/dev/null
cid=$(docker create sovrel-installer-tool:test true)
docker cp "$cid:/sovrel-installer" "$WORK/tool-ctx/sovrel-installer"
docker rm "$cid" >/dev/null
docker buildx build -q --load -t "$INSTALLER" --build-context "backup=$WORK/backup-ctx" \
    --build-context "tool=$WORK/tool-ctx" -f "$REPO/docker/installer/Dockerfile" "$REPO" >/dev/null

step "init refuses a run with nothing mounted"
if docker run --rm "$INSTALLER" init >/dev/null 2>&1; then fail "init ran without /work"; fi

step "init, no terminal"
mkdir -p "$WORK/install"
docker run --rm -v "$WORK/install:/work" \
    -e EVE_CLIENT_ID=ci-client -e EVE_CLIENT_SECRET=ci-secret \
    -e PUBLIC_URL=http://localhost:8080 -e HTTPS=none \
    "$INSTALLER" init >"$OUT"
sed 's/AGE-SECRET-KEY-PQ-1.*/AGE-SECRET-KEY-PQ-1<hidden>/' "$OUT"
for f in .env docker-compose.yml backups; do
    [ -e "$WORK/install/$f" ] || fail "init did not write $f"
done
[ "$(stat -c '%u' "$WORK/install/.env")" = "$(id -u)" ] || fail ".env is not owned by the folder's owner"
[ "$(stat -c '%a' "$WORK/install/.env")" = 600 ] || fail ".env is not mode 600"
cat "$WORK/install/.env" >/dev/null || fail "the folder's owner can't read .env"
# .env carries a comment that names the key's prefix, so look for the key itself.
secret=$(grep -o 'AGE-SECRET-KEY-PQ-1[0-9A-Z]*' "$OUT" | head -n 1)
[ "${#secret}" -gt 40 ] || fail "init did not print the backup secret key"
if grep -rqF "$secret" "$WORK/install"; then fail "the backup secret key was written to a file"; fi
if grep -rEq 'AGE-SECRET-KEY-PQ-1[0-9A-Z]{20}' "$WORK/install"; then fail "a backup secret key is in a file"; fi
grep -q '^BACKUP_AGE_RECIPIENT=age1pq1' "$WORK/install/.env" || fail "no backup recipient in .env"
grep -Eq '^POSTGRES_PASSWORD=[A-Za-z0-9]{32}$' "$WORK/install/.env" || fail "bad database password"
grep -Eq '^VAULT_MASTER_KEYS=1:[0-9a-f]{64}$' "$WORK/install/.env" || fail "bad vault key"
grep -Eq '^SOVREL_SETUP_TOKEN=[A-Za-z0-9]{43}$' "$WORK/install/.env" || fail "bad setup token"
grep -q '/sso/setup?token=' "$OUT" || fail "init did not show the setup link"
grep '^ *AGE-SECRET-KEY-PQ-1' "$OUT" | tr -d ' ' >"$WORK/key.txt"
[ -s "$WORK/key.txt" ] || fail "init did not print the backup secret key"

step "init refuses an existing install"
if docker run --rm -v "$WORK/install:/work" -e EVE_CLIENT_ID=x -e EVE_CLIENT_SECRET=y "$INSTALLER" init >/dev/null 2>&1; then
    fail "init overwrote an install"
fi

step "Postgres and backups from the written compose file"
compose up -d --wait postgres backup
compose exec -T postgres psql -U sovrel_owner -d sovrel -tAc \
    "SELECT 1 FROM pg_roles WHERE rolname = 'sovrel_app'" | grep -q 1 || fail "the inline role script did not run"
compose exec -T backup sh /usr/local/bin/backup.sh health || fail "a new install with a key is not healthy"
compose exec -T backup backup.sh now
dump=$(find "$WORK/install/backups" -name 'sovrel-*.dump.age' | head -n 1)
[ -n "$dump" ] || fail "no encrypted backup was written"

step "decrypt with the key init printed"
docker run --rm -v "$WORK:/w" --entrypoint sh "$BACKUP_IMAGE" -c \
    "age -d -i /w/key.txt -o /tmp/db.dump '/w/install/backups/$(basename "$dump")' && pg_restore --list /tmp/db.dump >/dev/null" \
    || fail "the backup did not decrypt with the printed key"
compose exec -T backup sh /usr/local/bin/backup.sh health || fail "healthy after a good backup"

step "healthcheck: no key is unhealthy"
if compose run --rm --no-deps -e BACKUP_AGE_RECIPIENT= --entrypoint sh backup -c \
    '/bin/sh /usr/local/bin/backup.sh now >/dev/null 2>&1; /bin/sh /usr/local/bin/backup.sh health'; then
    fail "a backup service without a key reports healthy"
fi

step "upgrade, no terminal"
docker run --rm -v "$WORK/install:/work" "$INSTALLER" upgrade
[ -f "$WORK/install/docker-compose.yml.bak" ] || fail "upgrade kept no copy of the old compose file"
mkdir "$WORK/install/.git"
if docker run --rm -v "$WORK/install:/work" "$INSTALLER" upgrade >/dev/null 2>&1; then
    fail "upgrade ran in a git checkout"
fi
rmdir "$WORK/install/.git"
echo 'SOVREL_IMAGE=example/sovrel:mine' >>"$WORK/install/.env"
if docker run --rm -v "$WORK/install:/work" "$INSTALLER" upgrade >/dev/null 2>&1; then
    fail "upgrade decided about SOVREL_IMAGE without being asked"
fi
docker run --rm -v "$WORK/install:/work" -e KEEP_SOVREL_IMAGE=yes "$INSTALLER" upgrade >/dev/null
grep -q '^SOVREL_IMAGE=example/sovrel:mine$' "$WORK/install/.env" || fail "KEEP_SOVREL_IMAGE=yes did not keep it"

echo
echo "installer: all checks passed"
