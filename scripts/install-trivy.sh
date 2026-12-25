#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 Thrainkrilleve
# SPDX-License-Identifier: AGPL-3.0-only

# Installs the Trivy version CI uses, checked against its hash, into ~/.local/bin.
set -euo pipefail
version=0.77.0
sha256=c9504e6ff8184b91e8e7266c84ad8538f76347f1e5488e07cb083855883cd9a6

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
curl -fsSL -o "$tmp/trivy.tar.gz" \
  "https://github.com/aquasecurity/trivy/releases/download/v${version}/trivy_${version}_Linux-64bit.tar.gz"
echo "${sha256}  $tmp/trivy.tar.gz" | sha256sum -c - >/dev/null
tar -xzf "$tmp/trivy.tar.gz" -C "$tmp" trivy
mkdir -p "$HOME/.local/bin"
install -m 0755 "$tmp/trivy" "$HOME/.local/bin/trivy"
if [ -n "${GITHUB_PATH:-}" ]; then
  echo "$HOME/.local/bin" >> "$GITHUB_PATH"
fi
echo "Trivy ${version} is in ~/.local/bin."
