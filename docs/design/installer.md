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
(`sovrel-install.sh`, which still writes `.env` for `init` and `upgrade`), plus the `docker`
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
| `init`, `upgrade` | The shell installer, unchanged |
| `start`, `status`, `update`, `backup`, `backup-key`, `restore`, `logs` | One task, then exit. `status` prints JSON |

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

### Differences from the planned `sovrel update`

- Migrations run when Sovrel starts, not as a step of their own.
- Rollback uses the rollback copy, not the backup. It is faster and stays inside the run.
- Automatic updates, the update policy, schedules and `sovrel rollback` after a finished update
  are not built. Nor is the IT page's record of the last update.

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
- `scripts/test-installer-update.sh`: a local registry with a throwaway signing key and four
  fake releases. A good update; a broken one that must restore the compose file and the
  database and leave no key behind; an unsigned one that must be refused. Then restores: one
  without a key is refused, one with the wrong key fails and changes nothing, and one with the
  right key brings the backup's data back, with a backup taken before each.
  The program's `test-signing` feature accepts the test key and registry; release builds don't
  have it.
