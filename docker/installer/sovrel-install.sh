#!/bin/sh
# SPDX-FileCopyrightText: 2026 Thrainkrilleve
# SPDX-License-Identifier: AGPL-3.0-only

# The Sovrel installer. It runs in the sovrel-installer image, in the folder mounted at /work:
#
#   docker run --rm -it -v "${PWD}:/work" ghcr.io/thrainkrilleve/sovrel-installer:<release> init
#   docker run --rm -it -v "${PWD}:/work" ghcr.io/thrainkrilleve/sovrel-installer:<release> upgrade
#
# init     writes docker-compose.yml, .env and backups/ into an empty folder: random database
#          passwords, the vault key, the backup key pair and the one-time setup link. It shows
#          the secrets to save once. The backup secret key is never written to a file.
# upgrade  writes this release's docker-compose.yml (the old one is kept as .bak), reports
#          every new setting, and asks for the ones that need a value.
#
# The same line works in bash and PowerShell. Files are given to whoever owns the folder, so
# .env is yours, not root's. Without a terminal (no -it), answers come from environment
# variables (-e NAME=value) and the secrets are printed to the output; a question with no
# answer stops the run and says which variable to set.

set -eu
umask 077

SHARE=/opt/sovrel
WORK=/work
COMPOSE_SRC=$SHARE/docker-compose.yml
EXAMPLE=$SHARE/.env.example
VERSION=$(sed -n 's|.*/sovrel:\(v[^@}]*\).*|\1|p' "$COMPOSE_SRC" | head -n 1)
KEYFILE=/tmp/backup-key.txt

say() { printf '%s\n' "$*"; }
die() {
    printf 'sovrel-install: %s\n' "$*" >&2
    rm -f "$KEYFILE"
    exit 1
}
interactive() { [ -t 0 ] && [ -t 1 ]; }

# ask NAME "question" [default] — the value of $NAME when set, else an answer, else the default.
ask() {
    name=$1
    question=$2
    default=${3:-}
    eval "given=\${$name:-}"
    if [ -n "$given" ]; then
        return 0
    fi
    if ! interactive; then
        if [ -n "$default" ]; then
            eval "$name=\$default"
            return 0
        fi
        die "$question: set $name (docker run -e $name=...), or run with -it to answer here."
    fi
    while :; do
        if [ -n "$default" ]; then
            printf '%s [%s]: ' "$question" "$default"
        else
            printf '%s: ' "$question"
        fi
        IFS= read -r answer || die "no answer"
        [ -n "$answer" ] || answer=$default
        if [ -n "$answer" ]; then
            eval "$name=\$answer"
            return 0
        fi
    done
}

# yes_no NAME "question" default(yes|no) — sets NAME to yes or no.
yes_no() {
    name=$1
    question=$2
    default=$3
    eval "given=\${$name:-}"
    case "$given" in
        yes | no) return 0 ;;
        "") ;;
        *) die "$name must be yes or no" ;;
    esac
    if ! interactive; then
        die "$question: set $name=yes or $name=no (docker run -e $name=...), or run with -it."
    fi
    while :; do
        printf '%s (yes/no) [%s]: ' "$question" "$default"
        IFS= read -r answer || die "no answer"
        [ -n "$answer" ] || answer=$default
        case "$answer" in
            y | yes) eval "$name=yes"; return 0 ;;
            n | no) eval "$name=no"; return 0 ;;
        esac
    done
}

random_alnum() { tr -dc 'A-Za-z0-9' </dev/urandom | head -c "$1"; }
random_hex32() { od -An -tx1 -N32 /dev/urandom | tr -d ' \n'; }

# env_get FILE KEY — the value of an uncommented KEY= line (the last one wins, as in Compose).
env_get() { sed -n "s/^$2=//p" "$1" | tail -n 1; }
env_has() { grep -q "^$2=" "$1"; }

# env_set FILE KEY VALUE — replaces KEY's line, or appends one. The value is passed through
# the environment, so no character in it is special.
env_set() {
    VALUE=$3 awk -v key="$2" '
        BEGIN { line = key "=" ENVIRON["VALUE"]; done = 0 }
        $0 ~ "^" key "=" { if (!done) { print line; done = 1 }; next }
        { print }
        END { if (!done) print line }
    ' "$1" >"$1.tmp" && cat "$1.tmp" >"$1" && rm -f "$1.tmp"
}

# The owner of the mounted folder gets every file written there.
OWNER=""
give() {
    [ -n "$OWNER" ] || return 0
    chown "$OWNER" "$@" 2>/dev/null || true
}

check_work() {
    [ -d "$WORK" ] || die "mount a folder at /work: docker run --rm -it -v \"\${PWD}:/work\" ..."
    if ! awk '$2 == "/work" { found = 1 } END { exit !found }' /proc/mounts; then
        die "nothing is mounted at /work, so the files would vanish with the container. Add -v \"\${PWD}:/work\"."
    fi
    probe="$WORK/.sovrel-install-probe"
    : >"$probe" 2>/dev/null || die "can't write to the mounted folder"
    rm -f "$probe"
    OWNER=$(stat -c '%u:%g' "$WORK")
    [ "$OWNER" = "0:0" ] && OWNER=""
    [ -n "$VERSION" ] || die "this installer image has no compose file"
}

refuse_git() {
    [ -e "$WORK/.git" ] || return 0
    die "this folder is a git checkout, and overwriting its docker-compose.yml would make the next git pull fail. Either keep updating it with git (git pull, then docker compose up -d --build), or move to the installer: copy .env into a new, empty folder, add BACKUP_DIR=<this folder>/backups to it so the old backups stay in use, and run upgrade there. Don't mix the two in one folder."
}

# Makes the backup key pair. Sets RECIPIENT; the secret stays in $KEYFILE until shown.
make_backup_key() {
    rm -f "$KEYFILE"
    age-keygen -o "$KEYFILE" 2>/dev/null || die "age-keygen failed"
    RECIPIENT=$(sed -n 's/^# public key: \(age1[0-9a-z]*\)$/\1/p' "$KEYFILE" | head -n 1)
    case "$RECIPIENT" in
        age1pq1*) ;;
        *) die "age-keygen did not make a post-quantum recipient" ;;
    esac
}

# save_screen VAULT_KEY — shows the secrets once. The backup key file is deleted afterwards.
save_screen() {
    vault=$1
    say ""
    say "================================================================================"
    say " SAVE THESE NOW, in a password manager, away from this server."
    say "================================================================================"
    if [ -f "$KEYFILE" ]; then
        say ""
        say " Backup secret key. Only this decrypts your backups. It is not stored here."
        say ""
        sed 's/^/   /' "$KEYFILE"
    fi
    if [ -n "$vault" ]; then
        say ""
        say " Vault key (VAULT_MASTER_KEYS, also in .env). Without it every pilot signs in again."
        say ""
        say "   $vault"
    fi
    say ""
    say "================================================================================"
    if interactive; then
        while :; do
            printf 'Type saved when both are stored: '
            IFS= read -r answer || die "no answer"
            [ "$answer" = saved ] && break
        done
        # Scroll the secrets off a shared screen.
        printf '\033[2J\033[H'
    fi
    rm -f "$KEYFILE"
}

trim_url() { printf '%s' "$1" | sed 's|/*$||'; }

url_host() { printf '%s' "$1" | sed -e 's|^[a-z]*://||' -e 's|[/:].*$||'; }

cmd_init() {
    check_work
    refuse_git
    for f in .env docker-compose.yml; do
        [ -e "$WORK/$f" ] && die "$f already exists here. To move an install to $VERSION, run upgrade instead of init."
    done

    say "Sovrel $VERSION installer. Answers go into .env, which you can edit later."
    say "The EVE application comes from https://developers.eveonline.com (docs: Installation, step 1)."
    say ""
    ask EVE_CLIENT_ID "EVE application Client ID"
    ask EVE_CLIENT_SECRET "EVE application Secret Key"
    ask PUBLIC_URL "Address pilots will use (https://auth.example.com, or http://localhost:8080 to try it)" "http://localhost:8080"
    PUBLIC_URL=$(trim_url "$PUBLIC_URL")
    case "$PUBLIC_URL" in
        http://* | https://*) ;;
        *) die "PUBLIC_URL must start with http:// or https://" ;;
    esac
    host=$(url_host "$PUBLIC_URL")
    case "$host" in
        localhost | 127.0.0.1) default_https=none ;;
        *) default_https=tunnel ;;
    esac
    ask HTTPS "HTTPS: tunnel (Cloudflare Tunnel), caddy (built-in Caddy), proxy (your own), none (this PC only)" "$default_https"
    case "$HTTPS" in
        tunnel | caddy | proxy | none) ;;
        *) die "HTTPS must be tunnel, caddy, proxy or none" ;;
    esac
    if [ "$HTTPS" != none ]; then
        case "$PUBLIC_URL" in
            https://*) ;;
            *) die "with HTTPS=$HTTPS, PUBLIC_URL must start with https://" ;;
        esac
    fi
    if [ "$HTTPS" = tunnel ] && [ -z "${CLOUDFLARE_TUNNEL_TOKEN:-}" ] && interactive; then
        printf 'Cloudflare Tunnel connector token (eyJ..., or leave empty to add it later): '
        IFS= read -r CLOUDFLARE_TUNNEL_TOKEN || CLOUDFLARE_TUNNEL_TOKEN=""
    fi

    # A separate test install next to another one on this computer: its own project name
    # (containers, volumes), port and network ranges, so it can't touch the other install.
    INSTALL_NAME=${INSTALL_NAME:-}
    if [ -n "$INSTALL_NAME" ]; then
        case "$INSTALL_NAME" in
            *[!a-z0-9-]* | -*) die "INSTALL_NAME must be lowercase letters, digits and dashes" ;;
        esac
        [ "$INSTALL_NAME" != sovrel ] || die "INSTALL_NAME must not be sovrel, the name of a normal install"
        INSTALL_PORT=${INSTALL_PORT:-8090}
        case "$INSTALL_PORT" in
            '' | *[!0-9]*) die "INSTALL_PORT must be a number" ;;
        esac
        # Two /24 ranges picked from the name, away from the normal install's 172.31.250-251.
        slot=$(( $(printf '%s' "$INSTALL_NAME" | cksum | cut -d ' ' -f 1) % 50 ))
        edge_net="172.31.$(( 100 + slot * 2 ))"
        internal_net="172.31.$(( 101 + slot * 2 ))"
    fi

    make_backup_key
    vault="1:$(random_hex32)"
    token=$(random_alnum 43)

    env="$WORK/.env"
    cp "$EXAMPLE" "$env"
    env_set "$env" POSTGRES_PASSWORD "$(random_alnum 32)"
    env_set "$env" POSTGRES_APP_PASSWORD "$(random_alnum 32)"
    env_set "$env" VAULT_MASTER_KEYS "$vault"
    env_set "$env" EVE_CLIENT_ID "$EVE_CLIENT_ID"
    env_set "$env" EVE_CLIENT_SECRET "$EVE_CLIENT_SECRET"
    env_set "$env" PUBLIC_URL "$PUBLIC_URL"
    env_set "$env" BACKUP_AGE_RECIPIENT "$RECIPIENT"
    env_set "$env" SOVREL_SETUP_TOKEN "$token"
    if [ -n "$INSTALL_NAME" ]; then
        env_set "$env" COMPOSE_PROJECT_NAME "$INSTALL_NAME"
        env_set "$env" SOVREL_PORT "$INSTALL_PORT"
        env_set "$env" SOVREL_EDGE_NET "$edge_net"
        env_set "$env" SOVREL_INTERNAL_NET "$internal_net"
    fi
    case "$HTTPS" in
        tunnel)
            env_set "$env" CLOUDFLARE_TUNNEL_TOKEN "${CLOUDFLARE_TUNNEL_TOKEN:-}"
            env_set "$env" TRUST_CLOUDFLARE_IPS true
            ;;
        caddy)
            env_set "$env" SOVREL_DOMAIN "$host"
            env_set "$env" COMPOSE_PROFILES caddy
            ;;
    esac
    chmod 600 "$env"
    cp "$COMPOSE_SRC" "$WORK/docker-compose.yml"
    chmod 644 "$WORK/docker-compose.yml"
    mkdir -p "$WORK/backups"
    chmod 700 "$WORK/backups"
    give "$env" "$WORK/docker-compose.yml" "$WORK/backups"

    say ""
    say "Wrote docker-compose.yml, .env and backups/."
    save_screen "$vault"

    say "Next:"
    say ""
    say "  1. Start Sovrel:   docker compose up -d"
    case "$HTTPS" in
        tunnel) say "  2. In Cloudflare, point the tunnel's public hostname at http://sovrel:8080 (docs: Installation, HTTPS)." ;;
        caddy) say "  2. Point DNS for $host at this server and open ports 80 and 443. Caddy gets the certificate." ;;
        proxy) say "  2. Point your proxy at http://127.0.0.1:8080 (docs: Installation, HTTPS)." ;;
        none) say "  2. Nothing to set up: Sovrel answers on this PC only." ;;
    esac
    say "  3. Open this setup link and sign in with your main character. It makes you superadmin,"
    say "     once. It is also in the log (docker compose logs sovrel) until it is used:"
    say ""
    say "     $PUBLIC_URL/sso/setup?token=$token"
    say ""
}

# Settings in the new .env.example that .env does not have. A setting Compose requires
# (${NAME:?...}) with no default needs a value; the rest go in with their defaults.
add_new_settings() {
    env="$WORK/.env"
    added=""
    for key in $(sed -n 's/^\([A-Z][A-Z0-9_]*\)=.*/\1/p' "$EXAMPLE"); do
        env_has "$env" "$key" && continue
        default=$(env_get "$EXAMPLE" "$key")
        if [ -z "$default" ] && grep -q "\${$key:?" "$COMPOSE_SRC"; then
            ask "$key" "New required setting $key (see .env.example in the release)"
            eval "default=\${$key}"
        fi
        if [ -z "$added" ]; then
            printf '\n# Added by the %s installer (upgrade).\n' "$VERSION" >>"$env"
        fi
        VALUE=$default awk -v key="$key" 'BEGIN { print key "=" ENVIRON["VALUE"] }' >>"$env"
        added="$added $key"
        say ""
        say "New setting $key=$(if [ -n "$default" ]; then printf '%s' "$default"; else printf '(empty)'; fi)"
        # The comment lines above it in .env.example say what it is for.
        awk -v key="$key" '
            /^#/ { buf = buf "    " $0 "\n"; next }
            $0 ~ "^" key "=" { printf "%s", buf; exit }
            { buf = "" }
        ' "$EXAMPLE"
    done
    if [ -z "$added" ]; then
        say "No new settings in $VERSION."
    fi
}

cmd_upgrade() {
    check_work
    refuse_git
    env="$WORK/.env"
    [ -f "$env" ] || die "no .env here. Run upgrade in the folder of the install, or init for a new one."
    say "Moving this install to Sovrel $VERSION."

    image=$(env_get "$env" SOVREL_IMAGE)
    if [ -n "$image" ]; then
        say ""
        say ".env sets SOVREL_IMAGE=$image"
        say "That replaces the Sovrel image this release's compose file pins. An old release's"
        say "digest would keep Sovrel on the old version; your own build may be intended."
        yes_no KEEP_SOVREL_IMAGE "Keep SOVREL_IMAGE" no
        if [ "$KEEP_SOVREL_IMAGE" = no ]; then
            sed "s|^SOVREL_IMAGE=|# Turned off by the $VERSION installer: # SOVREL_IMAGE=|" "$env" >"$env.tmp"
            cat "$env.tmp" >"$env"
            rm -f "$env.tmp"
            say "SOVREL_IMAGE is commented out in .env."
        fi
    fi

    if [ -z "$(env_get "$env" BACKUP_AGE_RECIPIENT)" ] && [ -z "$(env_get "$env" BACKUP_AGE_RECIPIENT_FILE)" ] \
        && [ "$(env_get "$env" BACKUP_ALLOW_PLAINTEXT)" != 1 ]; then
        say ""
        say "Backups have no encryption key, so the backup service writes nothing."
        yes_no MAKE_BACKUP_KEY "Make a backup key pair now" yes
        if [ "$MAKE_BACKUP_KEY" = yes ]; then
            make_backup_key
            env_set "$env" BACKUP_AGE_RECIPIENT "$RECIPIENT"
            save_screen ""
        fi
    fi

    add_new_settings

    if [ -f "$WORK/docker-compose.yml" ]; then
        cp "$WORK/docker-compose.yml" "$WORK/docker-compose.yml.bak"
        give "$WORK/docker-compose.yml.bak"
    fi
    cp "$COMPOSE_SRC" "$WORK/docker-compose.yml"
    chmod 644 "$WORK/docker-compose.yml"
    chmod 600 "$env"
    give "$env" "$WORK/docker-compose.yml"

    say ""
    say "Wrote docker-compose.yml for $VERSION (the old one is docker-compose.yml.bak)."
    if [ -f "$WORK/docker-compose.override.yml" ]; then
        say "docker-compose.override.yml is kept. If it builds Sovrel, it needs its own image: line."
    fi
    say ""
    say "Next, in this folder:"
    say ""
    say "  docker compose pull"
    say "  docker compose up -d"
    say ""
    say "Keep using this folder: backups go to ./backups unless BACKUP_DIR says otherwise."
}

case "${1:-help}" in
    init) cmd_init ;;
    upgrade) cmd_upgrade ;;
    *)
        say "Sovrel $VERSION installer."
        say ""
        say "  New install, in an empty folder:"
        say "    docker run --rm -it -v \"\${PWD}:/work\" ghcr.io/thrainkrilleve/sovrel-installer:$VERSION init"
        say "  Move an install to $VERSION, in its folder:"
        say "    docker run --rm -it -v \"\${PWD}:/work\" ghcr.io/thrainkrilleve/sovrel-installer:$VERSION upgrade"
        ;;
esac
