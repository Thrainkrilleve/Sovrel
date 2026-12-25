#!/usr/bin/env bash
# Builds this add-on into a .sovrel-addon file to upload on Admin → Add-ons.
#
#   ./build.sh                 signed with ../<slug>.key, made the first time
#   ./build.sh path/to/my.key  signed with that key
set -euo pipefail
cd "$(dirname "$0")"

command -v cargo >/dev/null || { echo "Install Rust first: https://rustup.rs" >&2; exit 1; }
rustup target add wasm32-wasip2
command -v sovrel-addon >/dev/null ||
  cargo install --locked --git https://github.com/Thrainkrilleve/Sovrel sovrel-addon

slug=$(sed -n 's/^slug = "\(.*\)"/\1/p' addon.toml)
key=${1:-../$slug.key}
# Keep the key: an update must be signed with the same one.
[ -f "$key" ] || sovrel-addon keygen "$key"
sovrel-addon pack --key "$key"
