#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 Thrainkrilleve
# SPDX-License-Identifier: AGPL-3.0-only

# Round-trip the backup service (the sovrel-backup program in the backup image, built from
# this tree) against a throwaway Postgres 18: refuse to write plaintext, encrypt with age,
# upload only the ciphertext to an S3-compatible store, keep names that are not daily backups,
# then decrypt, create sovrel_app, and restore. A backup taken by the last shell-script release
# (v0.6.8) must restore with the new program too. The age secret and the object-store password
# exist only in this run's work directory.
#
#   scripts/test-backup-roundtrip.sh
#
# Needs Docker. The S3 stand-in is rclone's S3 server (pinned), not a live account, and the
# bucket is read back with rclone's own S3 client, not the program under test.

set -euo pipefail

REPO=$(git rev-parse --show-toplevel)
# Under $HOME, not /tmp: Docker Desktop shares only some host folders, and /home is one.
WORK=$(mktemp -d "${SOVREL_TEST_TMP:-$HOME}/.sovrel-test.XXXXXX")
BACKUPS="$WORK/backups"
S3DATA="$WORK/s3"
NET=sovrel-bktest
PG=sovrel-bktest-pg
S3=sovrel-bktest-s3
FRESH=sovrel-bktest-fresh
IMAGE=sovrel-backup:18.7
# The last release whose backups were taken by backup.sh, pinned as that release pins it.
OLD_IMAGE=ghcr.io/thrainkrilleve/sovrel-backup:v0.6.8@sha256:c8fac27d24e7c8c1a31e02c8c55750a3778068c97eb650874f524f203c0fd94e
RCLONE=rclone/rclone:1.69.0
# Placeholder credentials for the local S3 stand-in. Not a real account.
S3_KEY=examplekey
S3_SECRET=examplesecret
S3_BUCKET=sovrel-test
DB_PASS=backuptestowner
APP_PASS=backuptestapp

step() { printf '\n=== %s\n' "$*"; }
fail() { printf 'FAIL: %s\n' "$*" >&2; exit 1; }

cleanup() {
    local rc=$?
    if [ "$rc" -ne 0 ]; then
        echo "--- postgres log ---" >&2
        docker logs --tail 40 "$PG" >&2 || true
        echo "--- s3 log ---" >&2
        docker logs --tail 40 "$S3" >&2 || true
    fi
    docker rm -f "$PG" "$S3" "$FRESH" >/dev/null 2>&1 || true
    docker network rm "$NET" >/dev/null 2>&1 || true
    if [ "${KEEP:-0}" = 1 ]; then
        echo "KEEP=1: work folder $WORK left in place"
        return
    fi
    docker run --rm -v "$WORK:/w" --entrypoint sh "$IMAGE" -c 'rm -rf /w/backups /w/key.txt /w/bad-recipient /w/s3 /w/log.txt /w/whole.dump /w/damaged.dump' \
        >/dev/null 2>&1 || true
    rm -rf "$WORK"
    # The trap's own commands must not decide the exit code.
    exit "$rc"
}
trap cleanup EXIT

command -v docker >/dev/null || fail "docker is required"
docker info >/dev/null 2>&1 || fail "docker is not running"

docker rm -f "$PG" "$S3" "$FRESH" >/dev/null 2>&1 || true
docker network rm "$NET" >/dev/null 2>&1 || true
mkdir -p "$BACKUPS" "$S3DATA/$S3_BUCKET"
docker network create "$NET" >/dev/null

step "build the backup image"
docker build -t "$IMAGE" -f "$REPO/docker/backup/Dockerfile" "$REPO" >/dev/null

step "Postgres 18 and the S3 stand-in"
docker run -d --name "$PG" --network "$NET" --network-alias postgres \
    -e POSTGRES_USER=sovrel_owner \
    -e POSTGRES_PASSWORD="$DB_PASS" \
    -e POSTGRES_DB=sovrel \
    -e POSTGRES_APP_PASSWORD="$APP_PASS" \
    -v "$REPO/docker/postgres/init-app-role.sh:/docker-entrypoint-initdb.d/10-app-role.sh:ro" \
    postgres:18.7-alpine >/dev/null
docker run -d --name "$S3" --network "$NET" --network-alias s3 \
    -v "$S3DATA:/data" \
    "$RCLONE" \
    serve s3 /data --addr :9000 --auth-key "${S3_KEY},${S3_SECRET}" >/dev/null

# Over TCP: the image's first-start server, which runs the init scripts and then stops, answers
# only on its socket.
ready=0
for _ in $(seq 1 60); do
    if docker exec "$PG" pg_isready -h 127.0.0.1 -U sovrel_owner -d sovrel >/dev/null 2>&1; then
        ready=1
        break
    fi
    sleep 1
done
[ "$ready" = 1 ] || fail "Postgres did not become ready"

sql() {
    docker exec "$PG" psql -v ON_ERROR_STOP=1 -U sovrel_owner -d sovrel -X -A -t -c "$1"
}

sql "CREATE TABLE system_config (
        key text PRIMARY KEY,
        value jsonb NOT NULL,
        updated_at timestamptz NOT NULL DEFAULT now()
     );
     CREATE TABLE backup_probe (id int PRIMARY KEY, note text);
     INSERT INTO backup_probe VALUES (1, 'round-trip');
     GRANT SELECT ON backup_probe TO sovrel_app;" >/dev/null

# $1 and on are extra -e VAR=value arguments, then the sovrel-backup arguments.
run_backup() {
    local -a env_args=()
    while [ "$#" -gt 0 ] && [ "$1" != "--" ]; do
        env_args+=(-e "$1")
        shift
    done
    [ "${1:-}" = "--" ] && shift
    docker run --rm --network "$NET" \
        -e PGHOST=postgres -e PGUSER=sovrel_owner -e PGDATABASE=sovrel -e PGPASSWORD="$DB_PASS" \
        -e POSTGRES_APP_PASSWORD="$APP_PASS" \
        -e BACKUP_HOUR=3 -e BACKUP_KEEP_DAYS=14 \
        "${env_args[@]}" \
        -v "$BACKUPS:/backups" \
        "$IMAGE" "$@"
}

# An S3 client that isn't the program under test: rclone, against the stand-in.
s3_client() {
    docker run --rm --network "$NET" \
        -e RCLONE_S3_PROVIDER=Other \
        -e RCLONE_S3_ENDPOINT=http://s3:9000 \
        -e RCLONE_S3_ACCESS_KEY_ID="$S3_KEY" \
        -e RCLONE_S3_SECRET_ACCESS_KEY="$S3_SECRET" \
        -e RCLONE_S3_FORCE_PATH_STYLE=true \
        -v "$WORK:/work" \
        "$RCLONE" "$@"
}
s3_ls() { s3_client lsf ":s3:$S3_BUCKET"; }
s3_put() { s3_client copyto "$1" ":s3:$S3_BUCKET/$2"; }

status_json() {
    sql "SELECT value::text FROM system_config WHERE key = 'backup.status'"
}

assert_log_clean() {
    if grep -q 'AGE-SECRET-KEY-' "$WORK/log.txt"; then
        fail "the log contains an age secret key"
    fi
    if grep -q "$S3_SECRET" "$WORK/log.txt"; then
        fail "the log contains the object-store secret"
    fi
}

step "the service waits for the tables before a new install's first backup"
sql "CREATE DATABASE fresh" >/dev/null
fresh_sql() {
    docker exec "$PG" psql -v ON_ERROR_STOP=1 -U sovrel_owner -d fresh -X -A -t -c "$1"
}
docker run -d --name "$FRESH" --network "$NET" \
    -e PGHOST=postgres -e PGUSER=sovrel_owner -e PGDATABASE=fresh -e PGPASSWORD="$DB_PASS" \
    -e BACKUP_ALLOW_PLAINTEXT=1 --tmpfs /backups "$IMAGE" >/dev/null
waited=0
for _ in $(seq 1 30); do
    if docker logs "$FRESH" 2>&1 | grep -q "waiting for Sovrel's tables"; then
        waited=1
        break
    fi
    sleep 1
done
[ "$waited" = 1 ] || fail "the service did not wait for the tables"
if docker logs "$FRESH" 2>&1 | grep -q 'starting sovrel-'; then
    fail "the service backed up a database without tables"
fi
fresh_sql "CREATE TABLE system_config (
        key text PRIMARY KEY, value jsonb NOT NULL, updated_at timestamptz NOT NULL DEFAULT now());
    CREATE TABLE _sqlx_migrations (version bigint PRIMARY KEY, installed_on timestamptz NOT NULL DEFAULT now());
    INSERT INTO _sqlx_migrations VALUES (1)" >/dev/null
first=
for _ in $(seq 1 40); do
    first=$(fresh_sql "SELECT value->>'ok' FROM system_config WHERE key = 'backup.status'")
    [ -n "$first" ] && break
    sleep 1
done
[ "$first" = true ] || { docker logs "$FRESH" >&2; fail "the first backup was not recorded"; }
docker rm -f "$FRESH" >/dev/null

step "refuse to write when encryption is not configured"
if run_backup -- now >"$WORK/log.txt" 2>&1; then
    fail "a backup without a recipient succeeded"
fi
assert_log_clean
grep -q 'encryption is not configured' "$WORK/log.txt" || fail "the refusal did not say why"
if find "$BACKUPS" -type f | grep -q .; then
    fail "a dump was written without encryption"
fi
state=$(status_json)
printf '%s\n' "$state" | grep -q '"ok": false' || fail "the failed run was not recorded: $state"

step "refuse a secret key placed in the recipient file, and do not log it"
docker run --rm -v "$WORK:/out" --entrypoint age-keygen "$IMAGE" -o /out/key.txt >/dev/null 2>&1
recipient=$(docker run --rm -v "$WORK:/out" --entrypoint sh "$IMAGE" -c 'sed -n "s/^# public key: //p" /out/key.txt')
case "$recipient" in
    age1*) ;;
    *) fail "age-keygen did not write a public recipient" ;;
esac
# The identity file holds the secret. Copy only that line into a recipient file.
docker run --rm -v "$WORK:/out" --entrypoint sh "$IMAGE" -c \
    'sed -n "/^AGE-SECRET-KEY-/p" /out/key.txt > /out/bad-recipient && chmod 600 /out/bad-recipient'
if docker run --rm --network "$NET" \
    -e PGHOST=postgres -e PGUSER=sovrel_owner -e PGDATABASE=sovrel -e PGPASSWORD="$DB_PASS" \
    -e POSTGRES_APP_PASSWORD="$APP_PASS" \
    -e BACKUP_HOUR=3 -e BACKUP_KEEP_DAYS=14 \
    -e BACKUP_AGE_RECIPIENT_FILE=/run/bad \
    -v "$WORK/bad-recipient:/run/bad:ro" \
    -v "$BACKUPS:/backups" \
    "$IMAGE" now >"$WORK/log.txt" 2>&1; then
    fail "a secret key was accepted as a recipient"
fi
assert_log_clean
grep -q 'secret key' "$WORK/log.txt" || fail "the refusal did not mention a secret key"
if find "$BACKUPS" -type f | grep -q .; then
    fail "a dump was written for a secret-key recipient"
fi

step "plaintext opt-out is not uploaded"
s3_env=(
    BACKUP_S3_ENDPOINT=http://s3:9000
    BACKUP_S3_BUCKET="$S3_BUCKET"
    BACKUP_S3_REGION=us-east-1
    BACKUP_S3_ACCESS_KEY_ID="$S3_KEY"
    BACKUP_S3_SECRET_ACCESS_KEY="$S3_SECRET"
    BACKUP_S3_ALLOW_HTTP=1
    BACKUP_S3_KEEP_DAYS=14
)
if ! run_backup BACKUP_ALLOW_PLAINTEXT=1 "${s3_env[@]}" -- now >"$WORK/log.txt" 2>&1; then
    cat "$WORK/log.txt" >&2
    fail "the plaintext opt-out backup failed"
fi
assert_log_clean
plain=$(find "$BACKUPS" -maxdepth 1 -type f -name 'sovrel-*.dump' ! -name '*.dump.age' -printf '%f\n')
[ -n "$plain" ] || fail "the opt-out did not write a .dump"
printf '%s\n' "$plain" | grep -Eq '^sovrel-[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{6}Z\.dump$' \
    || fail "unexpected plaintext name: $plain"
mode=$(stat -c '%a' "$BACKUPS/$plain")
[ "$mode" = 600 ] || fail "plaintext dump mode is $mode, want 600"
listed=$(s3_ls || true)
if printf '%s\n' "$listed" | grep -q .; then
    fail "a plaintext backup was uploaded: $listed"
fi
state=$(status_json)
printf '%s\n' "$state" | grep -q '"offsite": "failed"' || fail "plaintext upload was not reported as refused: $state"
# Remove it so the encrypted run is the only daily file we restore.
docker run --rm -v "$BACKUPS:/backups" --entrypoint rm "$IMAGE" -f "/backups/$plain"

step "encrypt, upload, and do not leave the plaintext dump"
if ! run_backup BACKUP_AGE_RECIPIENT="$recipient" "${s3_env[@]}" -- now >"$WORK/log.txt" 2>&1; then
    cat "$WORK/log.txt" >&2
    fail "the encrypted backup failed"
fi
assert_log_clean
enc=$(find "$BACKUPS" -maxdepth 1 -type f -name 'sovrel-*.dump.age' -printf '%f\n')
[ -n "$enc" ] || fail "no .dump.age was written"
printf '%s\n' "$enc" | grep -Eq '^sovrel-[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{6}Z\.dump\.age$' \
    || fail "unexpected encrypted name: $enc"
docker run --rm -v "$BACKUPS:/backups" --entrypoint head "$IMAGE" -c 22 "/backups/$enc" \
    | grep -q 'age-encryption.org' || fail "the file is not an age ciphertext"
if docker run --rm -v "$BACKUPS:/backups" --entrypoint pg_restore "$IMAGE" --list "/backups/$enc" >/dev/null 2>&1; then
    fail "the encrypted file is still a readable dump"
fi
if find "$BACKUPS" -maxdepth 1 -type f -name '*.partial' | grep -q .; then
    fail "a partial file was left behind"
fi
if find "$BACKUPS" -maxdepth 1 -type f -name 'sovrel-*.dump' ! -name '*.age' | grep -q .; then
    fail "a plaintext dump was left next to the ciphertext"
fi
listed=$(s3_ls)
printf '%s\n' "$listed" | grep -q "$enc" || fail "the ciphertext was not uploaded: $listed"
state=$(status_json)
printf '%s\n' "$state" | grep -q '"ok": true' || fail "the run was not recorded ok: $state"
printf '%s\n' "$state" | grep -q '"last_ok_encrypted": true' || fail "encryption was not recorded: $state"
printf '%s\n' "$state" | grep -q '"offsite": "ok"' || fail "off-site success was not recorded: $state"

step "one-off names survive prune; old daily names do not"
docker run --rm -v "$BACKUPS:/backups" --entrypoint sh "$IMAGE" -c '
    touch -d @946684800 /backups/sovrel-2000-01-01T000000Z.dump.age
    touch -d @946684800 /backups/sovrel-kept-copy.dump
    touch /backups/sovrel-2026-12-01T000000Z.dump.age
    touch /backups/sovrel-2026-12-02T000000Z.dump.age
'
if ! run_backup BACKUP_AGE_RECIPIENT="$recipient" -- prune >"$WORK/log.txt" 2>&1; then
    cat "$WORK/log.txt" >&2
    fail "prune failed"
fi
[ -f "$BACKUPS/sovrel-kept-copy.dump" ] \
    || fail "prune deleted a non-daily file"
[ ! -f "$BACKUPS/sovrel-2000-01-01T000000Z.dump.age" ] \
    || fail "prune kept a daily backup past the retention floor"
[ -f "$BACKUPS/sovrel-2026-12-01T000000Z.dump.age" ] || fail "prune deleted a backup inside the newest three"

step "remote retention keeps the newest three"
printf 'x' >"$WORK/blob"
s3_put /work/blob sovrel-2000-01-01T000000Z.dump.age >/dev/null
s3_put /work/blob sovrel-2000-01-02T000000Z.dump.age >/dev/null
s3_put /work/blob sovrel-2000-01-03T000000Z.dump.age >/dev/null
s3_put /work/blob sovrel-kept-copy.dump.age >/dev/null
if ! run_backup BACKUP_AGE_RECIPIENT="$recipient" "${s3_env[@]}" BACKUP_S3_KEEP_DAYS=14 -- now \
    >"$WORK/log.txt" 2>&1; then
    cat "$WORK/log.txt" >&2
    fail "the backup that should prune the object store failed"
fi
assert_log_clean
remote=$(s3_ls)
if printf '%s\n' "$remote" | grep -q 'sovrel-2000-01-01T000000Z.dump.age'; then
    fail "remote retention kept the oldest daily object: $remote"
fi
printf '%s\n' "$remote" | grep -q 'sovrel-2000-01-03T000000Z.dump.age' \
    || fail "remote retention deleted an object inside the newest three: $remote"
printf '%s\n' "$remote" | grep -q 'sovrel-kept-copy.dump.age' \
    || fail "remote retention deleted a non-daily object: $remote"

step "fetch the ciphertext back"
# The newest local name is the one just written. Move it aside and download it.
newest=$(find "$BACKUPS" -maxdepth 1 -type f -name 'sovrel-2*.dump.age' -printf '%f\n' | sort | tail -n 1)
[ -n "$newest" ] || fail "could not find the backup to fetch"
docker run --rm -v "$BACKUPS:/backups" --entrypoint mv "$IMAGE" "/backups/$newest" "/backups/$newest.aside"
if ! run_backup BACKUP_AGE_RECIPIENT="$recipient" "${s3_env[@]}" -- fetch "$newest" >"$WORK/log.txt" 2>&1; then
    cat "$WORK/log.txt" >&2
    fail "fetch failed"
fi
docker run --rm -v "$BACKUPS:/backups" --entrypoint cmp "$IMAGE" \
    "/backups/$newest" "/backups/$newest.aside" || fail "the downloaded file differs from the local one"
docker run --rm -v "$BACKUPS:/backups" --entrypoint rm "$IMAGE" -f "/backups/$newest.aside"

step "a restore removes what a newer release added, and a damaged file changes nothing"
# A table with a foreign key to an older one: pg_restore --clean alone can't drop the older table.
sql "CREATE TABLE newer (id int PRIMARY KEY REFERENCES backup_probe(id)); INSERT INTO newer VALUES (1)" >/dev/null
restore_newest() { # <file name in the backup folder>
    docker run --rm --network "$NET" \
        -e PGHOST=postgres -e PGUSER=sovrel_owner -e PGDATABASE=sovrel -e PGPASSWORD="$DB_PASS" \
        -v "$WORK/key.txt:/run/secrets/backup.key:ro" -v "$BACKUPS:/backups" \
        "$IMAGE" restore "/backups/$1" >"$WORK/log.txt" 2>&1
}
# The contents list is at the front and reads fine; the rows after it don't.
sql "CREATE TABLE pad AS SELECT md5(g::text) AS t FROM generate_series(1, 20000) g" >/dev/null
docker exec "$PG" sh -c 'pg_dump -U sovrel_owner -Fc sovrel' >"$WORK/whole.dump"
python3 - "$WORK/whole.dump" "$WORK/damaged.dump" <<'PY'
import sys
b = bytearray(open(sys.argv[1], "rb").read())
at = len(b) * 7 // 10
b[at:at + 64] = b"X" * 64
open(sys.argv[2], "wb").write(b)
PY
docker run --rm -v "$WORK:/w:ro" -v "$BACKUPS:/backups" --entrypoint cp "$IMAGE" /w/damaged.dump /backups/damaged.dump
docker run --rm -v "$BACKUPS:/backups" --entrypoint pg_restore "$IMAGE" --list /backups/damaged.dump >/dev/null \
    || fail "the damaged dump's contents list should still read"
if restore_newest damaged.dump; then fail "a damaged dump was restored"; fi
grep -q 'the database was left as it was' "$WORK/log.txt" || { cat "$WORK/log.txt" >&2; fail "no clear message for a damaged dump"; }
[ "$(sql "SELECT count(*) FROM newer")" = 1 ] || fail "a failed restore changed the database"
[ "$(sql "SELECT count(*) FROM pad")" = 20000 ] || fail "a failed restore lost rows"
docker run --rm -v "$BACKUPS:/backups" --entrypoint rm "$IMAGE" -f /backups/damaged.dump
restore_newest "$newest" || { cat "$WORK/log.txt" >&2; fail "the restore over a newer database failed"; }
[ "$(sql "SELECT count(*) FROM pg_tables WHERE tablename IN ('newer', 'pad')")" = 0 ] || fail "the restore left newer tables"
[ "$(sql "SELECT note FROM backup_probe WHERE id = 1")" = "round-trip" ] || fail "the restore over a newer database lost the row"

step "without sovrel_app, pg_restore fails; restore creates the role and loads the dump"
docker run --rm \
    -v "$BACKUPS:/backups" \
    -v "$WORK/key.txt:/run/secrets/backup.key:ro" \
    --entrypoint age \
    "$IMAGE" -d -i /run/secrets/backup.key -o /backups/.plain.partial "/backups/$newest"
sql "DROP TABLE backup_probe;
     REVOKE ALL ON DATABASE sovrel FROM sovrel_app;
     DROP ROLE sovrel_app;" >/dev/null
if docker run --rm --network "$NET" \
    -e PGHOST=postgres -e PGUSER=sovrel_owner -e PGPASSWORD="$DB_PASS" \
    -v "$BACKUPS:/backups" \
    --entrypoint pg_restore \
    "$IMAGE" --exit-on-error --single-transaction --clean --if-exists -d sovrel /backups/.plain.partial \
    >"$WORK/log.txt" 2>&1; then
    fail "pg_restore succeeded with sovrel_app missing"
fi
grep -q 'sovrel_app' "$WORK/log.txt" || fail "pg_restore failed for a different reason: $(cat "$WORK/log.txt")"
if ! docker run --rm --network "$NET" \
    -e PGHOST=postgres -e PGUSER=sovrel_owner -e PGDATABASE=sovrel -e PGPASSWORD="$DB_PASS" \
    -e POSTGRES_APP_PASSWORD="$APP_PASS" \
    -e BACKUP_AGE_IDENTITY_FILE=/run/secrets/backup.key \
    -v "$WORK/key.txt:/run/secrets/backup.key:ro" \
    -v "$BACKUPS:/backups" \
    --entrypoint /usr/local/bin/restore.sh \
    "$IMAGE" "/backups/$newest" >"$WORK/log.txt" 2>&1; then
    cat "$WORK/log.txt" >&2
    fail "restore failed"
fi
if grep -q 'AGE-SECRET-KEY-' "$WORK/log.txt"; then
    fail "restore logged the age secret"
fi
grep -q 'restore: done' "$WORK/log.txt" || fail "restore did not say it finished"
[ "$(sql "SELECT note FROM backup_probe WHERE id = 1")" = "round-trip" ] || fail "the restored row differs"
[ "$(sql "SELECT has_table_privilege('sovrel_app', 'backup_probe', 'SELECT')")" = t ] \
    || fail "sovrel_app cannot read the restored table"
[ "$(sql "SELECT rolname FROM pg_roles WHERE rolname = 'sovrel_app'")" = sovrel_app ] \
    || fail "sovrel_app was not created"
docker run --rm -v "$BACKUPS:/backups" --entrypoint rm "$IMAGE" -f /backups/.plain.partial
if find "$BACKUPS" -name '.sovrel-restore.partial' | grep -q .; then
    fail "the decrypted dump was left behind"
fi

step "a backup taken by the v0.6.8 shell script restores with the new program"
sql "INSERT INTO backup_probe VALUES (2, 'from v0.6.8')" >/dev/null
if ! docker run --rm --network "$NET" \
    -e PGHOST=postgres -e PGUSER=sovrel_owner -e PGDATABASE=sovrel -e PGPASSWORD="$DB_PASS" \
    -e BACKUP_AGE_RECIPIENT="$recipient" \
    -v "$BACKUPS:/backups" \
    "$OLD_IMAGE" now >"$WORK/log.txt" 2>&1; then
    cat "$WORK/log.txt" >&2
    fail "the v0.6.8 image could not take a backup"
fi
assert_log_clean
old=$(grep -o 'done sovrel-[0-9TZ-]*\.dump\.age' "$WORK/log.txt" | sed 's/^done //' | tail -n 1)
[ -n "$old" ] && [ -f "$BACKUPS/$old" ] || fail "the v0.6.8 backup was not written"
sql "DELETE FROM backup_probe WHERE id = 2" >/dev/null
if ! docker run --rm --network "$NET" \
    -e PGHOST=postgres -e PGUSER=sovrel_owner -e PGDATABASE=sovrel -e PGPASSWORD="$DB_PASS" \
    -e POSTGRES_APP_PASSWORD="$APP_PASS" \
    -v "$WORK/key.txt:/run/secrets/backup.key:ro" \
    -v "$BACKUPS:/backups" \
    "$IMAGE" restore "/backups/$old" >"$WORK/log.txt" 2>&1; then
    cat "$WORK/log.txt" >&2
    fail "the new program could not restore the v0.6.8 backup"
fi
[ "$(sql "SELECT note FROM backup_probe WHERE id = 2")" = "from v0.6.8" ] \
    || fail "the v0.6.8 backup's rows did not come back"

step "list and export"
list=$(run_backup -- list --json)
printf '%s\n' "$list" | grep -q "\"name\":\"$old\"" || fail "list did not show $old: $list"
run_backup -- export "$old" /backups/exported >/dev/null || fail "export failed"
docker run --rm -v "$BACKUPS:/backups" --entrypoint cmp "$IMAGE" \
    "/backups/$old" "/backups/exported/$old" || fail "the export differs from the backup"
if run_backup -- export "$old" /backups/exported >/dev/null 2>&1; then
    fail "export overwrote an existing file"
fi

step "a non-Discord webhook is not called"
if ! run_backup BACKUP_AGE_RECIPIENT="$recipient" \
    OPS_DISCORD_WEBHOOK='http://s3:9000/not-a-webhook' -- now >"$WORK/log.txt" 2>&1; then
    cat "$WORK/log.txt" >&2
    fail "backup failed while rejecting a bad webhook"
fi
grep -q 'not a Discord webhook' "$WORK/log.txt" || fail "a non-Discord URL was not rejected"
assert_log_clean

echo
echo "backup round-trip ok"
