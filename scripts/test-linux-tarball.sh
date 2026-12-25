#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 Thrainkrilleve
# SPDX-License-Identifier: AGPL-3.0-only

# The bare-metal Linux release (docs/design/bare-metal.md, slice 7), tried on the distributions
# it supports. For each one, in a plain container of that distribution: install.sh downloads
# the tarball from a local web server standing in for the GitHub release, checks it against
# SHA256SUMS, unpacks it into /opt/sovrel and links /usr/local/bin/sovrel. Then `sovrel migrate`
# runs against a throwaway Postgres 18, `sovrel serve` starts, and `sovrel --health` must pass.
# install.sh must also refuse a tarball that doesn't match SHA256SUMS, a second install over a
# running one, and hosts without a new enough glibc.
#
#   scripts/test-linux-tarball.sh [dist folder]
#
# The folder holds sovrel-<version>-linux-<arch>.tar.gz for this machine's architecture, built
# by docker/linux/Dockerfile. Without one, the script builds it first. DISTROS overrides the
# distribution images (space separated). Needs Docker and network access (apt for curl).

set -euo pipefail

REPO=$(git rev-parse --show-toplevel)
# Under $HOME, not /tmp: Docker Desktop shares only some host folders, and /home is one.
WORK=$(mktemp -d "${SOVREL_TEST_TMP:-$HOME}/.sovrel-test.XXXXXX")
NET=sovrel-lxtest
PG=sovrel-lxtest-pg
WEB=sovrel-lxtest-web
PG_IMAGE=postgres:18.7-alpine
WEB_IMAGE=busybox:1.37
DISTROS=${DISTROS:-debian:12 debian:13 ubuntu:24.04 ubuntu:26.04}
# Placeholder credentials for the throwaway database. Not a real account.
DB_PASS=lxtestowner
APP_PASS=lxtestapp

step() { printf '\n=== %s\n' "$*"; }
fail() { printf 'FAIL: %s\n' "$*" >&2; exit 1; }

cleanup() {
    local rc=$?
    if [ "$rc" -ne 0 ]; then
        echo "--- postgres log ---" >&2
        docker logs --tail 40 "$PG" >&2 || true
    fi
    docker rm -f "$PG" "$WEB" >/dev/null 2>&1 || true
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

DIST=${1:-}
if [ -z "$DIST" ]; then
    step "building the linux-$ARCH tarball"
    DIST="$WORK/dist"
    docker buildx build -f "$REPO/docker/linux/Dockerfile" --platform "linux/$ARCH" \
        --build-arg "SOVREL_VERSION=v$(sed -n 's/^version = "\(.*\)"$/\1/p' "$REPO/Cargo.toml" | head -n 1)" \
        --output "type=local,dest=$DIST" "$REPO"
fi
TARBALL=$(find "$DIST" -maxdepth 1 -name "sovrel-v*-linux-$ARCH.tar.gz" | head -n 1)
[ -n "$TARBALL" ] || fail "no sovrel-v*-linux-$ARCH.tar.gz in $DIST"
NAME=$(basename "$TARBALL")
VERSION=${NAME#sovrel-}
VERSION=${VERSION%-linux-"$ARCH".tar.gz}
echo "tarball: $NAME ($VERSION)"

step "the tarball's contents"
listing=$(tar -tzvf "$TARBALL")
echo "$listing"
for f in sovrel sovrel-backup age age-keygen LICENSE NOTICE licenses/age-LICENSE manual-step.txt VERSION; do
    echo "$listing" | grep -Eq " sovrel-${VERSION}-linux-${ARCH}/${f}$" || fail "the tarball has no $f"
done
if echo "$listing" | awk '{print $2}' | grep -v '^0/0$' | grep -q .; then
    fail "every entry should be owned by 0/0"
fi

# The release's download folder, and a second one whose tarball doesn't match SHA256SUMS.
mkdir -p "$WORK/www/good" "$WORK/www/bad"
cp "$TARBALL" "$REPO/docker/linux/install.sh" "$WORK/www/good/"
(cd "$WORK/www/good" && sha256sum "$NAME" install.sh > SHA256SUMS)
cp "$WORK/www/good/SHA256SUMS" "$WORK/www/good/install.sh" "$WORK/www/bad/"
cp "$TARBALL" "$WORK/www/bad/$NAME"
printf 'tampered' >> "$WORK/www/bad/$NAME"
chmod -R a+rX "$WORK/www"

step "Postgres 18 and the stand-in for the release downloads"
docker network create "$NET" >/dev/null
docker run -d --name "$PG" --network "$NET" \
    -e POSTGRES_USER=sovrel_owner -e POSTGRES_DB=sovrel \
    -e POSTGRES_PASSWORD="$DB_PASS" -e POSTGRES_APP_PASSWORD="$APP_PASS" \
    -v "$REPO/docker/postgres/init-app-role.sh:/docker-entrypoint-initdb.d/10-app-role.sh:ro" \
    "$PG_IMAGE" >/dev/null
docker run -d --name "$WEB" --network "$NET" -v "$WORK/www:/www:ro" \
    "$WEB_IMAGE" httpd -f -p 8000 -h /www >/dev/null
# Over TCP: the image's first-start server, which runs the init script and then stops, answers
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
docker exec "$PG" psql -U sovrel_owner -d sovrel -tAc "SELECT 1 FROM pg_roles WHERE rolname='sovrel_app'" | grep -q 1 \
    || fail "Postgres didn't come up with the sovrel_app role"

# One database per distribution, so each starts from an empty schema.
n=0
for distro in $DISTROS; do
    n=$((n + 1))
    db="sovrel_lx${n}"
    step "$distro: install, migrate, serve, health"
    docker exec "$PG" psql -v ON_ERROR_STOP=1 -U sovrel_owner -d sovrel -q \
        -c "CREATE DATABASE ${db} OWNER sovrel_owner" \
        -c "GRANT CONNECT ON DATABASE ${db} TO sovrel_app"
    docker run --rm --network "$NET" \
        -e "REL=$VERSION" -e "DB=$db" -e "DB_PASS=$DB_PASS" -e "APP_PASS=$APP_PASS" \
        -e "BAD_FIRST=$([ "$n" = 1 ] && echo 1 || echo 0)" \
        "$distro" sh -euc '
            export DEBIAN_FRONTEND=noninteractive
            apt-get update -qq >/dev/null
            apt-get install -y -qq --no-install-recommends curl ca-certificates >/dev/null
            (. /etc/os-release; echo "host: $PRETTY_NAME, $(getconf GNU_LIBC_VERSION)")

            if [ "$BAD_FIRST" = 1 ]; then
                if curl -fsSL http://sovrel-lxtest-web:8000/bad/install.sh \
                    | SOVREL_RELEASE_URL=http://sovrel-lxtest-web:8000/bad sh -s -- --no-setup 2>bad.txt; then
                    echo "FAIL: install.sh accepted a tarball that does not match SHA256SUMS" >&2; exit 1
                fi
                cat bad.txt
                grep -q "match SHA256SUMS" bad.txt || { echo "FAIL: wrong refusal" >&2; exit 1; }
                [ ! -e /opt/sovrel ] || { echo "FAIL: the refused install left /opt/sovrel" >&2; exit 1; }
                curl -fsSL http://sovrel-lxtest-web:8000/good/install.sh \
                    | SOVREL_RELEASE_URL=http://sovrel-lxtest-web:8000/good sh -s -- --dry-run
                [ ! -e /opt/sovrel ] || { echo "FAIL: --dry-run changed /opt/sovrel" >&2; exit 1; }
            fi

            curl -fsSL http://sovrel-lxtest-web:8000/good/install.sh \
                | SOVREL_RELEASE_URL=http://sovrel-lxtest-web:8000/good sh -s -- --no-setup
            now=$(readlink /opt/sovrel/current)
            [ "$now" = "releases/$REL" ] || { echo "FAIL: /opt/sovrel/current is $now, not releases/$REL" >&2; exit 1; }
            [ "$(sovrel --version)" = "sovrel ${REL#v}" ] || { echo "FAIL: sovrel --version said $(sovrel --version)" >&2; exit 1; }
            /opt/sovrel/current/age --version
            # The loader exits 127 when a library or glibc symbol is missing.
            rc=0; /opt/sovrel/current/sovrel-backup health >/dev/null 2>&1 || rc=$?
            [ "$rc" != 127 ] || { echo "FAIL: sovrel-backup does not load here" >&2; exit 1; }
            if sovrel no-such-command 2>/dev/null; then echo "FAIL: an unknown command started" >&2; exit 1; fi

            # Running it again is harmless; a different release is sovrel update'"'"'s job.
            curl -fsSL http://sovrel-lxtest-web:8000/good/install.sh \
                | SOVREL_RELEASE_URL=http://sovrel-lxtest-web:8000/good sh -s -- --no-setup | grep -q "already installed"
            ln -sfn releases/v0.0.1 /opt/sovrel/current
            if curl -fsSL http://sovrel-lxtest-web:8000/good/install.sh \
                | SOVREL_RELEASE_URL=http://sovrel-lxtest-web:8000/good sh -s -- --no-setup 2>/dev/null; then
                echo "FAIL: install.sh replaced a different install" >&2; exit 1
            fi
            ln -sfn "releases/$REL" /opt/sovrel/current

            DATABASE_MIGRATE_URL="postgres://sovrel_owner:$DB_PASS@sovrel-lxtest-pg:5432/$DB" sovrel migrate

            export DATABASE_URL="postgres://sovrel_app:$APP_PASS@sovrel-lxtest-pg:5432/$DB"
            export VAULT_MASTER_KEYS="1:$(head -c 32 /dev/urandom | od -An -tx1 | tr -d " \n")"
            export EVE_CLIENT_ID=lxtest EVE_CLIENT_SECRET=lxtest
            export PUBLIC_URL=http://localhost:8080 BIND_ADDR=127.0.0.1:8080
            sovrel serve >serve.log 2>&1 &
            pid=$!
            ok=0
            for _ in $(seq 1 60); do
                if sovrel --health; then ok=1; break; fi
                kill -0 "$pid" 2>/dev/null || break
                sleep 1
            done
            if [ "$ok" != 1 ]; then
                echo "FAIL: sovrel --health never passed" >&2
                tail -n 40 serve.log >&2
                exit 1
            fi
            echo "health: ok"
            kill "$pid"
        '
done

step "hosts the release doesn't support are refused before anything is downloaded"
for distro in ubuntu:22.04 alpine:3.22; do
    out=$(docker run --rm -v "$WORK/www/good/install.sh:/install.sh:ro" "$distro" \
        sh /install.sh --dry-run 2>&1 || true)
    echo "$distro: $out"
    case "$out" in
        *glibc*) ;;
        *) fail "$distro: install.sh didn't refuse on glibc" ;;
    esac
done

echo
echo "linux tarball ok: $DISTROS"
