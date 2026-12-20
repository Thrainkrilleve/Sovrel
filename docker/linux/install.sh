#!/bin/sh
# SPDX-FileCopyrightText: 2026 Thrainkrilleve
# SPDX-License-Identifier: AGPL-3.0-only

# Installs Sovrel on Linux without Docker (docs/design/bare-metal.md). Published with each
# release, so the one line is:
#
#   curl -fsSL https://github.com/Thrainkrilleve/Sovrel/releases/latest/download/install.sh | sudo sh
#
# It checks this machine, downloads the release for it, checks SHA256SUMS (and its Sigstore
# signature when cosign is installed), checks the tarball against it, unpacks it into
# /opt/sovrel/releases/<version>, and links /opt/sovrel/current and /usr/local/bin/sovrel. Then
# it hands over to `sovrel setup` when the release has it.
#
# It never replaces a running install: once /opt/sovrel/current exists, updates are
# `sovrel update`'s job (backup, migrate, switch, health, rollback).
#
# Options (or the variable in brackets):
#   --version vX.Y.Z    a given release instead of the latest   (SOVREL_VERSION)
#   --dry-run           check and download, change nothing      (SOVREL_DRY_RUN=1)
#   --no-setup          stop after unpacking
#   anything else       goes to `sovrel setup`, with what follows it (sovrel setup --help);
#                       `--` sends the rest there too
# SOVREL_REQUIRE_SIGNATURE=1 refuses to go on without cosign. SOVREL_RELEASE_URL replaces the
# download address (a test server); the signature can't match there, so it's for tests only.

set -eu
umask 022

REPO=Thrainkrilleve/Sovrel
PREFIX=${SOVREL_PREFIX:-/opt/sovrel}
BIN_LINK=${SOVREL_BIN_LINK:-/usr/local/bin/sovrel}
IDENTITY='^https://github\.com/Thrainkrilleve/Sovrel/\.github/workflows/release\.yml@refs/(heads/main|tags/v[0-9][^/]*)$'
ISSUER=https://token.actions.githubusercontent.com
MIN_GLIBC=2.36

say() { printf 'sovrel-install: %s\n' "$*"; }
die() {
    printf 'sovrel-install: %s\n' "$*" >&2
    exit 1
}

version=${SOVREL_VERSION:-}
dry=${SOVREL_DRY_RUN:-}
setup=yes
while [ $# -gt 0 ]; do
    case "$1" in
        --version) [ $# -ge 2 ] || die "--version needs a value, such as v0.7.0"; version=$2; shift 2 ;;
        --version=*) version=${1#--version=}; shift ;;
        --dry-run) dry=1; shift ;;
        --no-setup) setup=no; shift ;;
        --) shift; break ;;
        -h|--help) sed -n '5,25p' "$0" 2>/dev/null || true; exit 0 ;;
        # The first option this script doesn't know starts setup's (`curl … | sudo sh -s --
        # --https caddy …`), so setup's own checks name a mistyped one.
        *) break ;;
    esac
done
case "$version" in
    ''|latest) version="" ;;
    v[0-9]*) ;;
    [0-9]*) version="v$version" ;;
    *) die "--version must look like v0.7.0" ;;
esac
case "$version" in *[!A-Za-z0-9.+-]*) die "--version must look like v0.7.0" ;; esac

# --- This machine ---------------------------------------------------------------------------

[ "$(uname -s)" = Linux ] || die "this installer is for Linux. On Windows use install.ps1; elsewhere, Docker (docs: Installation)."
case "$(uname -m)" in
    x86_64|amd64) arch=amd64 ;;
    aarch64|arm64) arch=arm64 ;;
    *) die "no Linux release for $(uname -m); amd64 and arm64 are built. Docker may still work (docs: Installation)." ;;
esac

glibc=$(getconf GNU_LIBC_VERSION 2>/dev/null | awk '{print $2}' || true)
[ -n "$glibc" ] || die "this system has no glibc (musl, such as Alpine?). The release needs glibc $MIN_GLIBC or newer: Debian 12+, Ubuntu 24.04+."
newer_or_same() {
    # $1 >= $2 for dotted versions.
    [ "$(printf '%s\n%s\n' "$2" "$1" | sort -t. -k1,1n -k2,2n -k3,3n | head -n 1)" = "$2" ]
}
newer_or_same "$glibc" "$MIN_GLIBC" || die "glibc $glibc is too old; the release needs $MIN_GLIBC or newer (Debian 12+, Ubuntu 24.04+)."

if [ -z "$dry" ] && [ "$(id -u)" != 0 ]; then
    die "run it as root: curl -fsSL .../install.sh | sudo sh (or --dry-run to only check)"
fi
if [ ! -d /run/systemd/system ]; then
    say "systemd isn't running here. The release unpacks, but setup needs systemd to run Sovrel as a service."
fi

if command -v curl >/dev/null 2>&1; then
    fetch() { curl -fsSL --proto '=https,http' --retry 3 -o "$2" "$1"; }
elif command -v wget >/dev/null 2>&1; then
    fetch() { wget -q -O "$2" "$1"; }
else
    die "needs curl or wget"
fi
command -v sha256sum >/dev/null 2>&1 || die "needs sha256sum (coreutils)"
command -v tar >/dev/null 2>&1 || die "needs tar"

# --- Download and check ---------------------------------------------------------------------

if [ -n "${SOVREL_RELEASE_URL:-}" ]; then
    base=${SOVREL_RELEASE_URL%/}
    say "downloading from $base (SOVREL_RELEASE_URL: a test server, not GitHub)"
elif [ -n "$version" ]; then
    base="https://github.com/$REPO/releases/download/$version"
else
    base="https://github.com/$REPO/releases/latest/download"
fi

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT INT TERM

fetch "$base/SHA256SUMS" "$tmp/SHA256SUMS" || die "couldn't download SHA256SUMS from $base"
line=$(grep -E "^[0-9a-f]{64}  sovrel-v[0-9][A-Za-z0-9.+-]*-linux-${arch}\.tar\.gz$" "$tmp/SHA256SUMS" | head -n 1 || true)
[ -n "$line" ] || die "this release has no linux-$arch tarball in SHA256SUMS"
want=${line%% *}
file=${line#*  }
stem=${file%.tar.gz}
rel=${stem#sovrel-}
rel=${rel%-linux-"$arch"}
if [ -n "$version" ] && [ "$rel" != "$version" ]; then
    die "asked for $version, but SHA256SUMS is for $rel"
fi

if command -v cosign >/dev/null 2>&1; then
    fetch "$base/SHA256SUMS.sigstore.json" "$tmp/SHA256SUMS.sigstore.json" \
        || die "couldn't download the signature (SHA256SUMS.sigstore.json)"
    if ! cosign verify-blob --bundle "$tmp/SHA256SUMS.sigstore.json" \
        --certificate-identity-regexp "$IDENTITY" --certificate-oidc-issuer "$ISSUER" \
        "$tmp/SHA256SUMS" >/dev/null 2>&1; then
        die "SHA256SUMS is not signed by Sovrel's release workflow. Nothing was installed."
    fi
    say "SHA256SUMS: signature checked (Sovrel's release workflow)"
elif [ "${SOVREL_REQUIRE_SIGNATURE:-}" = 1 ]; then
    die "SOVREL_REQUIRE_SIGNATURE=1, and cosign isn't installed (version 3 or newer: docs.sigstore.dev)"
else
    say "SHA256SUMS: downloaded from $base; cosign isn't installed, so its signature wasn't checked (install cosign 3 to check it, or see the docs: Installation)"
fi

say "downloading $file"
fetch "$base/$file" "$tmp/$file" || die "couldn't download $file"
got=$(sha256sum "$tmp/$file" | awk '{print $1}')
[ "$got" = "$want" ] || die "$file doesn't match SHA256SUMS. Nothing was installed."
say "$file: matches SHA256SUMS"

# Every entry inside the one top folder, nothing absolute, no ..
if tar -tzf "$tmp/$file" | grep -Ev "^${stem}(/|$)" | grep -q .; then
    die "$file has entries outside $stem/. Nothing was installed."
fi
if tar -tzf "$tmp/$file" | grep -Eq '(^|/)\.\.(/|$)'; then
    die "$file has .. in a path. Nothing was installed."
fi

dest="$PREFIX/releases/$rel"
if [ -n "$dry" ]; then
    say "dry run: would unpack into $dest, link $PREFIX/current and $BIN_LINK"
    exit 0
fi

# --- Unpack ---------------------------------------------------------------------------------

if [ -e "$PREFIX/current" ] || [ -L "$PREFIX/current" ]; then
    now=$(readlink "$PREFIX/current" 2>/dev/null || true)
    case "$now" in
        "releases/$rel"|"$dest") say "$rel is already installed" ;;
        *) die "Sovrel is already installed here ($PREFIX/current -> $now). To move to $rel, use: sovrel update" ;;
    esac
else
    mkdir -p "$PREFIX/releases"
    chmod 0755 "$PREFIX" "$PREFIX/releases"
    if [ ! -e "$dest" ]; then
        mkdir "$tmp/x"
        tar -xzf "$tmp/$file" -C "$tmp/x" --no-same-owner
        rm -rf "$dest.partial"
        cp -R "$tmp/x/$stem" "$dest.partial"
        chown -R 0:0 "$dest.partial"
        mv "$dest.partial" "$dest"
    fi
    ln -sfn "releases/$rel" "$PREFIX/current"
    say "unpacked $rel into $dest"
fi
mkdir -p "$(dirname "$BIN_LINK")"
ln -sfn "$PREFIX/current/sovrel" "$BIN_LINK"
"$BIN_LINK" --version >/dev/null || die "$BIN_LINK doesn't run on this machine"
say "$("$BIN_LINK" --version) is at $BIN_LINK"

# --- Setup ----------------------------------------------------------------------------------

if [ "$setup" = no ]; then
    exit 0
fi
# A release without setup refuses the command (exit 2) instead of doing anything.
if "$BIN_LINK" setup --help >/dev/null 2>&1; then
    # Under `curl … | sh` this script's input is the pipe: setup asks its questions on the
    # terminal instead, when there is one.
    if [ ! -t 0 ] && (: </dev/tty) 2>/dev/null; then
        exec "$BIN_LINK" setup "$@" </dev/tty
    fi
    exec "$BIN_LINK" setup "$@"
fi
say "this release has no 'sovrel setup' yet; it arrives with a later release (bare-metal install, preview). The files are in place; see the docs: Installation."
