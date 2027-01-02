<!-- SPDX-FileCopyrightText: 2026 Thrainkrilleve -->
<!-- SPDX-License-Identifier: AGPL-3.0-only -->

# IT operations

Status: **design, reworked 2026-12-11.** The IT page's first read-outs and actions are built (December 2026); the host tool isn't. The [What exists today](#what-exists-today)
table says which parts are already built. This replaces the 2026-12-06 design, which put
update, restore and backup-export buttons on a web page and ran updates through a sidecar that
held the Docker socket.

## The direction

**The server looks after itself, and the host's command line is where people change it. The IT
page is a window, not a control panel.**

Sovrel faces the internet. Anything its web pages can trigger, a stolen admin session, an XSS
bug or a CSRF mistake can trigger too. The host is reached by SSH or a console, which whoever
runs an alliance server already has and already protects. So:

- **Routine work runs by itself:** daily backups and the copy offsite, updates (if the operator
  turns them on), the SDE import, token refreshes and the job janitor.
- **Rare or dangerous work is a host command:** restore, backup export, updates run by hand,
  rollback, config checks, rotating keys. No web button does any of these.
- **The IT page reads.** It shows how the install is doing, and a cheat sheet of the commands.
  It keeps a few low-risk actions that are also useful from a phone: retry a failed job,
  maintenance mode, run the SDE import, run a Discord sync, and turn automatic updates off or on
  again.

What that removes from the old design:

- **No Docker socket in any container,** so no `sovrel-ops` sidecar, no ops token and no
  allowlisted container API.
- **No database owner credentials in the running app container.** Migrations run as a step of
  install and update (below), not at every start.
- **No restore, export or update button** for an attacker to reach. No typed phrases for them
  either, since there's nothing to confirm in a browser.
- **No in-app backup encryption keyed from the vault key.** Backups are encrypted to a key the
  server never holds (below).

The cost: a restore needs a shell on the host. Every command is in the docs, and the IT page
lists them, so nobody has to guess.

## Hosts

| Host | Docker | Status |
|---|---|---|
| Linux (Ubuntu, Debian and the like) | Docker Engine | Supported, the main target |
| Linux | Docker Desktop | Meant to work. Desktop runs the engine in a VM; the host tool talks to it through the Docker CLI's context, as `docker` does |
| Windows 10/11 | Docker Desktop (WSL 2) | Meant to work; used in development, never fully tested |
| Windows Server | Docker Engine | Not tested |
| Bare metal (no Docker) | | Later. The wiki's systemd and NSSM installs stay, without the automation below |

The operator picks the host at install. The commands are the same everywhere: `sovrel` on Linux,
`sovrel.exe` on Windows. Only the scheduler under automatic updates and backups differs: a
systemd timer on Linux, Task Scheduler on Windows.

## The host tool

One program, the same `core-api` binary the image runs, also shipped with each release as a
host download named `sovrel` (`sovrel.exe` on Windows) and signed like the image. On the host
it drives Docker Compose through the `docker` CLI in the install folder. Inside the container,
the same subcommands that need the database run in-process. The host tool calls them with
`docker compose run --rm` or `exec`, so it never holds a database connection of its own.

| Command | What it does | Status |
|---|---|---|
| `sovrel install` | Dropped. The installer image's `init` does the guided install: it writes `.env` (random passwords, the vault key, the backup key pair, the setup link) and the release's compose file. Picking the update policy and registering schedules moves to `sovrel update policy` | Replaced by the installer |
| `sovrel status` | What the IT page shows, in the terminal | Partly built: the installer's `status` lists the services and the newest backup |
| `sovrel doctor` | Checks `.env` (required settings, the vault key's format, `PUBLIC_URL`), the EVE callback, the tunnel, disk space, the backup target being reachable and writable, the clock, and the image signature. Runs before start and on demand. Exit code 0 means all good | Built in the installer image, as `doctor [--json]`; its settings checks run before `start` |
| `sovrel update [--check] [<version>]` | One update, as below. `--check` only says what would happen | Built in the installer image, as `update [--check] [--yes]` to that image's release ([Installer](installer.md)) |
| `sovrel update policy <off\|patch\|all> [--window 03:00-05:00]` | Sets automatic updates | Built in the installer image; it writes the schedule and prints the command that turns it on ([Installer](installer.md#automatic-updates)) |
| `sovrel rollback` | Back to the image and the backup from before the last update | Built in the installer image, as `rollback [--check] [--yes]`; restores the backup only when the update ran migrations |
| `sovrel backup now` | A backup now, and its offsite copy | Built in the installer image, as `backup` |
| `sovrel backup list` | Local and offsite backups, with size and whether each was verified | Partly built: the installer's `backup list` shows the local ones with their size |
| `sovrel backup export <name> <path>` | Copies one backup out, still encrypted | Built in the installer image |
| `sovrel restore <name>` | Restore, as below | Built in the installer image, as `restore [<name>]`: backs up the database as it is now first ([Backups](../wiki/Backups.md#restore)) |
| `sovrel upgrade postgres` | A future Postgres major by dump and restore, with the old data kept for rollback. See [Keeping every component current](upgrades.md) | Planned |
| `sovrel logs [--since 1h]` | Sovrel's log, from `docker compose logs` | Built in the installer image, as `logs [--tail N]` |
| `sovrel jobs [failed]`, `sovrel jobs retry <id>` | The job queue | Planned |
| `sovrel maintenance <on\|off>` | Maintenance mode, for when the site is unreachable | Planned |
| `sovrel admin …` | The local admin account | Built, as `core-api admin <init\|status\|disable\|enable\|password\|reset-mfa\|recovery-codes>` |
| `sovrel mfa-reset <character>` | Clears an admin's second factor | Built, as `core-api mfa-reset` |
| `sovrel addon …` | The add-on author kit | Built, as `core-api addon` |

Every command that changes something writes the audit log with no actor and `"via": "cli"`, as
`core-api admin` does today.

## The installer

Each release publishes a signed `sovrel-installer` image, built last from the release's own
`docker-compose.yml`, which pins the Sovrel, backup and connector images by digest and is
signed with `cosign sign-blob`. With the Docker socket mounted, it is also the first host tool:
menus in a terminal, a page in the browser, or plain commands, for install, start, status,
backup, the backup key, restore, logs and a one-off update with signature checks and rollback. How it
works, and what it leaves to the host tool, is in [Installer](installer.md).

## Updates

**The operator chooses**, at install and later with `sovrel update policy`:

- **Off.** The IT page and a Discord notice say when a release is out, and the operator runs
  `sovrel update`.
- **Patches only** (`x.y.Z`), in a time window. Minor and major releases wait for a person.
- **All releases,** in a time window.

`sovrel update policy` registers the schedule itself (a systemd timer, or a Task Scheduler task
on Windows), so nobody writes cron lines. Automatic updates stay off until one update has finished
by hand on that install.

### The switch on the IT page

Setting automatic updates up stays a command on the host: which releases, which hours, and the
schedule. The page has one switch on top of that, `paused` in `system_config` ('update.last').

- **It can only hold back.** With no policy on the host there is nothing to switch, and the page
  says so. It can't pick other releases or hours, start an update, or skip a signature check. So a
  stolen admin session gains one thing: it can keep a server from updating itself. That leaves an
  audit row, and the page shows it.
- **The hourly run reads it** from the database (`SWITCH_SQL` in `crates/setup/src/updates.rs`)
  before it looks for a release, and the newest release's `update --auto` reads it again, for
  schedules older than the switch. If the database can't say, nothing is updated and the run fails.
- **An update that was cut off is still finished** with the switch off: it was allowed when it
  started, and Sovrel may be down until it ends.
- **The host wins.** `update policy` on the host clears the switch.
- **A restore brings back the switch** as it was in the backup, like every other setting in the
  database.

**Each run:**

1. **Check.** The target is a release tag, newer than what runs, and allowed by the policy. Read
   the release notes for "needs a manual step" and stop there if it says so. Also stop if the
   target's Postgres image is a new major for the data on disk: that is `sovrel upgrade
   postgres`, never an update. `--check` stops here, and lists which services would be
   recreated.
2. **Verify.** Pull the image and check its signature (cosign, keyless, the release workflow's
   identity), then pin it by digest. Tags can be moved; a digest can't. An image that fails the
   check is never started.
3. **Back up**, and wait for the offsite copy. A failed backup stops the update.
4. **Postgres first,** if the release changed its image. Only a minor or patch gets here (same
   data format, step 1 stops a major), so it restarts in place on the same volume.
5. **Migrate,** in a one-off container from the new image, as the schema owner.
6. **Recreate every service whose image changed,** not only `sovrel`: `sovrel`, then `backup`,
   `cloudflared` and `caddy` (when its profile is on). A service whose image didn't change keeps
   running. Never `compose down`. A release often moves only the Postgres, cloudflared or Caddy
   tag for a security fix; recreating only `sovrel` would leave that fix sitting in the compose
   file and never running.
7. **Check health:** `GET /api/v1/health` answers 200 within a few minutes, the log shows no
   start-up error, and every recreated service is running (Postgres and the backup service
   healthy).
8. **On failure, roll back:** every image step 4 or 6 changed goes back to its previous tag or
   digest, then the backup from step 3. A Postgres minor can go back within its major.
9. **Report** the outcome, with the services it recreated, to the IT page and to Discord.

The installer's `update` does this today, one release at a time, run by hand
([Installer](installer.md)). Automatic updates and the schedule are still to come.

There's no source build on the server. Building from source stays possible for developers, not
for this path.

**Rollback loses data.** Restoring the step 3 backup throws away everything written since:
sign-ins, timers, SRP claims, audit rows. An automatic rollback happens within minutes of the
update, so the loss is small, but the Discord notice and `sovrel rollback` both say so plainly.
`sovrel rollback` long after an update asks for confirmation and says how old the backup is.

## Backups

The daily `backup` service stays (built: `pg_dump`, a read-back check, retention, status on System
Health). It gains:

- **An offsite copy,** set in `.env` on the host:

    | Target | Setting |
    |---|---|
    | Cloudflare R2, Amazon S3 or anything S3-compatible | Endpoint, bucket, prefix, access key |
    | A network share or NAS | A mounted path |
    | A PostgreSQL database on the local network | A connection string. Each backup is restored into it, so it is a warm copy, not replication |

    `sovrel doctor` checks the target is reachable and writable. A backup counts as offsite only
    once the copy is confirmed.

- **Encryption to a key the server doesn't hold.** Built. Files are encrypted with age 1.4 to a
  post-quantum hybrid recipient (`BACKUP_AGE_RECIPIENT`). The secret key lives with the
  operator, in a password manager. The backup container does not have it. A stolen encrypted
  backup, or a leaked bucket, is unreadable. `docker/backup/restore.sh` asks for the secret key
  by a file mount. The warm Postgres copy is still the exception, and it is not built: it would
  hold plain data, so it belongs on a trusted network.
- **Retention offsite** as well as locally, with the newest three always kept.
- **Its own image,** signed with the release: the Postgres client tools of the same major, plus
  the upload and encryption tools. The running app container gets none of them.

The status the backup service records gains the offsite result, so the IT page can say "last
backup 03:00, offsite OK".

**Restore** (`sovrel restore <name>`, host only):

1. Refuse when the backup's schema is newer than the image, or when the disk can't hold it.
2. Turn maintenance on and stop `sovrel`.
3. Take a backup of the current database first. If that fails, stop.
4. Restore, then migrate forward with the current image.
5. Start `sovrel`, check health, and leave maintenance on for the operator to turn off.

**Export** (`sovrel backup export`) copies a file out, still encrypted. There is no download over
the web.

## The IT page

System Health grew into the IT page (`admin.system.view` to read; Admin → IT, still at `/admin/health`). It reads; it doesn't run
host work.

| Shows | Source | Status |
|---|---|---|
| Database, SDE release, public URL and callback, affiliation interval, edge warnings | Admin → IT | Built |
| Version, and whether a newer release is out | The update check | Built |
| Last backup, and whether it failed or is late | The `backup` service's status | Built |
| Whether the last backup reached offsite | The `backup` service's status (`offsite` on `backup.status`) | Built for an S3-compatible store. A network share and a warm Postgres copy are still planned |
| Update policy, last update, the services it recreated, its result, a rollback if there was one | Written by the installer to `system_config` ('update.last') | Built |
| Schema version | `_sqlx_migrations` | Built |
| Build: version, commit, signed release image or built on the host | Build arguments compiled in (`SOVREL_COMMIT`, `SOVREL_BUILD`; the release workflow sets them) | Built |
| Image digest | The running process | Planned. The process can't see its own digest; `sovrel update` will record it |
| Job queue: waiting, retrying, running, failed, each failure's last error | `background_jobs` | Built (`it.rs`) |
| The static data check: last run, result, running now | The SDE loop, in memory | Built |
| Tunnel: connected, connections, restarts | cloudflared's `/ready` on its metrics address (`TUNNEL_METRICS_URL`, Compose network only). Restarts are new connector IDs seen by this process | Built |
| Disk free on the backup volume | The `backup` service's status, written after each run; warns under 10% or five backups' worth | Built |
| Recent IT actions: the last ten, who and when | `audit_logs` (`it.*` and `emergency.maintenance`), for those with `admin.audit.view` | Built |
| **Commands**: a pop-out cheat sheet of the host commands, for the host this install runs on | Static text | Built for today's `docker compose` commands. Switches to `sovrel …` as the host tool lands |

**Actions that stay on the page,** each with its own permission, the same-origin check and an
audit row:

| Action | Permission | Status |
|---|---|---|
| Retry a failed job | `it.retry_job` | Built |
| Run the SDE import now | `it.trigger_sde_import` | Built: wakes the SDE loop, which imports only a newer release |
| Run a Discord sync now | `it.trigger_discord_sync` | Built: marks every linked account due and queues the sweep. A per-user re-sync is on Admin → Users |
| Automatic updates off, or on again | `it.auto_updates` | Built, with a confirmation. See [the switch](#the-switch-on-the-it-page) |
| Maintenance mode on or off | `it.maintenance_mode` | Built, with a confirmation. Admin → Emergency keeps its own switch with a typed phrase. In maintenance the page, this switch and the one for automatic updates stay open |
| The anonymous usage report switch | superadmin | Built, on Admin → IT |

**Logs stay on the host** (`sovrel logs`). The old plan's in-app log ring needed secrets masked
before lines were stored, and pattern masking is best-effort. Showing a failed job's last error
covers what the page needs.

**Maintenance mode** is already held in memory and read from the database only at start and
when it changes, so the per-request check costs nothing. It needs to stay that way with more
than one process (a later concern).

## Discord notices

A webhook for operations, set in `.env` on the host, never on a web page. Events: backup failed,
backup late, offsite copy failed, update available, update applied, update rolled back,
maintenance on and off. Each says what happened, when, the version or backup name, and which
command to run next. No log lines, no player data.

`OPS_DISCORD_WEBHOOK` is that webhook. The backup service sends backup failed, backup written,
off-site copy failed, and remote retention failed. A late backup while that container is stopped
is still only the IT page's 36-hour warning. Update and maintenance notices wait for the host tool.

## Permissions

- `admin.system.view`: read the IT page (as today).
- `it.retry_job`, `it.trigger_sde_import`, `it.trigger_discord_sync`, `it.auto_updates`,
  `it.maintenance_mode`: the page's actions. Attached to a State or a hidden group on Access Control, like any other code.

That's all. The old `it.*` codes for backups, restore, export, updates and settings are gone,
because those things aren't on the web.

## Security

- **The host is the trust boundary for everything dangerous.** Protect SSH as you would the
  vault key: whoever has a shell on the host already has `.env`.
- **The app container** keeps the vault key, the EVE secret and the API role's password. It
  loses the schema owner's password and never gets the Docker socket.
- **Backups** are encrypted to a key the server lacks. The offsite credentials can write and
  list; where the provider allows it, they can't delete (object lock or a lifecycle rule
  does), so a compromised server can't wipe its own history.
- **Updates** only start images whose signature checks out, pinned by digest.
- **Fail closed.** A bad signature, a failed backup, a failed `doctor` check or a schema newer
  than the image stops the run and says why.
- The threat model gains the host tool and the backup target in the PR that builds them.

## What exists today

| Piece | Where |
|---|---|
| Daily backups with a read-back check, age encryption, optional S3 copy, retention, and status on the IT page | `backup` service, `docker/backup/`, `backup_status.rs` |
| Update check (no install) | `update_check.rs`, Admin → IT |
| Signed release images on GHCR (Sovrel, backup, connector, installer), verifiable with cosign, and a signed digest-pinned compose file | Release workflow; [Installation](../wiki/Installation.md#check-the-images) |
| Guided install and three-step update | `sovrel-installer` image, `docker/installer/` |
| First superadmin from a one-time setup link | `first_setup.rs` |
| Backup service healthcheck and an admin banner when backups fail | `backup.sh health`, `BackupNag.tsx` |
| Maintenance mode and emergency revoke, typed phrase | Admin → Emergency, `emergency.rs` |
| Migrations as a step: `core-api migrate` as the schema owner (Compose's one-off `migrate` service, run again by the installer after a restore or rollback); the app only checks the schema at start and never holds the owner password | `schema.rs`, `docker-compose.yml`, the installer's `ops::up` |
| Local admin, MFA reset and add-on kit commands | `core-api admin`, `core-api mfa-reset`, `core-api addon` |
| Dead-lettered jobs deleted after a week | `jobs.rs` |
| Container health check | `core-api --health` |

## Build slices

1. **Commands and the cheat sheet.** `sovrel status`, `doctor`, `logs`, `jobs`, `backup now/list/export`,
   `restore` and `maintenance`, on Linux and Windows. The Operations page and the IT page's
   pop-out list them. (Done separately: the release compose file pulls every image by digest,
   and the installer writes it.)
2. **Updates.** `sovrel update` by hand, with signature check, backup, migrate as a step,
   recreating every changed service, health check and rollback. Migrations leave the app's start-up, and the owner password leaves the
   app container.
3. **Automatic updates and offsite backups.** The policy, the schedulers, encryption, the
   offsite targets, and the Discord notices.
4. ~~`sovrel install`~~. Replaced by the installer image (`init` and `upgrade`), built first
   because the install was the hardest part.
5. **The IT page's remaining read-outs and actions.**

## Open questions

1. **Signature checking on the host:** build sigstore verification into the binary, or require
   `cosign` installed. Built in is one less thing to install; it's also more code to keep right.
2. **Upload and encryption tooling:** decided. `age` 1.4 encrypts, and the backup program
   (`crates/backup`, bare-metal slice 6) uploads to an S3-compatible store itself; the AWS CLI
   is gone from the backup image, and a bare-metal install uses the same program.
3. **Bare metal on Cloudflare Workers.** Sovrel is a long-running Rust server with background
   jobs, WebAssembly add-ons and a PostgreSQL database. Workers run short requests in V8
   isolates. A port would be a different program. Bare metal here means a plain Linux or Windows
   host without Docker. Whether any part (for example the public sign-in edge) could sit on
   Workers is a separate question.
4. **Several app processes.** Maintenance mode and the add-on runtime assume one. Not needed yet.
