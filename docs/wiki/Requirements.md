# Requirements

## Server

Sovrel runs in Docker, or without it on Debian, Ubuntu or Windows Server. Docker is the default
([which one to choose](Installation.md)).

| | Docker | [Linux without Docker](Linux.md) (preview) | [Windows without Docker](Windows.md) (preview) |
|---|---|---|---|
| System | 64-bit Linux with Docker Engine or Docker Desktop, or Windows with Docker Desktop (WSL 2). Recommended: Ubuntu 24.04 or 26.04, where we test | Debian 12 or 13, Ubuntu 24.04 or 26.04 | Windows Server 2022 or 2025 |
| Processor | `amd64` or `arm64` | `amd64` or `arm64` | x64 |
| Install first | Docker with Compose v2.24 or newer (`docker compose version`). Older than 2.23.1 can't read the compose file's inline `configs:` entry. | Nothing | Nothing |
| What setup adds | Nothing outside Docker: Sovrel, PostgreSQL 18, the backup service and HTTPS are containers | PostgreSQL 18, and Caddy or `cloudflared` when you choose them, from their makers' package repositories | PostgreSQL 18, and Caddy or `cloudflared` when you choose them |

### What we have tested

One person maintains Sovrel, so the list of systems it has been fully installed and tested on is
short. Anything under "Not tested" may work, but we don't know that it does. If you try one,
please tell us how it went on [Discord](https://discord.gg/SpJGhxCha2).

| | Tested | Not tested |
|---|---|---|
| Docker | Ubuntu 24.04 and 26.04 on `amd64` | Debian and other Linux systems. Windows with Docker Desktop, which was only used while developing Sovrel. `arm64`: the images are built for every release, but no install on it has been tested |
| Linux without Docker | Debian 12 and 13, Ubuntu 24.04 and 26.04 on `amd64`. Debian 13 on `arm64` | The other three on `arm64`: the program starts there, but a full install hasn't been tested. Other Debian-based systems |
| Windows without Docker | Windows Server 2022 and 2025 | Windows 11 and Windows 10 22H2 |
| Moving from Docker to an install without it | Backing up and restoring, on each kind of install by itself | The whole move, from one to the other |

### Size

These are estimates; we haven't measured how many pilots a given size can handle. They are the
same for all three:

| | Minimum | Recommended |
|---|---|---|
| CPU / RAM | 1 vCPU / 1 GB (plus what PostgreSQL needs) | 2 vCPU / 4 GB |
| Disk | 2 GB free, or 3 GB on Windows without Docker (the database is about 20 MB after the static data import and grows with pilots), plus room for the daily backups | 20 GB SSD |

With Docker, every image Compose runs is published and signed: Sovrel, the backup service (PostgreSQL's tools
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
| `esi.evetech.net` | Everything Sovrel reads from EVE: names, corporations, and what pilots share |
| `sde.evetech.net` | CCP's static data (items, systems, regions) at startup and every 6 hours |
| `www.cloudflare.com` | Only if `TRUST_CLOUDFLARE_IPS=true`: daily refresh of Cloudflare's IP ranges |
| `discord.com` | Only with the Discord integration: account linking, roles and nicknames |
| Cloudflare's tunnel network | Only with the Cloudflare Tunnel (`cloudflared` service; outbound port 7844, or 443 as a fallback) |
| `ghcr.io` | With Docker: to pull the signed images: the installer, Sovrel, the backup service and the connector |
| Docker Hub (`registry-1.docker.io`) | With Docker: to pull the PostgreSQL and Caddy images |
| `github.com` | Without Docker: to download Sovrel's releases. On Windows, also Caddy and `cloudflared` |
| `apt.postgresql.org`, `dl.cloudsmith.io`, `pkg.cloudflare.com` | Linux without Docker: the packages of PostgreSQL, Caddy and `cloudflared` |
| `get.enterprisedb.com` | Windows without Docker: the PostgreSQL installer |
| `api.cloudflare.com` | Only while creating, changing or removing the tunnel on Admin → Tunnel |
| `api.github.com` | Check for a newer Sovrel release every six hours, unless `UPDATE_CHECK=off` (see [Telemetry](Telemetry.md#update-check)) |
| The telemetry receiver | Only if a superadmin turns on the daily usage report (see [Telemetry](Telemetry.md)) |

Pilots' browsers also load portraits and logos from `images.evetech.net`.

## Accounts you need

- An **EVE Online developer application** at <https://developers.eveonline.com> (free; any EVE
  account can create one). See [Installation, step 1](Installation.md#1-register-an-eve-application).
- A **domain name** for the public address (recommended; required for HTTPS).
