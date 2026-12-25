#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 Thrainkrilleve
# SPDX-License-Identifier: AGPL-3.0-only

# `sovrel setup` (docs/design/bare-metal.md, slice 8), for real, on the distributions it supports.
# Each distribution runs in a container with systemd as PID 1. install.sh fetches the tarball from
# a local web server standing in for the GitHub release and hands over to `sovrel setup`, which
# installs PostgreSQL 18, the HTTPS choice for that run, the users, settings, credentials and
# units; then Sovrel must be healthy, a backup must exist and `sovrel doctor` must pass. A second
# run must repair without asking or changing a secret, a changed address, HTTPS choice or port must
# take everything that depends on it along, and the database must refuse the app role
# anything the schema owner may do.
#
#   scripts/test-linux-setup.sh [dist folder]
#
# The folder holds sovrel-<version>-linux-<arch>.tar.gz for this machine's architecture, built by
# docker/linux/Dockerfile; without one the script builds it. CASES overrides the runs, each
# "<image>=<https>" (none, proxy, caddy or tunnel; tunnel runs without a token, so the connector
# waits). Needs Docker, containers with systemd (--privileged), and network access for apt.

set -euo pipefail

REPO=$(git rev-parse --show-toplevel)
# Under $HOME, not /tmp: Docker Desktop shares only some host folders, and /home is one.
WORK=$(mktemp -d "${SOVREL_TEST_TMP:-$HOME}/.sovrel-test.XXXXXX")
NET=sovrel-setuptest
WEB=sovrel-setuptest-web
WEB_IMAGE=busybox:1.37
CASES=${CASES:-debian:12=caddy debian:13=none ubuntu:24.04=tunnel ubuntu:26.04=proxy}
# Placeholder EVE application for the test. Not a real application.
EVE_ID=setuptest
EVE_SECRET=setuptest-secret

step() { printf '\n=== %s\n' "$*"; }
fail() { printf 'FAIL: %s\n' "$*" >&2; exit 1; }

boxes=()
images=()
cleanup() {
    local rc=$?
    if [ "$rc" -ne 0 ] && [ "${#boxes[@]}" -gt 0 ]; then
        local last=${boxes[-1]}
        echo "--- $last: journal ---" >&2
        docker exec "$last" journalctl --no-pager -n 80 -u sovrel -u sovrel-backup -u caddy \
            -u "postgresql@18-main" >&2 || true
        echo "--- $last: credentials (sizes only) and what systemd passes ---" >&2
        docker exec "$last" sh -c 'systemctl --version | head -n 1; ls -la /etc/sovrel/credentials;
            wc -c /etc/sovrel/credentials/*; systemctl show sovrel -p LoadCredential -p Environment;
            systemd-run --wait --pipe --quiet -p User=sovrel \
                -p LoadCredential=eve-client-secret:/etc/sovrel/credentials/eve-client-secret \
                sh -c "echo CREDENTIALS_DIRECTORY=\$CREDENTIALS_DIRECTORY; ls -la \$CREDENTIALS_DIRECTORY; wc -c \$CREDENTIALS_DIRECTORY/*"' >&2 || true
    fi
    for b in "${boxes[@]}"; do docker rm -f "$b" >/dev/null 2>&1 || true; done
    for i in "${images[@]}"; do docker rmi "$i" >/dev/null 2>&1 || true; done
    docker rm -f "$WEB" >/dev/null 2>&1 || true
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
echo "tarball: $NAME"

mkdir -p "$WORK/www"
cp "$TARBALL" "$REPO/docker/linux/install.sh" "$WORK/www/"
(cd "$WORK/www" && sha256sum "$NAME" install.sh > SHA256SUMS)
chmod -R a+rX "$WORK/www"

docker network create "$NET" >/dev/null
docker run -d --name "$WEB" --network "$NET" -v "$WORK/www:/www:ro" \
    "$WEB_IMAGE" httpd -f -p 8000 -h /www >/dev/null

# Run a command in the box; its output shown, its exit code kept.
on_box() { docker exec -e DEBIAN_FRONTEND=noninteractive "$box" "$@"; }

n=0
for case_ in $CASES; do
    n=$((n + 1))
    image=${case_%%=*}
    https=${case_#*=}
    box="sovrel-setuptest-$n"
    tag="sovrel-setuptest-systemd:$n"
    step "$image, HTTPS $https: a host with systemd"
    docker build -q -t "$tag" - >/dev/null <<EOF
FROM $image
ENV container=docker
# Upgraded first, as a kept-up server is: a libc6 upgrade during the test re-executes systemd,
# which a container's systemd doesn't come back from.
RUN apt-get update -qq && DEBIAN_FRONTEND=noninteractive apt-get upgrade -y -qq >/dev/null \
    && DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends \
        systemd systemd-sysv dbus curl ca-certificates >/dev/null \
    && rm -rf /var/lib/apt/lists/*
STOPSIGNAL SIGRTMIN+3
# A shared root mount, as systemd sets up on a real host: without it, the folder systemd makes
# for a service's credentials stays in a private mount namespace and the service sees nothing.
CMD ["/bin/sh", "-c", "mount --make-rshared / && exec /sbin/init"]
EOF
    images+=("$tag")
    docker run -d --name "$box" --network "$NET" --privileged --cgroupns=private \
        --tmpfs /run --tmpfs /run/lock "$tag" >/dev/null
    boxes+=("$box")
    for _ in $(seq 1 60); do
        state=$(on_box systemctl is-system-running 2>/dev/null || true)
        case "$state" in running|degraded) break ;; esac
        sleep 1
    done
    echo "systemd: $state"

    case "$https" in
        caddy) url=https://sovrel.localhost ;;
        tunnel) url=https://sovrel.example.com ;;
        proxy) url=https://sovrel.example.com ;;
        none) url=http://localhost:8080 ;;
        *) fail "unknown HTTPS choice $https" ;;
    esac

    step "$image: --dry-run changes nothing"
    on_box sh -c "curl -fsSL http://$WEB:8000/install.sh | SOVREL_RELEASE_URL=http://$WEB:8000 sh -s -- --no-setup"
    on_box env EVE_CLIENT_SECRET="$EVE_SECRET" sovrel setup --dry-run \
        --eve-client-id "$EVE_ID" --public-url "$url" --https "$https" </dev/null
    if on_box test -e /etc/sovrel; then fail "--dry-run made /etc/sovrel"; fi

    step "$image: install.sh hands over to sovrel setup"
    on_box sh -c "curl -fsSL http://$WEB:8000/install.sh | EVE_CLIENT_ID=$EVE_ID EVE_CLIENT_SECRET=$EVE_SECRET \
        SOVREL_RELEASE_URL=http://$WEB:8000 sh -s -- --public-url $url --https $https --yes" \
        </dev/null | tee "$WORK/setup-$n.txt"
    grep -q "SAVE THESE NOW" "$WORK/setup-$n.txt" || fail "setup didn't show the keys to save"
    grep -Eq "/sso/setup\?token=[A-Za-z0-9]{43}" "$WORK/setup-$n.txt" || fail "setup didn't show the setup link"
    if grep -q "$EVE_SECRET" "$WORK/setup-$n.txt"; then fail "setup printed the EVE secret"; fi

    step "$image: the install"
    on_box sovrel doctor
    on_box sh -c 'ls /var/lib/sovrel/backups | grep -q "^sovrel-"' || fail "no first backup"
    on_box sh -c 'stat -c "%a %U %G %n" /etc/sovrel/sovrel.env /etc/sovrel/backup.env /etc/sovrel/credentials /etc/sovrel/credentials/*'
    # Nothing secret in the settings Sovrel's user can read.
    if on_box grep -Eq "$EVE_SECRET|VAULT_MASTER_KEYS|SETUP_TOKEN" /etc/sovrel/sovrel.env; then
        fail "sovrel.env holds a secret"
    fi
    if on_box grep -q AGE-SECRET-KEY /etc/sovrel/backup.env; then fail "backup.env holds the backup secret key"; fi
    # The sovrel user is sovrel_app only: no password, and no way to be the schema owner.
    on_box runuser -u sovrel -- psql -X -At "postgresql:///sovrel?host=/run/postgresql&user=sovrel_app" \
        -c "SELECT current_user" | grep -qx sovrel_app || fail "the sovrel user can't sign in as sovrel_app"
    if on_box runuser -u sovrel -- psql -X -At "postgresql:///sovrel?host=/run/postgresql&user=sovrel_owner" \
        -c "SELECT 1" >/dev/null 2>&1; then
        fail "the sovrel user signed in as the schema owner"
    fi
    if on_box runuser -u sovrel -- psql -X -At "postgresql:///sovrel?host=/run/postgresql&user=sovrel_app" \
        -c "CREATE TABLE setuptest (x int)" >/dev/null 2>&1; then
        fail "sovrel_app could create a table"
    fi
    # No TCP for a cluster setup made.
    if on_box sh -c 'command -v ss >/dev/null && ss -ltn | grep -q ":5432 "'; then
        fail "PostgreSQL listens on TCP"
    fi
    case "$https" in
        caddy)
            on_box stat -c "%a %U %G" /run/sovrel/caddy | grep -qx "2750 sovrel caddy" || fail "the Caddy socket folder"
            on_box curl -fsS --resolve sovrel.localhost:443:127.0.0.1 -k https://sovrel.localhost/api/v1/health \
                || fail "Caddy doesn't reach Sovrel"
            ;;
        tunnel)
            on_box stat -c "%a %U %G" /run/sovrel/tunnel | grep -qx "2750 sovrel sovrel-tunnel" || fail "the tunnel socket folder"
            on_box test -x /usr/bin/cloudflared || fail "cloudflared isn't installed"
            ;;
    esac

    step "$image: running it again repairs, asks nothing and keeps the secrets"
    before=$(on_box sh -c 'sha256sum /etc/sovrel/credentials/* /etc/sovrel/sovrel.env /etc/sovrel/backup.env')
    on_box chmod 644 /etc/sovrel/credentials/vault-master-keys
    on_box sovrel setup --yes </dev/null | tee "$WORK/repair-$n.txt"
    if grep -q "SAVE THESE NOW" "$WORK/repair-$n.txt"; then fail "the repair showed new keys"; fi
    after=$(on_box sh -c 'sha256sum /etc/sovrel/credentials/* /etc/sovrel/sovrel.env /etc/sovrel/backup.env')
    [ "$before" = "$after" ] || fail "the repair changed a secret or a setting"
    on_box stat -c "%a" /etc/sovrel/credentials/vault-master-keys | grep -qx 600 || fail "the repair didn't put the mode back"
    on_box sovrel doctor

    step "$image: a restart keeps it up"
    on_box systemctl restart sovrel
    for _ in $(seq 1 60); do
        if on_box sh -c 'curl -fsS http://127.0.0.1:8080/api/v1/health >/dev/null'; then break; fi
        sleep 1
    done
    on_box curl -fsS http://127.0.0.1:8080/api/v1/health >/dev/null || fail "not healthy after a restart"

    step "$image: one changed setting takes the rest along"
    keys=$(on_box sh -c 'sha256sum /etc/sovrel/credentials/*')
    change() { on_box sovrel setup --yes "$@" </dev/null | tee "$WORK/change-$n.txt"; on_box sovrel doctor; }
    setting() { on_box grep -q "^$1" /etc/sovrel/sovrel.env; }
    via_caddy() { on_box curl -fsS --resolve "$1:443:127.0.0.1" -k "https://$1/api/v1/health" >/dev/null; }
    on_box sh -c 'echo "# kept by hand" >> /etc/sovrel/sovrel.env'
    case "$https" in
        caddy)
            change --public-url https://moved.localhost
            grep -q "https://moved.localhost/sso/callback" "$WORK/change-$n.txt" || fail "it didn't say to change the EVE callback"
            via_caddy moved.localhost || fail "Caddy doesn't serve the new address"
            if via_caddy sovrel.localhost 2>/dev/null; then fail "Caddy still serves the old address"; fi
            change --public-url http://localhost:8080
            if on_box test -e /etc/caddy/sites/sovrel.caddy; then fail "Caddy still has Sovrel's site"; fi
            if on_box systemctl is-active --quiet caddy; then fail "Caddy still runs"; fi
            setting "SOVREL_SETUP_HTTPS=none" || fail "the HTTPS choice didn't follow the address"
            ;;
        none)
            before=$(on_box sha256sum /etc/sovrel/sovrel.env)
            if on_box sovrel setup --yes --public-url https://sovrel.localhost </dev/null; then
                fail "a real address without a way to reach it was accepted"
            fi
            [ "$before" = "$(on_box sha256sum /etc/sovrel/sovrel.env)" ] || fail "the refused change changed something"
            change --public-url https://sovrel.localhost --https caddy
            via_caddy sovrel.localhost || fail "Caddy doesn't reach Sovrel"
            ;;
        tunnel)
            change --https proxy --port 8090
            on_box curl -fsS http://127.0.0.1:8090/api/v1/health >/dev/null || fail "not on the new port"
            if on_box test -e /etc/systemd/system/sovrel-cloudflared.service; then fail "the tunnel's connector is still there"; fi
            if setting "TUNNEL_METRICS_URL="; then fail "the tunnel's settings are still there"; fi
            ;;
        proxy)
            change --https tunnel --eve-client-id other --eve-client-secret "$EVE_SECRET-2"
            on_box test -e /etc/systemd/system/sovrel-cloudflared.service || fail "no tunnel connector"
            on_box stat -c "%a %U %G" /run/sovrel/tunnel | grep -qx "2750 sovrel sovrel-tunnel" || fail "the tunnel socket folder"
            setting "EVE_CLIENT_ID=other" || fail "the Client ID wasn't changed"
            on_box grep -qx "$EVE_SECRET-2" /etc/sovrel/credentials/eve-client-secret || fail "the Secret Key wasn't changed"
            if grep -q "$EVE_SECRET" "$WORK/change-$n.txt"; then fail "setup printed the EVE secret"; fi
            on_box sh -c "printf %s '$EVE_SECRET' > /etc/sovrel/credentials/eve-client-secret"
            ;;
    esac
    # Nobody signed in yet, so the link still works; once it was used, setup leaves it out.
    grep -q "/sso/setup?token=" "$WORK/change-$n.txt" || fail "the unused setup link wasn't shown"
    on_box runuser -u postgres -- psql -qd sovrel -c "INSERT INTO system_config (key, value) VALUES ('setup.link_spent', '{}')"
    change
    if grep -q "/sso/setup?token=" "$WORK/change-$n.txt"; then fail "a used setup link was shown again"; fi
    setting "# kept by hand" || fail "a line of the operator's own was lost"
    [ "$keys" = "$(on_box sh -c 'sha256sum /etc/sovrel/credentials/*')" ] || fail "the change touched another secret"

    docker rm -f "$box" >/dev/null
done

echo
echo "sovrel setup ok: $CASES"
