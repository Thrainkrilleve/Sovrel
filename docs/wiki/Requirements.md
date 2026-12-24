# Requirements

## Server

Sovrel runs in Docker. Docker Compose starts Sovrel, PostgreSQL 18 and the backup service for
you, so there is nothing else to install.


**Linux without Docker (preview):** Debian 12 or 13, or Ubuntu 24.04 or 26.04, on `amd64` or
`arm64`, in a virtual machine or on a real server. Setup installs PostgreSQL 18, and Caddy or
`cloudflared` when you choose them, from their vendors' package repositories. Memory, disk and
network are as below, minus Docker. See [Linux without Docker](Linux.md).

**Windows without Docker (preview):** Windows Server 2022 or 2025, Windows 11, or Windows 10
22H2, on x64. Setup installs PostgreSQL 18, and Caddy or `cloudflared` when you choose them.
Memory and network are as below, minus Docker; have 20 GB of free disk. See
[Windows without Docker](Windows.md).

| | Minimum | Recommended |
|---|---|---|
| OS | 64-bit Linux with Docker Engine or Docker Desktop; Windows 10/11 with Docker Desktop (WSL 2) | Linux (Debian/Ubuntu LTS) |
| Docker | Docker Compose v2.24 or newer (`docker compose version`). Older than 2.23.1 can't read the compose file's inline `configs:` entry. | The latest Docker release |
| Architecture | `amd64` or `arm64` (the release image is built for both) | |
| CPU / RAM | 1 vCPU / 1 GB (plus what PostgreSQL needs) | 2 vCPU / 4 GB |
| Disk | 2 GB free (the database is about 20 MB after the static data import and grows with pilots), plus room for the daily backups | 20 GB SSD |

Every image Compose runs is published and signed: Sovrel, the backup service (PostgreSQL's tools
plus `age` and its own backup program) and the `cloudflared` connector. Nothing is compiled or built on the
server. A git checkout of the repository builds the backup and connector images locally
instead ([Installation → From a git checkout](Installation.md#from-a-git-checkout)). To build
Sovrel yourself, for work on its code, see [Development](Development.md).

## Network

**Inbound:** one HTTPS address your pilots can reach, for example `https://auth.example.com`.
Sovrel itself listens on plain HTTP (port 8080 by default) behind a reverse proxy or tunnel that
handles HTTPS. See [Installation, step 4](Installation.md#4-put-it-behind-https).

**Outbound** (HTTPS, port 443) from the server to:

| Host | Used for |
|---|---|
| `login.eveonline.com` | EVE SSO sign-in and signing keys |
| `esi.evetech.net` | Character affiliations, names, later all ESI data |
| `sde.evetech.net` | CCP's static data (items, systems, regions) at startup and every 6 hours |
| `www.cloudflare.com` | Only if `TRUST_CLOUDFLARE_IPS=true`: daily refresh of Cloudflare's IP ranges |
| `discord.com` | Only with the Discord integration: account linking, roles and nicknames |
| Cloudflare's tunnel network | Only with the Cloudflare Tunnel (`cloudflared` service; outbound port 7844, or 443 as a fallback) |
| `ghcr.io` | To pull the signed images: the installer, Sovrel, the backup service and the connector |
| Docker Hub (`registry-1.docker.io`) | To pull the PostgreSQL and Caddy images |
| `api.cloudflare.com` | Only while creating, changing or removing the tunnel on Admin → Tunnel |
| `api.github.com` | Daily check for a newer Sovrel release, unless `UPDATE_CHECK=off` (see [Telemetry](Telemetry.md#update-check)) |
| The telemetry receiver | Only if a superadmin turns on the daily usage report (see [Telemetry](Telemetry.md)) |

Pilots' browsers also load portraits and logos from `images.evetech.net`.

## Accounts you need

- An **EVE Online developer application** at <https://developers.eveonline.com> (free; any EVE
  account can create one). See [Installation, step 1](Installation.md#1-register-an-eve-application).
- A **domain name** for the public address (recommended; required for HTTPS).
