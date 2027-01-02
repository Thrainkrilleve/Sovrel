#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 Thrainkrilleve
# SPDX-License-Identifier: AGPL-3.0-only

# Builds every add-on in addons/ and packs it as <out>/<folder>.sovrel-addon, the files a release
# carries. The name has no version, so a link to the latest release's file keeps working.
#
#   scripts/pack-addons.sh <out folder>
#
# SOVREL_ADDON_KEY names the signing key's file. Without it the packages are unsigned.
# Needs Rust with the wasm32-wasip2 target.
set -euo pipefail

[ $# -eq 1 ] || { echo "usage: $0 <out folder>" >&2; exit 2; }
mkdir -p "$1"
out=$(cd "$1" && pwd)
cd "$(dirname "$0")/.."
# The kit changes folder to build, so the target folder needs its full path.
target="${CARGO_TARGET_DIR:-$PWD/addons/target}"

cargo build --quiet --locked -p sovrel-addon
kit=$(cargo metadata --format-version 1 --no-deps --locked \
    | sed -E 's/.*"target_directory":"([^"]*)".*/\1/; s/\\\\/\//g')/debug/sovrel-addon

count=0
for toml in addons/*/addon.toml; do
    dir=$(dirname "$toml")
    name=$(basename "$dir")
    # Pasting the folder's link finds the package by the folder's name, so the two must agree.
    grep -qx "slug = \"$name\"" "$toml" || { echo "$toml: its slug must be \"$name\", like its folder" >&2; exit 1; }
    cargo metadata --format-version 1 --locked --manifest-path "$dir/Cargo.toml" > /dev/null
    CARGO_TARGET_DIR="$target" "$kit" pack "$dir" --out "$out/$name.sovrel-addon"
    count=$((count + 1))
done
[ "$count" -gt 0 ] || { echo "no add-ons in addons/" >&2; exit 1; }
echo "$count add-ons packed"
