#!/bin/sh
# SPDX-FileCopyrightText: 2026 Thrainkrilleve
# SPDX-License-Identifier: AGPL-3.0-only

# cloudflared, and only cloudflared. The token is the one environment variable this
# container is given. An empty token means this install is not using a tunnel: stay up
# so `docker compose up` still works, and do not connect anywhere.
set -eu
if [ -z "${TUNNEL_TOKEN:-}" ]; then
  echo "CLOUDFLARE_TUNNEL_TOKEN is not set. The connector is idle."
  exec sleep infinity
fi
# cloudflared's tunnel command reads TUNNEL_METRICS. The flag has to sit on `tunnel`, before
# `run`: `run` does not define --metrics, and a flag after `run` makes cloudflared exit.
# 0.0.0.0 is required. A container build defaults to 0.0.0.0:0 and then picks 20241–20245,
# but a binary built for a host defaults to localhost, which the sovrel container cannot
# reach. Pinning the address is what makes Admin → Tunnel able to read /ready and /metrics.
export TUNNEL_METRICS="${TUNNEL_METRICS:-0.0.0.0:20241}"
exec /usr/local/bin/cloudflared --no-autoupdate tunnel --metrics "$TUNNEL_METRICS" \
  run --url "${TUNNEL_URL:-http://sovrel:8080}"
