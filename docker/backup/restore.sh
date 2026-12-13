#!/bin/sh
# SPDX-FileCopyrightText: 2026 Thrainkrilleve
# SPDX-License-Identifier: AGPL-3.0-only

# Restores one Sovrel backup into the database named by PGDATABASE.
#
#   restore.sh /backups/sovrel-2026-12-13T030000Z.dump.age
#   restore.sh /backups/sovrel-pg18-before-rollback-2026-12-13T030000Z.dump
#
# An age file is decrypted with the identity at BACKUP_AGE_IDENTITY_FILE
# (default /run/secrets/backup.key). Mount that file for this command only.
# The long-running backup service does not have it. The identity is the age
# secret key, not VAULT_MASTER_KEYS. Both are required after a restore: this
# key reads the file, and the vault key reads the ESI tokens inside it.
#
# On a database that has never run Sovrel's init script, sovrel_app is created
# before pg_restore so the dump's grants succeed. When POSTGRES_APP_PASSWORD
# is set (Compose passes it), a newly created role gets that password. An
# existing role's password is left as it is.
#
# Stop Sovrel first. Other client sessions cause this script to stop, unless
# RESTORE_FORCE=1. The decrypted dump is written next to the source when that
# directory is writable, otherwise under /backups, and removed when the
# restore finishes. It is not left on the small /tmp filesystem.

set -eu
umask 077
# Same policy as backup.sh: only a post-quantum age identity can decrypt.
export AGE_PQC_REQUIRED=YES

if [ "${1:-}" = "" ] || [ "${2:-}" != "" ]; then
    echo "usage: restore.sh <file.dump.age | file.dump>" >&2
    exit 2
fi

src=$1
if [ ! -f "$src" ]; then
    echo "restore: file not found" >&2
    exit 1
fi

db=${PGDATABASE:-}
case "$db" in
    ""|*[!A-Za-z0-9_]*)
        echo "restore: PGDATABASE must be letters, digits, or underscore" >&2
        exit 1
        ;;
esac

if [ -n "${POSTGRES_APP_PASSWORD:-}" ]; then
    case "$POSTGRES_APP_PASSWORD" in
        *[!A-Za-z0-9]*)
            echo "restore: POSTGRES_APP_PASSWORD must be letters and digits" >&2
            exit 1
            ;;
    esac
fi

work=""
cleanup() {
    if [ -n "$work" ]; then
        rm -f "$work"
    fi
}
trap cleanup EXIT

magic=$(head -c 22 "$src" 2>/dev/null || true)
case "$magic" in
    age-encryption.org/*)
        idfile=${BACKUP_AGE_IDENTITY_FILE:-/run/secrets/backup.key}
        if [ ! -r "$idfile" ]; then
            echo "restore: mount the age identity at $idfile (or set BACKUP_AGE_IDENTITY_FILE)." >&2
            echo "restore: that file is the secret key from age-keygen. It is not stored on the server for the daily job, and it is not VAULT_MASTER_KEYS." >&2
            exit 1
        fi
        if ! grep -q 'AGE-SECRET-KEY-' "$idfile"; then
            echo "restore: the identity file has no age secret key. The file was not logged." >&2
            exit 1
        fi
        mode=$(stat -c '%a' "$idfile" 2>/dev/null || true)
        case "$mode" in
            600|400) ;;
            "") ;;
            *)
                echo "restore: the identity file mode is $mode. Prefer 600, and delete the copy from the server when this restore is done." >&2
                ;;
        esac
        dir=$(dirname "$src")
        if touch "$dir/.sovrel-restore-probe" 2>/dev/null; then
            rm -f "$dir/.sovrel-restore-probe"
            work="$dir/.sovrel-restore.partial"
        elif touch /backups/.sovrel-restore-probe 2>/dev/null; then
            rm -f /backups/.sovrel-restore-probe
            work=/backups/.sovrel-restore.partial
        else
            echo "restore: nowhere to write the decrypted dump (the source directory and /backups are not writable)" >&2
            exit 1
        fi
        rm -f "$work"
        if ! age -d -i "$idfile" -o "$work" "$src" 2>/tmp/sovrel-age.err; then
            if grep -q 'AGE-SECRET-KEY-' /tmp/sovrel-age.err; then
                echo "restore: decryption failed (details withheld)" >&2
            else
                detail=$(tr '\n' ' ' </tmp/sovrel-age.err | cut -c 1-200)
                echo "restore: decryption failed: $detail" >&2
            fi
            rm -f /tmp/sovrel-age.err
            exit 1
        fi
        rm -f /tmp/sovrel-age.err
        dump=$work
        ;;
    *)
        echo "restore: this file is not age-encrypted. It is a legacy daily dump or an upgrade dump, and it is readable by anyone who has the file." >&2
        dump=$src
        ;;
esac

if ! pg_restore --list "$dump" >/dev/null; then
    echo "restore: the file is not a pg_dump custom-format dump" >&2
    exit 1
fi

if ! pg_isready -q; then
    echo "restore: the database is not reachable" >&2
    exit 1
fi

busy=$(psql -X -A -t -v ON_ERROR_STOP=1 -c \
    "SELECT count(*) FROM pg_stat_activity
     WHERE datname = current_database()
       AND pid <> pg_backend_pid()
       AND backend_type = 'client backend'
       AND usename IS DISTINCT FROM session_user")
busy=$(printf '%s' "$busy" | tr -d '[:space:]')
if [ "${busy:-0}" != 0 ] && [ "${RESTORE_FORCE:-}" != 1 ]; then
    echo "restore: other clients are connected. Stop Sovrel first (docker compose stop sovrel), or set RESTORE_FORCE=1." >&2
    exit 1
fi

have_role=$(psql -X -A -t -v ON_ERROR_STOP=1 -c "SELECT 1 FROM pg_roles WHERE rolname = 'sovrel_app'")
have_role=$(printf '%s' "$have_role" | tr -d '[:space:]')
if [ "$have_role" != 1 ]; then
    if [ -n "${POSTGRES_APP_PASSWORD:-}" ]; then
        psql -q -X -v ON_ERROR_STOP=1 -v app_pass="$POSTGRES_APP_PASSWORD" <<'SQL'
CREATE ROLE sovrel_app LOGIN PASSWORD :'app_pass';
SQL
        echo "restore: created sovrel_app"
    else
        psql -q -X -v ON_ERROR_STOP=1 -c "CREATE ROLE sovrel_app LOGIN"
        echo "restore: created sovrel_app with no password. Set one before starting Sovrel." >&2
    fi
fi
psql -q -X -v ON_ERROR_STOP=1 -v dbname="$db" <<'SQL'
GRANT CONNECT ON DATABASE :"dbname" TO sovrel_app;
SQL

pg_restore --exit-on-error --single-transaction --clean --if-exists -d "$db" "$dump"
echo "restore: done"
echo "restore: the age identity only decrypted the file. ESI tokens inside still need the same VAULT_MASTER_KEYS that was in use when the dump was taken. Start Sovrel with that key."
