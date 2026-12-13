#!/bin/sh
# SPDX-FileCopyrightText: 2026 Thrainkrilleve
# SPDX-License-Identifier: AGPL-3.0-only

# Daily PostgreSQL backups for Sovrel (the `backup` service in docker-compose.yml).
#
#   backup.sh          run forever: back up at BACKUP_HOUR (UTC) every day, and once at start
#                      if the newest daily backup is more than a day old
#   backup.sh now      one backup now, then exit
#   backup.sh prune    delete old daily backups, then exit (other names are kept)
#   backup.sh fetch <name.dump.age>
#                      download one encrypted backup from the object store into /backups
#   backup.sh health   the Compose healthcheck: fails when encryption is not set up, the
#                      last run failed, or the newest daily backup is over 36 hours old.
#                      A new install with a key and no backup yet counts as healthy.
#
# A failed backup is tried again every hour until one works.
#
# Encryption is age (X25519, ChaCha20-Poly1305), to the public recipient in
# BACKUP_AGE_RECIPIENT or BACKUP_AGE_RECIPIENT_FILE. The secret key stays off the
# server. If neither is set, the job refuses to write a dump, unless
# BACKUP_ALLOW_PLAINTEXT=1 (development only). A plaintext dump is never uploaded.
#
# An optional S3-compatible copy (BACKUP_S3_*) uploads only the encrypted file.
# Upload and remote-retention failures leave the local file in place.
#
# Daily files are named sovrel-YYYY-MM-DDTHHMMSSZ.dump.age (or .dump when the
# plaintext opt-out is on). Prune deletes only those names, and always keeps the
# newest three. Anything else in the folder is kept until someone deletes it, so
# a file placed there by hand is not removed.
#
# The result goes to system_config ('backup.status') for the IT page. Secrets
# (the age identity, S3 secret, webhook URL) are never written to the log.
#
# Connection: PGHOST, PGUSER, PGPASSWORD, PGDATABASE (set by docker-compose.yml).

set -u
umask 077
export HOME=/tmp
export AWS_PAGER=""
# age 1.4 still encrypts to a legacy X25519 recipient unless this is set.
# Backup files are kept for years, so require the post-quantum hybrid recipient
# (age1pq1..., ML-KEM-768 + X25519, ChaCha20-Poly1305).
export AGE_PQC_REQUIRED=YES

DIR=/backups
HOUR=${BACKUP_HOUR:-3}
KEEP=${BACKUP_KEEP_DAYS:-14}
MIN_KEEP=3

RECIPIENT=""
MODE=refuse
MODE_REASON=""
S3_STATE=off
S3_REASON=""
S3_ENDPOINT=""
S3_BUCKET=""
S3_PREFIX=""
S3_REGION=auto
S3_DAYS=0
S3_COUNT=""

log() { echo "$(date -u +%Y-%m-%dT%H:%M:%SZ) backup: $*"; }

# The healthcheck reads this: ok, failed (the last run), or refuse (no usable key).
HEALTH_FILE=/tmp/sovrel-backup.health
health_mark() { printf '%s\n' "$1" >"$HEALTH_FILE" 2>/dev/null || true; }

case "$HOUR" in ''|*[!0-9]*) log "BACKUP_HOUR must be 0-23"; exit 1 ;; esac
case "$KEEP" in ''|*[!0-9]*) log "BACKUP_KEEP_DAYS must be a number of days"; exit 1 ;; esac
if [ "$HOUR" -gt 23 ] || [ "$KEEP" -lt 1 ]; then
    log "BACKUP_HOUR must be 0-23 and BACKUP_KEEP_DAYS at least 1"
    exit 1
fi

# $1 is a daily backup name (encrypted or the legacy plaintext name).
is_daily() {
    printf '%s\n' "$1" | grep -Eq '^sovrel-[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{6}Z\.dump(\.age)?$'
}

# One line, safe to put in a log, a Discord message, and the status row.
one_line() {
    printf '%s' "$1" | tr '\r\n' '  ' | cut -c 1-300
}

# Posts one operations notice. No-op when OPS_DISCORD_WEBHOOK is unset.
# The URL stays in a mode-600 curl config, not in the process arguments or the log.
notify() {
    hook=${OPS_DISCORD_WEBHOOK:-}
    [ -n "$hook" ] || return 0
    case "$hook" in
        https://discord.com/api/webhooks/*|https://discordapp.com/api/webhooks/*|https://canary.discord.com/api/webhooks/*|https://ptb.discord.com/api/webhooks/*)
            ;;
        *)
            log "OPS_DISCORD_WEBHOOK is not a Discord webhook URL; not sending"
            return 0
            ;;
    esac
    case "$hook" in
        *://*@*|*' '*|*'"'*|*\\*)
            log "OPS_DISCORD_WEBHOOK must not contain a username, space, or quote; not sending"
            return 0
            ;;
    esac
    text=$(printf '%s' "$1" | tr '\r' ' ' | cut -c 1-1800)
    esc=$(printf '%s' "$text" | sed 's/\\/\\\\/g; s/"/\\"/g' | awk 'BEGIN{ORS=""} { if (NR>1) printf "\\n"; printf "%s", $0 }')
    cfg=/tmp/sovrel-discord.curl
    printf 'url = "%s"\n' "$hook" >"$cfg"
    chmod 600 "$cfg"
    if ! curl -fsS --max-time 15 -o /dev/null --config "$cfg" \
        -H 'Content-Type: application/json' \
        -X POST \
        --data "{\"content\":\"${esc}\",\"allowed_mentions\":{\"parse\":[]}}" \
        >/dev/null 2>&1; then
        log "could not post the Discord notice"
    fi
    rm -f "$cfg"
}

# Records the outcome for the IT page. $1 ok|failed, $2 file, $3 bytes, $4 reason,
# $5 1|0 encrypted, $6 offsite (ok|failed|off|skipped), $7 offsite reason.
record() {
    health_mark "$1"
    reason=$(one_line "$4")
    off_reason=$(one_line "$7")
    disk=$(df -Pk "$DIR" 2>/dev/null | awk 'NR == 2 { print $2 " " $4 }')
    total_kb=${disk% *}
    free_kb=${disk#* }
    case "$total_kb$free_kb" in ''|*[!0-9]*) total_kb="" free_kb="" ;; esac
    psql -q -X -v ON_ERROR_STOP=1 \
        -v ok="$1" -v file="$2" -v bytes="$3" -v reason="$reason" -v keep="$KEEP" -v hour="$HOUR" \
        -v total_kb="$total_kb" -v free_kb="$free_kb" \
        -v encrypted="$5" -v offsite="$6" -v offsite_reason="$off_reason" <<'SQL' >/dev/null \
        || log "could not record the result in the database"
INSERT INTO system_config (key, value, updated_at)
VALUES ('backup.status', jsonb_build_object(
        'ok', :'ok' = 'ok',
        'at', to_char(NOW() AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS"Z"'),
        'file', :'file',
        'bytes', (:'bytes')::bigint,
        'reason', :'reason',
        'keep_days', (:'keep')::int,
        'hour_utc', (:'hour')::int,
        'disk_total_bytes', NULLIF(:'total_kb', '')::bigint * 1024,
        'disk_free_bytes', NULLIF(:'free_kb', '')::bigint * 1024,
        'encrypted', :'encrypted' = '1',
        'offsite', :'offsite',
        'offsite_reason', :'offsite_reason',
        'last_ok_at', CASE WHEN :'ok' = 'ok'
            THEN to_char(NOW() AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS"Z"') END,
        'last_ok_file', CASE WHEN :'ok' = 'ok' THEN :'file' END,
        'last_ok_bytes', CASE WHEN :'ok' = 'ok' THEN (:'bytes')::bigint END,
        'last_ok_encrypted', CASE WHEN :'ok' = 'ok' THEN (:'encrypted' = '1') END,
        'last_ok_offsite', CASE WHEN :'ok' = 'ok' THEN :'offsite' END),
    NOW())
ON CONFLICT (key) DO UPDATE SET
    value = CASE WHEN EXCLUDED.value->>'ok' = 'true' THEN EXCLUDED.value
        ELSE EXCLUDED.value
            || jsonb_build_object(
                'last_ok_at', system_config.value->'last_ok_at',
                'last_ok_file', system_config.value->'last_ok_file',
                'last_ok_bytes', system_config.value->'last_ok_bytes',
                'last_ok_encrypted', system_config.value->'last_ok_encrypted',
                'last_ok_offsite', system_config.value->'last_ok_offsite') END,
    updated_at = NOW();
SQL
}

fail_run() {
    reason=$(one_line "$1")
    log "$reason"
    record failed "" 0 "$reason" 0 skipped ""
    notify "Sovrel backup failed: $reason"
    return 1
}

# Sets MODE to encrypt, plain, or refuse. A secret key in the recipient slot is
# refused and not logged.
decide_mode() {
    RECIPIENT=""
    MODE=refuse
    MODE_REASON=""
    if [ -n "${BACKUP_AGE_RECIPIENT_FILE:-}" ]; then
        if [ ! -r "$BACKUP_AGE_RECIPIENT_FILE" ]; then
            MODE_REASON="BACKUP_AGE_RECIPIENT_FILE is set but the file cannot be read. No plaintext dump was written."
            return 0
        fi
        if grep -q 'AGE-SECRET-KEY-' "$BACKUP_AGE_RECIPIENT_FILE"; then
            MODE_REASON="BACKUP_AGE_RECIPIENT_FILE contains a secret key. Put only the public recipient (age1...) in it. The file was not logged. No plaintext dump was written."
            return 0
        fi
        RECIPIENT=$(grep -E '^age1[0-9a-z]+$' "$BACKUP_AGE_RECIPIENT_FILE" | head -n 1 || true)
        if [ -z "$RECIPIENT" ]; then
            RECIPIENT=$(sed -n 's/^# public key: \(age1[0-9a-z][0-9a-z]*\)$/\1/p' "$BACKUP_AGE_RECIPIENT_FILE" | head -n 1 || true)
        fi
        if [ -z "$RECIPIENT" ]; then
            MODE_REASON="BACKUP_AGE_RECIPIENT_FILE has no age public recipient (a line age1...). The file was not logged. No plaintext dump was written."
            return 0
        fi
        MODE=encrypt
        return 0
    fi
    if [ -n "${BACKUP_AGE_RECIPIENT:-}" ]; then
        case "$BACKUP_AGE_RECIPIENT" in
            *AGE-SECRET-KEY-*|*' '*)
                MODE_REASON="BACKUP_AGE_RECIPIENT must be the public recipient (age1...), not a secret key. The value was not logged. No plaintext dump was written."
                return 0
                ;;
        esac
        case "$BACKUP_AGE_RECIPIENT" in
            age1[0-9a-z]*)
                RECIPIENT=$BACKUP_AGE_RECIPIENT
                MODE=encrypt
                return 0
                ;;
            *)
                MODE_REASON="BACKUP_AGE_RECIPIENT is not an age public recipient (age1...). The value was not logged. No plaintext dump was written."
                return 0
                ;;
        esac
    fi
    if [ "${BACKUP_ALLOW_PLAINTEXT:-}" = 1 ]; then
        MODE=plain
        return 0
    fi
    MODE_REASON="backup encryption is not configured. Set BACKUP_AGE_RECIPIENT (or BACKUP_AGE_RECIPIENT_FILE) to an age public recipient. BACKUP_ALLOW_PLAINTEXT=1 is the dev-only opt-out. No plaintext dump was written."
}

# Rejects a recipient age itself will not encrypt to, before pg_dump runs.
probe_recipient() {
    if ! command -v age >/dev/null 2>&1; then
        MODE=refuse
        MODE_REASON="age is not installed in the backup image. Rebuild it: docker compose up -d --build backup. No plaintext dump was written."
        return 0
    fi
    err=/tmp/sovrel-age.err
    if ! printf x | age -r "$RECIPIENT" -o /tmp/sovrel-age-probe.age 2>"$err"; then
        if grep -q 'AGE-SECRET-KEY-' "$err"; then
            MODE_REASON="the age recipient was rejected (details withheld). No plaintext dump was written."
        else
            detail=$(tr '\n' ' ' <"$err" | cut -c 1-200)
            MODE_REASON="the age recipient was rejected (${detail}). No plaintext dump was written."
        fi
        rm -f "$err" /tmp/sovrel-age-probe.age
        MODE=refuse
        return 0
    fi
    rm -f "$err" /tmp/sovrel-age-probe.age
}

# Sets S3_STATE to off, ready, or invalid. Invalid still allows a local backup.
s3_prepare() {
    S3_STATE=off
    S3_REASON=""
    S3_ENDPOINT=""
    S3_BUCKET=""
    S3_PREFIX=""
    S3_REGION=${BACKUP_S3_REGION:-auto}
    S3_DAYS=$KEEP
    S3_COUNT=""
    ep=${BACKUP_S3_ENDPOINT:-}
    bucket=${BACKUP_S3_BUCKET:-}
    key=${BACKUP_S3_ACCESS_KEY_ID:-}
    secret=${BACKUP_S3_SECRET_ACCESS_KEY:-}
    n=0
    [ -n "$ep" ] && n=$((n + 1))
    [ -n "$bucket" ] && n=$((n + 1))
    [ -n "$key" ] && n=$((n + 1))
    [ -n "$secret" ] && n=$((n + 1))
    [ "$n" -eq 0 ] && return 0
    if [ "$n" -ne 4 ]; then
        S3_STATE=invalid
        S3_REASON="S3 settings are incomplete (endpoint, bucket, access key id and secret are all required)"
        return 0
    fi
    case "$ep" in
        https://*) ;;
        http://*)
            if [ "${BACKUP_S3_ALLOW_HTTP:-}" != 1 ]; then
                S3_STATE=invalid
                S3_REASON="BACKUP_S3_ENDPOINT must be https (BACKUP_S3_ALLOW_HTTP=1 is only for a local test)"
                return 0
            fi
            ;;
        *)
            S3_STATE=invalid
            S3_REASON="BACKUP_S3_ENDPOINT must be an https URL"
            return 0
            ;;
    esac
    case "$ep" in
        *://*@*)
            S3_STATE=invalid
            S3_REASON="BACKUP_S3_ENDPOINT must not contain a username or password"
            return 0
            ;;
        *\?*|*'#'*)
            S3_STATE=invalid
            S3_REASON="BACKUP_S3_ENDPOINT must not contain a query or fragment"
            return 0
            ;;
    esac
    case "$bucket" in
        *[!a-z0-9.-]*)
            S3_STATE=invalid
            S3_REASON="BACKUP_S3_BUCKET must be a DNS-style name (letters, digits, dots, hyphens)"
            return 0
            ;;
    esac
    blen=${#bucket}
    if [ "$blen" -lt 3 ] || [ "$blen" -gt 63 ]; then
        S3_STATE=invalid
        S3_REASON="BACKUP_S3_BUCKET must be 3 to 63 characters"
        return 0
    fi
    case "$bucket" in
        [a-z0-9]*[a-z0-9]) ;;
        *)
            S3_STATE=invalid
            S3_REASON="BACKUP_S3_BUCKET must start and end with a letter or digit"
            return 0
            ;;
    esac
    prefix=${BACKUP_S3_PREFIX:-}
    case "$prefix" in
        /*|*..*)
            S3_STATE=invalid
            S3_REASON="BACKUP_S3_PREFIX must not start with / or contain .."
            return 0
            ;;
        *[!A-Za-z0-9._/-]*)
            S3_STATE=invalid
            S3_REASON="BACKUP_S3_PREFIX may contain only letters, digits, and . _ / -"
            return 0
            ;;
    esac
    if [ -n "$prefix" ]; then
        case "$prefix" in
            */) ;;
            *) prefix="$prefix/" ;;
        esac
    fi
    [ -n "$S3_REGION" ] || S3_REGION=auto
    case "$S3_REGION" in
        *[!A-Za-z0-9-]*)
            S3_STATE=invalid
            S3_REASON="BACKUP_S3_REGION must be letters, digits, or hyphen"
            return 0
            ;;
    esac
    if [ -n "${BACKUP_S3_KEEP_DAYS:-}" ]; then
        case "$BACKUP_S3_KEEP_DAYS" in
            *[!0-9]*)
                S3_STATE=invalid
                S3_REASON="BACKUP_S3_KEEP_DAYS must be a number of days, or 0 to turn the day limit off"
                return 0
                ;;
        esac
        S3_DAYS=$BACKUP_S3_KEEP_DAYS
    fi
    if [ -n "${BACKUP_S3_KEEP_COUNT:-}" ]; then
        case "$BACKUP_S3_KEEP_COUNT" in
            *[!0-9]*)
                S3_STATE=invalid
                S3_REASON="BACKUP_S3_KEEP_COUNT must be a number"
                return 0
                ;;
        esac
        if [ "$BACKUP_S3_KEEP_COUNT" -lt 3 ]; then
            S3_STATE=invalid
            S3_REASON="BACKUP_S3_KEEP_COUNT must be at least 3 (the newest three always stay)"
            return 0
        fi
        S3_COUNT=$BACKUP_S3_KEEP_COUNT
    fi
    key_one=$(printf '%s' "$key" | tr -d '\n')
    secret_one=$(printf '%s' "$secret" | tr -d '\n')
    if [ "$key_one" != "$key" ] || [ "$secret_one" != "$secret" ] || [ -z "$key" ]; then
        S3_STATE=invalid
        S3_REASON="S3 credentials must be a single line. They were not logged."
        return 0
    fi
    if ! command -v aws >/dev/null 2>&1; then
        S3_STATE=invalid
        S3_REASON="the backup image has no aws command. Rebuild it: docker compose up -d --build backup"
        return 0
    fi
    S3_ENDPOINT=$ep
    S3_BUCKET=$bucket
    S3_PREFIX=$prefix
    S3_STATE=ready
}

aws_env() {
    export AWS_ACCESS_KEY_ID="$BACKUP_S3_ACCESS_KEY_ID"
    export AWS_SECRET_ACCESS_KEY="$BACKUP_S3_SECRET_ACCESS_KEY"
    export AWS_DEFAULT_REGION="$S3_REGION"
    # AWS CLI v2 adds checksum headers R2 rejects unless checksums are on request only.
    export AWS_REQUEST_CHECKSUM_CALCULATION=when_required
    export AWS_RESPONSE_CHECKSUM_VALIDATION=when_required
    mkdir -p /tmp/.aws
    chmod 700 /tmp/.aws
    cat >/tmp/.aws/config <<EOF
[default]
region = ${S3_REGION}
s3 =
    signature_version = s3v4
    addressing_style = path
EOF
    chmod 600 /tmp/.aws/config
}

# Runs aws with the endpoint. Stdout is /tmp/sovrel-aws.out. On failure, stderr
# is left in /tmp/sovrel-aws.err for aws_reason.
aws_run() {
    aws_env
    if aws "$@" --endpoint-url "$S3_ENDPOINT" >/tmp/sovrel-aws.out 2>/tmp/sovrel-aws.err; then
        rm -f /tmp/sovrel-aws.err
        return 0
    fi
    return 1
}

aws_reason() {
    if [ ! -s /tmp/sovrel-aws.err ]; then
        printf '%s' "the object store rejected the request"
        return 0
    fi
    if grep -q -e 'AGE-SECRET-KEY-' -e 'AWS_SECRET_ACCESS_KEY' /tmp/sovrel-aws.err; then
        printf '%s' "the object store rejected the request (details withheld)"
        return 0
    fi
    tr '\n' ' ' </tmp/sovrel-aws.err | cut -c 1-200
}

# Deletes daily backups older than KEEP days, except the newest MIN_KEEP.
# Names that are not daily backups never match is_daily, so they are not deleted.
prune() {
    list=/tmp/sovrel-prune.list
    : >"$list"
    find "$DIR" -maxdepth 1 -type f 2>/dev/null | while read -r path; do
        f=${path##*/}
        if is_daily "$f"; then
            stamp=$(printf '%s\n' "$f" | sed -n 's/^sovrel-\([0-9]\{4\}-[0-9]\{2\}-[0-9]\{2\}T[0-9]\{6\}Z\)\.dump.*/\1/p')
            printf '%s %s\n' "$stamp" "$f"
        fi
    done | sort -r >"$list"
    n=0
    while read -r _stamp f; do
        [ -n "$f" ] || continue
        n=$((n + 1))
        [ "$n" -le "$MIN_KEEP" ] && continue
        if [ -n "$(find "$DIR/$f" -mmin +"$((KEEP * 1440))" 2>/dev/null)" ]; then
            rm -f "$DIR/$f" && log "deleted $f (older than $KEEP days)"
        fi
    done <"$list"
    # Leftovers from a run that was killed mid-dump. Other names in the folder stay.
    find "$DIR" -maxdepth 1 -name '.sovrel-*.partial' -mmin +1440 -exec rm -f {} \;
}

# Deletes remote daily objects past the count or the day limit. The newest three stay.
# Returns non-zero on a list or delete error. Does not touch local files.
remote_prune() {
    if ! aws_run s3 ls "s3://${S3_BUCKET}/${S3_PREFIX}"; then
        return 1
    fi
    list=/tmp/sovrel-remote.list
    awk '{
        name = $4
        for (i = 5; i <= NF; i++) name = name " " $i
        if (name != "") print name
    }' /tmp/sovrel-aws.out | while read -r f; do
        if is_daily "$f"; then
            stamp=$(printf '%s\n' "$f" | sed -n 's/^sovrel-\([0-9]\{4\}-[0-9]\{2\}-[0-9]\{2\}T[0-9]\{6\}Z\)\.dump.*/\1/p')
            printf '%s %s\n' "$stamp" "$f"
        fi
    done | sort -r >"$list"
    now=$(date -u +%s)
    n=0
    while read -r stamp f; do
        [ -n "$f" ] || continue
        n=$((n + 1))
        [ "$n" -le "$MIN_KEEP" ] && continue
        drop=0
        if [ -n "$S3_COUNT" ] && [ "$n" -gt "$S3_COUNT" ]; then
            drop=1
        fi
        if [ "$S3_DAYS" -gt 0 ]; then
            epoch=$(date -u -D '%Y-%m-%dT%H%M%SZ' -d "$stamp" +%s 2>/dev/null || true)
            if [ -n "$epoch" ] && [ $((now - epoch)) -gt $((S3_DAYS * 86400)) ]; then
                drop=1
            fi
        fi
        if [ "$drop" -eq 1 ]; then
            if aws_run s3 rm "s3://${S3_BUCKET}/${S3_PREFIX}${f}"; then
                log "deleted remote $f"
            else
                return 1
            fi
        fi
    done <"$list"
}

take_lock() {
    lock=/tmp/sovrel-backup.lock
    if ! mkdir "$lock" 2>/dev/null; then
        old=$(cat "$lock/pid" 2>/dev/null || true)
        if [ -n "$old" ] && kill -0 "$old" 2>/dev/null; then
            log "another backup is already running"
            return 1
        fi
        rm -rf "$lock"
        mkdir "$lock" 2>/dev/null || {
            log "another backup is already running"
            return 1
        }
    fi
    echo $$ >"$lock/pid"
}

drop_lock() {
    rm -rf /tmp/sovrel-backup.lock
}

backup() {
    take_lock || return 1
    backup_inner
    rc=$?
    drop_lock
    return $rc
}

backup_inner() {
    part=""
    enc=""
    decide_mode
    if [ "$MODE" = encrypt ]; then
        probe_recipient
    fi
    s3_prepare
    if [ "$MODE" = refuse ]; then
        fail_run "$MODE_REASON"
        return 1
    fi
    if [ "$MODE" = plain ]; then
        log "WARNING: writing a plaintext backup because BACKUP_ALLOW_PLAINTEXT=1. Do not use this on a production install."
    fi

    stamp=$(date -u +%Y-%m-%dT%H%M%SZ)
    if [ "$MODE" = encrypt ]; then
        name="sovrel-${stamp}.dump.age"
    else
        name="sovrel-${stamp}.dump"
    fi
    part="$DIR/.sovrel-${stamp}.partial"
    enc="$DIR/.sovrel-${stamp}.age.partial"
    if ! touch "$part" 2>/dev/null; then
        fail_run "can't write to $DIR (check the folder's owner and BACKUP_DIR)"
        return 1
    fi
    log "starting $name"
    if ! pg_dump -Fc -f "$part"; then
        rm -f "$part" "$enc"
        fail_run "pg_dump failed"
        return 1
    fi
    if ! pg_restore --list "$part" >/dev/null; then
        rm -f "$part" "$enc"
        fail_run "the dump could not be read back"
        return 1
    fi

    final="$DIR/$name"
    encrypted=0
    if [ "$MODE" = encrypt ]; then
        if ! age -r "$RECIPIENT" -o "$enc" "$part" 2>/tmp/sovrel-age.err; then
            detail=$(tr '\n' ' ' </tmp/sovrel-age.err | cut -c 1-200)
            rm -f /tmp/sovrel-age.err "$part" "$enc"
            case "$detail" in
                *AGE-SECRET-KEY-*) detail="details withheld" ;;
            esac
            fail_run "age encryption failed (${detail})"
            return 1
        fi
        rm -f /tmp/sovrel-age.err "$part"
        part=""
        magic=$(head -c 22 "$enc" 2>/dev/null || true)
        case "$magic" in
            age-encryption.org/*) ;;
            *)
                rm -f "$enc"
                fail_run "the encrypted file is not an age file"
                return 1
                ;;
        esac
        if ! mv "$enc" "$final"; then
            rm -f "$enc"
            fail_run "could not move the encrypted backup into place"
            return 1
        fi
        enc=""
        encrypted=1
    else
        if ! mv "$part" "$final"; then
            rm -f "$part"
            fail_run "could not move the backup into place"
            return 1
        fi
        part=""
    fi

    bytes=$(wc -c <"$final" | tr -d ' ')
    log "local file $name ($bytes bytes)"
    prune

    offsite=off
    off_reason=""
    if [ "$S3_STATE" = invalid ]; then
        offsite=failed
        off_reason=$S3_REASON
        log "off-site copy not done: $off_reason"
    elif [ "$S3_STATE" = ready ] && [ "$encrypted" != 1 ]; then
        offsite=failed
        off_reason="refusing to upload a plaintext backup"
        log "off-site copy not done: $off_reason"
    elif [ "$S3_STATE" = ready ]; then
        if aws_run s3 cp "$final" "s3://${S3_BUCKET}/${S3_PREFIX}${name}" --only-show-errors; then
            log "off-site copy stored"
            if remote_prune; then
                offsite=ok
            else
                offsite=ok
                off_reason="the copy was stored, but remote retention failed: $(aws_reason)"
                log "off-site retention failed; the local backup was kept"
            fi
        else
            offsite=failed
            off_reason="upload failed: $(aws_reason)"
            log "off-site copy failed; the local backup was kept"
            rm -f /tmp/sovrel-aws.err
        fi
    fi

    record ok "$name" "$bytes" "" "$encrypted" "$offsite" "$off_reason"
    if [ "$offsite" = failed ]; then
        notify "Sovrel backup: local file $name is saved ($bytes bytes) but the off-site copy failed: $off_reason"
    elif [ -n "$off_reason" ]; then
        notify "Sovrel backup: encrypted $name was copied off-site ($bytes bytes), but remote retention failed. Local backups were kept."
    elif [ "$encrypted" != 1 ]; then
        notify "Sovrel backup: wrote plaintext $name ($bytes bytes). BACKUP_ALLOW_PLAINTEXT=1 is set. This is not for a production install."
    elif [ "$offsite" = ok ]; then
        notify "Sovrel backup: wrote encrypted $name ($bytes bytes) and copied it off-site."
    else
        notify "Sovrel backup: wrote encrypted $name ($bytes bytes). Off-site copy is not configured."
    fi
    log "done $name"
}

fetch() {
    name=$1
    case "$name" in
        *[!A-Za-z0-9._-]*)
            log "fetch: the name may contain only letters, digits, and . _ -"
            return 1
            ;;
        *.dump.age) ;;
        *)
            log "fetch only downloads an encrypted backup (a name ending in .dump.age)"
            return 1
            ;;
    esac
    s3_prepare
    if [ "$S3_STATE" != ready ]; then
        log "fetch: object store is not configured${S3_REASON:+ ($S3_REASON)}"
        return 1
    fi
    if [ -e "$DIR/$name" ]; then
        log "fetch: $name is already in the backup folder"
        return 1
    fi
    part="$DIR/.sovrel-fetch.partial"
    rm -f "$part"
    if ! aws_run s3 cp "s3://${S3_BUCKET}/${S3_PREFIX}${name}" "$part" --only-show-errors; then
        rm -f "$part"
        log "fetch failed: $(aws_reason)"
        rm -f /tmp/sovrel-aws.err
        return 1
    fi
    mv "$part" "$DIR/$name"
    log "downloaded $name"
}

# Seconds until the next HOUR:00 UTC (a full day if that's now).
until_next() {
    now=$(date -u +%s)
    wait=$(((HOUR * 3600 - now % 86400 + 86400) % 86400))
    [ "$wait" -eq 0 ] && wait=86400
    echo "$wait"
}

wait_for_db() {
    i=0
    until pg_isready -q; do
        i=$((i + 1))
        [ "$i" -ge 60 ] && {
            log "database not reachable"
            return 1
        }
        sleep 2
    done
}

recent_daily() {
    for f in "$DIR"/sovrel-*.dump "$DIR"/sovrel-*.dump.age; do
        [ -f "$f" ] || continue
        base=$(basename "$f")
        is_daily "$base" || continue
        if [ -n "$(find "$f" -mmin -1440 2>/dev/null)" ]; then
            return 0
        fi
    done
    return 1
}

if [ "${1:-}" = "health" ]; then
    state=$(cat "$HEALTH_FILE" 2>/dev/null || echo ok)
    case "$state" in
        refuse) echo "backup encryption is not set up (BACKUP_AGE_RECIPIENT)"; exit 1 ;;
        failed) echo "the last backup failed: docker compose logs backup"; exit 1 ;;
    esac
    newest=""
    for f in "$DIR"/sovrel-*.dump "$DIR"/sovrel-*.dump.age; do
        [ -f "$f" ] || continue
        is_daily "$(basename "$f")" || continue
        newest=$f
        [ -n "$(find "$f" -mmin -2160 2>/dev/null)" ] && exit 0
    done
    if [ -n "$newest" ]; then
        echo "no backup in the last 36 hours"
        exit 1
    fi
    exit 0
fi

if [ "${1:-}" = "prune" ]; then
    prune
    exit 0
fi

if [ "${1:-}" = "fetch" ]; then
    [ -n "${2:-}" ] || {
        log "usage: backup.sh fetch <name.dump.age>"
        exit 2
    }
    fetch "$2"
    exit $?
fi

if [ "${1:-}" = "now" ]; then
    wait_for_db && backup
    exit $?
fi

decide_mode
s3_prepare
log "daily at $(printf '%02d' "$HOUR"):00 UTC into $DIR, kept $KEEP days; encryption: $MODE; off-site: $S3_STATE"
if [ "$MODE" = refuse ]; then
    log "$MODE_REASON"
    health_mark refuse
else
    health_mark ok
fi
if [ "$S3_STATE" = invalid ]; then
    log "$S3_REASON"
fi
failed=0
if ! recent_daily; then
    if wait_for_db && backup; then failed=0; else failed=1; fi
fi
while :; do
    if [ "$failed" -eq 1 ]; then sleep 3600; else sleep "$(until_next)"; fi
    if wait_for_db && backup; then failed=0; else failed=1; fi
done
