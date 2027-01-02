<!-- SPDX-FileCopyrightText: 2026 Thrainkrilleve -->
<!-- SPDX-License-Identifier: AGPL-3.0-only -->

# Installer

How the `sovrel-installer` image installs, runs and updates Sovrel, and what it leaves to the
planned host tool ([IT operations](it-operations.md)). For operators, the guides are
[Installation](../wiki/Installation.md) and [Upgrading](../wiki/Upgrading.md).

## Goals

- **One stop.** Nothing to download or install besides Docker. The tool ships in the release's
  own signed image, so it is always the version of the release it installs.
- **The operator's choice of screen:** menus in a terminal, a page in a browser, or plain
  commands for scripts. All three call the same code.
- **Windows (Docker Desktop) and Linux, amd64 (Intel and AMD) and arm64.**
- **An update never leaves a broken install behind.** It refuses what it can't do safely, and
  rolls back what it started.

## Shape

The image holds a static Rust program (`crates/installer`, built as `sovrel-installer`), the
release's compose file, `.env.example`, `manual-step.txt` and the older shell installer
(`sovrel-install.sh`, which still does `upgrade`), plus the `docker`
CLI with the compose plugin, `cosign` and `age`. The program is built natively per platform in
its own image (`tool.Dockerfile`); the installer image only copies files, so both platforms
build without emulation.

It runs with the install folder at `/work` and the host's Docker socket mounted, and drives
the host's Docker with `docker compose`. Mounting the socket gives the container the same power
as the host's `docker` group; that is what the operator already uses to run Sovrel, and the
page explains nothing else needs it.

| Started as | Runs |
|---|---|
| `docker run -it …` with no command | Menus (`dialoguer`), with "Use the browser page instead" |
| no terminal, or `ui` | The page |
| `init` | A new install: the questions, `.env`, the keys and the setup link, from `crates/setup` (shared with bare-metal `sovrel setup`) |
| `upgrade` | The shell installer, unchanged |
| `start`, `status`, `update`, `update policy`, `update auto`, `rollback`, `doctor`, `backup`, `backup list`, `backup export`, `backup-key`, `restore`, `logs` | One task, then exit. `status` and `doctor --json` print JSON |

### Paths on the host

Compose runs inside the container, but the daemon resolves bind mounts on the host. A relative
`BACKUP_DIR` (`./backups`) would resolve against a path that only exists in the container, and
Docker Desktop then mounts an empty folder without an error. So every compose call gets
`BACKUP_DIR` as a host path: the `SOVREL_DIR` the operator passed, or the source of the
container's own `/work` mount from `docker inspect`. Windows paths (`C:\…`) work as mount
sources on Docker Desktop.

## The page

The program serves the page itself on port 9000 inside the container. The run line publishes it
on `127.0.0.1` only. The printed link uses the host port Docker actually publishes (or
`SOVREL_UI_PUBLIC_PORT`), so changing the left side of `-p` is enough. A server without a screen reaches it through an SSH tunnel; nothing is
ever published on a public address.

- **Host check.** Requests whose `Host` is not `localhost`, `127.0.0.1` or `[::1]` are refused,
  which stops DNS rebinding.
- **Link with a token.** Each run prints `http://localhost:9000/?t=<token>` with a new random
  token. Opening it sets an `HttpOnly`, `SameSite=Strict` session cookie and redirects to `/`,
  so the token leaves the address bar. A link from an earlier run is refused.
- **API.** Every `/api` call needs the cookie and an `X-Sovrel-Installer` header; a `POST` also
  needs an `Origin` that matches. Comparisons are constant-time.
- **Headers.** `Content-Security-Policy: default-src 'self'` (no inline script or style),
  `frame-ancestors 'none'`, `no-store`.
- **Secrets.** The backup secret key, the vault key and the setup link are shown once. Install
  output is parsed for them and they never enter the job log. The page asks the operator to
  confirm they are saved before it offers to start Sovrel, and shows the setup link only once
  Sovrel is healthy.
- **One job at a time.** A task runs in the background; the page polls its lines.
- **Quit** on the page, or Ctrl+C, stops the program and with it the container.

The page has English, German, Russian and Chinese text, like the rest of Sovrel.

## Update

`update` moves an install to the release of the installer image that runs it. Each step stops
the update on failure.

1. **Check.** Refuse a git checkout, an installer older than what runs, a manual step in
   `manual-step.txt`, a PostgreSQL major change, and an install with no backup key. List
   changed images and new settings; required ones need a value. `--check` stops here.
2. **Verify.** Every changed image of ours must be pinned by digest and pass
   `cosign verify` against the release workflow's identity. Nothing has changed yet.
3. **Pull** the new images.
4. **Back up** with `backup.sh now`, which also writes the offsite copy when one is set up.
5. **Rollback copy.** `pg_dump` into a temporary file inside the installer, encrypted with
   `age` to a key made for this update and kept in `/dev/shm`. Both are deleted when the
   update ends, whatever the result. The migration count from `_sqlx_migrations` is kept with it.
6. **Apply.** Save `.env` and the compose file, run the shell `upgrade` with the answers, start
   PostgreSQL first if its image changed, then `up -d --wait`. Compose recreates exactly the
   services whose image changed.
7. **Check health.** Every service running, and healthy where it has a healthcheck.
8. **Roll back** on any failure after step 6 began: put `.env` and the compose file back; if the
   migrations changed, stop Sovrel and restore the rollback copy; start the old release.
9. **Record** the result in `updates.log` and, when `OPS_DISCORD_WEBHOOK` is set, send it to
   Discord through the backup container's `curl`.

An update also keeps, from just before step 6, in `.sovrel/` in the install folder, the compose file and
`.env` it replaced (`previous/`, the folder mode 700) and `last-update.json`: from and to, when,
by hand or automatic, the backup from step 4, and the migration count before and after. The
same record is merged into `system_config` ('update.last') through `psql` in the postgres
container, which is how the IT page shows the last update and the policy, as the backup
service reports its own status. Until the update ends, the record's result is `started`. Found
later with the new compose file in place, it means the run was cut off: `update` then does steps
6 and 7 again instead of saying it is up to date, and `rollback` works as after a finished update.

### Rollback after a finished update

`rollback` undoes the last finished update, once. It checks the old release's images, puts the
kept compose file and `.env` back, and starts the old release. The files go back after the database
is restored, so the newer release's restore program does that: an older one may not remove tables
it doesn't know. When the migration count changed,
the old release can't run on the database, so it restores the backup from step 4 with the same
code as `restore` (a backup of the database as it is now first; the secret key on standard
input). That loses everything written since the update, and it says so, with the update's age,
before it asks. Without a migration change the database is left alone. A failure puts the newer
compose file and `.env` back and starts them.

### Automatic updates

`update policy off|patch|all [--window HH:MM-HH:MM]` saves `UPDATE_POLICY` and `UPDATE_WINDOW`
(UTC) in `.env` and writes the host's schedule into the install folder: `sovrel-update.service`
and `.timer` for systemd (and a cron line), or `sovrel-update.cmd` for Task Scheduler on Windows.
A container can't register a schedule on its host, so it prints the one command that does,
instead of the design's "registers the schedule itself".

The schedule runs `update auto` hourly, with this installer's image pinned by digest. It stops
when the policy is off, outside the window, before one update has finished by hand, or when
[the IT page's switch](it-operations.md#the-switch-on-the-it-page) is off. Otherwise
it pulls `sovrel-installer:latest`, verifies that digest with cosign against the release
identity, and runs it with `update --auto`. That applies the policy (patch: same major and minor)
and stops for anything that needs a person (a blocked plan, a required new setting,
`SOVREL_IMAGE`), telling Discord once per release; otherwise it runs the same update as by hand. A
release that failed here, or that was rolled back by hand, is left alone until a newer one is
out: the check is hourly, and each try stops Sovrel for a while.

### `doctor`

Settings (no network): Docker, `docker compose config`, the EVE client, the database passwords,
the vault key's format, `PUBLIC_URL` (https unless local, no path), the backup key. These also
run before every `start`, which refuses on a failure. The full run adds the services' state and
health, `PUBLIC_URL/health` fetched from the backup container, the backup folder being writable,
free space on the backup, database and install disks, the last backup and its off-site copy
from `backup.status`, the clock against EVE's `Date` header, and the signatures of the running
images. Exit code 1 when anything failed.

### `backup export`

Copies one backup, still encrypted, with the backup container and the target folder mounted
from the host (`exports/` in the install folder by default, or an absolute host path). No `..`,
no colon but a drive letter's; never overwrites; compared with `cmp`; given the target folder's
owner, mode 600.

### Differences from the planned `sovrel update`

- Migrations run when Sovrel starts, not as a step of their own.
- Rollback during an update uses the rollback copy, not the backup. It is faster and stays
  inside the run. Rollback afterwards uses the backup.
- The schedule is written for the operator to install with one command, not registered by the
  tool.

## Test installs

An install name (`INSTALL_NAME` for `init`, or the page's advanced section) sets
`COMPOSE_PROJECT_NAME`, `SOVREL_PORT` and the two network ranges (`SOVREL_EDGE_NET`,
`SOVREL_INTERNAL_NET`, picked from the name), so a second install on one machine shares no
container, volume, port or subnet with the first. Without a port, the program picks the first
one from 8091 up that no container publishes; a given port that a container publishes is
refused. Ports held by programs outside Docker can't be seen from the container, so `start`
also checks `SOVREL_PORT` against other projects' containers before `up`.

Every Compose call first checks the project's existing containers. If they were started from
another folder (by their `working_dir` label and `/backups` mount), the call is refused: an
install without a name next to a running one would otherwise share the project `sovrel` and
take over its containers and database. A new install without a name is refused up front when a
`sovrel` project already exists.

## Tests

- `scripts/test-installer.sh`: `init` and `upgrade` in a throwaway folder, and a start.
- Both use their own Compose project and refuse to start if it already has containers, and
  make their throwaway folder under `$HOME` (or `SOVREL_TEST_TMP`), because Docker Desktop
  doesn't share `/tmp`.
- `scripts/test-installer-update.sh`: a local registry with a throwaway signing key and
  eight fake releases. A good update; a broken one that must restore the compose file and the
  database and leave no key behind; an unsigned one that must be refused. Then restores: one
  without a key is refused, one with the wrong key fails and changes nothing, and one with the
  right key brings the backup's data back, with a backup taken before each.
  Automatic updates run from the schedule the installer wrote, on CI as the real systemd unit:
  outside the window, an unsigned installer, more than a patch release, a good update, and a
  broken one that is rolled back and then left alone.
  The program's `test-signing` feature accepts the test key and registry; release builds don't
  have it.
