<!-- SPDX-FileCopyrightText: 2026 Thrainkrilleve -->
<!-- SPDX-License-Identifier: AGPL-3.0-only -->

# Logs and health

Where the logs go, what the health check answers, and what Admin → IT shows.

## Logs

Every service logs to standard output, and Docker keeps the logs:

```bash
docker compose logs -f sovrel                    # Sovrel itself
docker compose logs --since 15m sovrel           # the last 15 minutes
docker compose logs backup                       # the daily backups
docker compose logs cloudflared                  # the tunnel connector
docker compose logs postgres                     # the database
```

| Level | Meaning |
|---|---|
| `INFO` | Normal events: startup, static data imports, Cloudflare range refreshes |
| `WARN` | Something degraded but Sovrel kept going: ESI unreachable, an import retried, a lookup failed |
| `ERROR` | A request failed because of a server-side problem (usually the database) |

More detail for a support request:

```ini
RUST_LOG=core_api=debug,esi_engine=debug,tower_http=debug,sqlx=warn
```

Put that in `.env` and run `docker compose up -d`. Set it back afterwards; debug logs are large. Logs never contain secrets or tokens, but they do
contain character IDs and IP addresses. Trim those if you post logs publicly
([Getting Help](Getting-Help.md#sharing-logs-safely)).

## Health checks

| Check | Who can see it | Use it for |
|---|---|---|
| `GET /api/v1/health` | Anyone | Uptime monitors and load balancers. `200 {"status":"ok"}` when the database is reachable, `503` when not. Reveals nothing else. |
| **Admin → IT** | Superadmins and `admin.system.view` | Database, static data release, public URL and callback, proxy/IP detection and configuration warnings, backups, background jobs |

Point an uptime monitor (UptimeRobot, Uptime Kuma, Healthchecks…) at `https://auth.example.com/api/v1/health`.

### The IT page

**Admin → IT** shows how the install is doing. It reads; restores, backup copies and updates are
done on the server with the commands in this guide, never from a web page. Its **Host commands**
section lists the common ones, ready to copy: Docker's, or without Docker the
`sovrel …` ones for [Linux](Linux.md) or [Windows](Windows.md).

> **v0.6.0.** The build line (version, commit, and whether the image is the signed release), the
> tunnel connector's connection count, **Recent IT actions**, free space on the backup disk, and
> whether the last backup is encrypted and copied off-site ship in v0.6.0. The default
> `SOVREL_IMAGE` in `docker-compose.yml` is
> `ghcr.io/thrainkrilleve/sovrel:v0.6.8`. An install still on v0.5.1 does not show them. The
> job queue, static-data check, Discord re-check and maintenance switch are already in v0.5.1.

- **Background jobs:** for each queue, how many jobs are waiting, retrying after a failure,
  running and failed. A job that fails tries again, waiting longer each time. One that runs out of
  attempts is listed under **Failed jobs** with its last error, and deleted after a week.
- **Server:** the database schema (the newest migration applied), when the EVE static data was
  last checked, maintenance mode, and the build: its version, the commit it came from, and whether
  it's a signed release (the image, or the Linux or Windows release without Docker) or built on the server. With a Cloudflare tunnel, also
  whether the connector is connected to Cloudflare, with how many connections, and how often it
  has restarted since Sovrel started.
- **Recent IT actions:** the last ten uses of the actions below, and of maintenance mode on Admin →
  Emergency, with who and when. Shown only to those who can also read the audit log
  (`admin.audit.view`).
- **Database backups:** the last good backup, whether that file is age-encrypted, whether the
  last run's off-site copy succeeded, and the free space on the backup disk when it ran. The
  page warns when the disk is under 10% or has room for fewer than five more backups, when the
  off-site copy failed, and when backups are being written in plaintext. Restoring is a host
  command, listed under **Host commands** and in [Backups](Backups.md).

A few actions stay on the page. Each has its own permission, so you can hand one out without the
others; a superadmin has them all. Every use is in the audit log.

| Action | Permission | What it does |
|---|---|---|
| **Retry** a failed job | `it.retry_job` | Gives the job its attempts back and runs it now |
| **Check static data now** | `it.trigger_sde_import` | Looks for a new SDE release now instead of at the next six-hourly check, and imports it |
| **Re-check Discord roles** | `it.trigger_discord_sync` | Queues a role check for every pilot with Discord linked. Shown only when Discord is set up |
| **Turn maintenance on / off** | `it.maintenance_mode` | Maintenance mode, as on Admin → Emergency, after a confirmation instead of a typed phrase |

While maintenance mode is on, the IT page and its maintenance switch stay open, so you can turn it
off again. Its other actions wait until it's off.
