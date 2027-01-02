<!-- SPDX-FileCopyrightText: 2026 Thrainkrilleve -->
<!-- SPDX-License-Identifier: AGPL-3.0-only -->

# Bare-metal install

Status: **draft plan, 2026-12-20, with the full build plan.** Built so far: slices 1 (secrets from files), 2 (migrations as a step), 3 (listeners and per-listener trust), 4 (release verification library), 5 (shared setup), 6 (backups in Rust), 7 (release tarballs), 8 (`sovrel setup` and `sovrel doctor` on Linux) 9 (operating a Linux install, without `upgrade postgres`) and 10 (the IT page and Linux docs). Phase 0 spikes 0.1 and 0.5 are answered (see [Phase 0](#phase-0-check-the-unknowns-no-product-code)). The decisions marked **Open** wait for
the owner. It extends [IT operations](it-operations.md), which defines the host commands and the
update steps, [Installer](installer.md), which built the first of them for Docker, and
[Keeping every component current](upgrades.md).

## The goal

Run Sovrel on a plain Linux or Windows server without Docker, with the same guarantees the
Docker install has today, and make it easier to install and keep running than Alliance Auth
(see [Easier than Alliance Auth](#easier-than-alliance-auth)):

- **Signed releases only,** checked before anything runs.
- **Encrypted daily backups** to a key the server doesn't hold, with an optional offsite copy.
- **Updates that back up first, migrate as a step, check health, and roll back on failure.**
- **No component stuck on an old version,** least of all after a security fix.
- **The same `sovrel …` commands** as the Docker install, so the docs and the IT page's cheat
  sheet differ only where they must.

Docker Compose stays the default and the best-tested install. Bare metal is for operators who
don't want Docker on the box, run Sovrel next to an existing PostgreSQL, or want fewer moving
parts on a small VPS.

Not in scope: Cloudflare Workers or any serverless host (see IT operations, open question 3),
macOS, FreeBSD, and building from source on the server.

Status of the decisions: on 2026-12-20 the owner added Windows (D1) and asked for the Cloudflare
Tunnel as an install option. The other recommendations below stand unless the owner changes them.

## What makes this easier than it sounds

Sovrel is already shaped for it:

- **One binary.** The web UI is embedded (`rust-embed`) and the migrations are compiled in.
  There are no static files, no template folder and no Python.
- **No state on disk.** Add-on packages, their storage, uploads and the backup status all live in
  PostgreSQL. The app needs a database, its settings and its secrets. Nothing else.
- **Few system libraries.** `rustls` for HTTPS clients and the database, and CA certificates.
  No OpenSSL: `webauthn-rs` 0.6 uses `crypto-glue`, and `Cargo.lock` has no `openssl` crate. (The
  `Dockerfile` still installs `libssl-dev` and `libssl3`; that looks removable, as a separate
  cleanup.)
- **Releases are already signed** with keyless cosign, and the compose file already ships with a
  Sigstore bundle (`docker-compose.yml.sigstore.json`). The same release job can sign tarballs.
- **The update steps are already designed** and built once, in the installer image (PR 136 adds
  rollback after an update, automatic updates, `doctor` and `backup export`). Bare metal swaps
  "pull an image" for "unpack a release". Rollback is only a quick switch back when the update
  changed no migrations (see [Rollback](#rollback)).

## Supported hosts

| Host | Status in this plan |
|---|---|
| Debian 12 (bookworm) and 13 (trixie) | The main target. Tested on amd64; on arm64, Debian 13 is |
| Ubuntu 24.04 and 26.04 LTS | Tested on amd64. On arm64 CI only starts the program |
| Other Debian-based systems with glibc 2.36 or newer | Not tested. Setup and `sovrel doctor` say so |
| Windows Server 2022 and 2025, x64 | Tested. See [Windows](#windows) |
| Windows 10 22H2 and 11, x64 | Built for them too, but never tested. The docs must say so until a full install has been |
| Windows on arm64 | Later, once the x64 build has run for a while |
| RHEL 9/10 and its rebuilds (Rocky, Alma) | Later, if asked for. Same binary; needs `dnf` paths in setup and a test job |
| Ubuntu 22.04, Debian 11, Alpine (musl) | Not supported (glibc too old, or musl) |

**glibc baseline.** The release binary is built in a Debian bookworm builder, so it needs glibc
2.36 or newer. When the container images move to trixie (upgrades.md), the bare-metal build
stays on the bookworm builder until bookworm LTS ends (2028-06-30), so Ubuntu 24.04 (glibc 2.39)
keeps working. CI starts the binary on each supported distribution.

**Why not a static musl build:** Wasmtime and the allocator are slower on musl, and every
supported target has glibc anyway.

## Packaging

Each release adds, next to the images:

```text
sovrel-v0.7.0-linux-amd64.tar.gz
sovrel-v0.7.0-linux-arm64.tar.gz
SHA256SUMS
SHA256SUMS.sigstore.json        cosign sign-blob bundle, same workflow identity as the images
```

A tarball holds the `sovrel` binary (today's `core-api`, renamed for the host), the systemd unit
files, the Caddy and cloudflared snippets, `manual-step.txt`, `LICENSE`, `NOTICE` and an SBOM.

**Built (slice 7):** `docker/linux/Dockerfile` writes the tarball, not an image, on the bookworm
builder: `sovrel`, `sovrel-backup`, `age` and `age-keygen` (with age's licence),
`manual-step.txt`, `LICENSE`, `NOTICE` and a `VERSION` file, all owned by root, with fixed times
and order so two builds of one commit match. The unit files and snippets arrive with
`sovrel setup` (slice 8), which writes them; the SBOM is still to do. The release workflow builds
one per architecture on native runners, lists both and `install.sh` in `SHA256SUMS`, and signs
it with `cosign sign-blob`. `sovrel serve` and `sovrel --version` are new; `serve` is the same as
no command, and any other unknown word now exits 2 instead of starting the server.

**Open (D2): tarball managed by `sovrel`, or our own apt repository.**

| | Signed tarball + `sovrel` (recommended) | Our own `.deb` packages and apt repository |
|---|---|---|
| Install | One `curl` of a bootstrap script, or download + verify by hand | Add a repo and key, `apt install sovrel` |
| Updates | `sovrel update`: backup, migrate, swap, health, rollback | `apt upgrade` restarts Sovrel whenever unattended-upgrades runs, with no backup or rollback, unless the package refuses and defers to `sovrel update` |
| Rollback | Old release kept on disk; switch back, plus restore the pre-update backup when migrations ran ([Rollback](#rollback)) | `apt install sovrel=<old>`, same database problem, and dpkg has no rollback of its own |
| Same flow as Docker | Yes | No |
| Work for us | One release job | Repo hosting, a GPG key to guard, `.deb` and `.rpm` builds |

The recommendation is the tarball. A `.deb` can come later as a thin wrapper that only drops the
binary and units and leaves updates to `sovrel update`.

### Layout on disk

| Path | Holds | Owner, mode |
|---|---|---|
| `/opt/sovrel/releases/v0.7.0/` | One unpacked release | root, 0755 |
| `/opt/sovrel/current` | Symlink to the running release | root |
| `/usr/local/bin/sovrel` | Symlink to `/opt/sovrel/current/sovrel` | root |
| `/etc/sovrel/sovrel.env` | Settings that are not secret (`PUBLIC_URL`, Discord ids, thresholds) | root:sovrel, 0640 |
| `/etc/sovrel/credentials/` | One file per secret: vault keys, EVE secret, Discord secrets, tunnel token, S3 key | root, 0700; files 0600 |
| `/var/lib/sovrel/backups/` | Encrypted daily backups (`BACKUP_DIR`) | sovrel-backup, 0700 |
| `/var/lib/sovrel/state/` | `updates.log`, `last-update.json` in the installer's format, the replaced `sovrel.env` (`previous/`), rollback copies | root, 0700 |
| `/run/sovrel/caddy/`, `/run/sovrel/tunnel/` | One listening socket per edge (`sovrel.sock`, 0660) | sovrel:caddy or sovrel:sovrel-tunnel, 2750 |
| `/etc/sovrel/backup.env` | The backup job's settings (`PG*`, folders, the backup public key, S3) | root:sovrel-backup, 0640 |

The last two releases stay in `releases/`; older ones are deleted after a successful update.

## Services

### Sovrel itself

`sovrel.service` runs `sovrel serve` as the system user `sovrel`, with systemd's sandboxing:

```ini
[Service]
User=sovrel
Group=sovrel
EnvironmentFile=/etc/sovrel/sovrel.env
LoadCredential=vault-master-keys:/etc/sovrel/credentials/vault-master-keys
LoadCredential=eve-client-secret:/etc/sovrel/credentials/eve-client-secret
# … one line per secret
ExecStart=/opt/sovrel/current/sovrel serve
RuntimeDirectory=sovrel
NoNewPrivileges=yes
ProtectSystem=strict
ProtectHome=yes
PrivateTmp=yes
PrivateDevices=yes
ProtectKernelTunables=yes
ProtectKernelModules=yes
ProtectControlGroups=yes
RestrictAddressFamilies=AF_UNIX AF_INET AF_INET6
RestrictNamespaces=yes
LockPersonality=yes
SystemCallFilter=@system-service
CapabilityBoundingSet=
# Wasmtime compiles add-ons to machine code at run time, so W^X can't be enforced.
MemoryDenyWriteExecute=no
Restart=on-failure
```

Secrets reach the process through systemd credentials (`$CREDENTIALS_DIRECTORY`), not the
environment, so they don't show up in `/proc/<pid>/environ` or a crash report. **Code change:**
Sovrel reads each secret from `$CREDENTIALS_DIRECTORY/<name>` or a `<NAME>_FILE` path when set,
and falls back to the variable. Docker can use the same `_FILE` form with Compose secrets later.

### PostgreSQL

**Open (D3): who provides PostgreSQL.** Recommended: both, with the first as the default.

- **Installed by setup** (default): PostgreSQL 18 from the PostgreSQL project's own apt repository
  (`apt.postgresql.org`), which has every supported major for Debian and Ubuntu, so we're never
  stuck on the distribution's version. Setup adds the repo and its key, installs
  `postgresql-18`, and creates the database and both roles.
- **Bring your own:** an existing server or a managed one, by connection URL. Setup checks the
  major (18 or newer), creates the roles if it may, or prints the SQL for the DBA. Backups need
  `pg_dump` of the same major on the host; setup installs `postgresql-client-18`.

**No database passwords on a local install.** Sovrel and the backup job connect over the Unix
socket with `peer` authentication, mapped to the two database roles:

```text
# pg_ident.conf
sovrel   sovrel           sovrel_app
sovrel   sovrel-backup    sovrel_owner
sovrel   root             sovrel_owner      # migrations, restore, upgrades (host commands)

# pg_hba.conf, ahead of the distribution's lines
local    sovrel    sovrel_app,sovrel_owner    peer map=sovrel
```

So the app's process can only ever be `sovrel_app`, and the owner role is reachable only by root
and the backup user. No TCP listener is needed (`listen_addresses = ''`). A bring-your-own
server uses passwords from `/etc/sovrel/credentials/` as today.

The app role keeps its narrow grants; migrations run as `sovrel_owner` as a step of `update`
(below), never at the app's start. That's the change IT operations already plans for Docker
(build slice 2), so it lands once for both.

**Minor updates** (18.x) come from the apt repository like any other package (see
[Updates](#updates-and-security-fixes)).

**Major upgrades** (`sovrel upgrade postgres [MAJOR]`, `crates/core-api/src/host/pgupgrade.rs`).
The rule: **no step may lose a committed row, and every failure leaves a working database
behind.** One path does both directions; built 2026-12-21:

1. **Checks before anything stops.** The target is between the major new installs get (18) and the
   newest Sovrel is tested with (19), and in the configured apt repositories; free disk under
   `/var/lib/postgresql` is at least twice the database plus 1 GB; Sovrel's cluster is running on
   the port `DATABASE_URL` names; no old cluster is still kept from the last move. It prints the
   plan and asks, unless `-y`.
2. **Stop every writer.** Sovrel, the backup timer and the update timer stop, and it waits until
   no session is left on the database. A record in `/var/lib/sovrel/state/pg-upgrade.json` makes
   `update`, `rollback`, `restore` and `setup` refuse until the run ends. (A read-only database
   setting was the first plan; it would travel into the copy with the dump.)
3. **A backup**, encrypted as usual.
4. **Build the new cluster beside the old one**: `apt install postgresql-<MAJOR>` (an empty
   `<MAJOR>/main` the package creates is dropped), then a cluster `<MAJOR>/upgrade` on a spare
   port, set up as setup sets up `main` (`listen_addresses = ''`, the `pg_ident`/`pg_hba` blocks,
   the two roles) with the old cluster's `conf.d` files. Other settings changed in the old
   `postgresql.conf` are listed, not copied. A plain `pg_dump --create` from the newer of the two
   majors' tools is loaded with `psql -v ON_ERROR_STOP=1`; going down, `SET` lines for session
   settings the older server doesn't know are left out (they only tune the restore).
5. **Prove the copy before the switch.** For every table: the row count and the sum of md5 hashes
   of its rows (read once, in any order); the sequences; the two roles' attributes and
   memberships; owners and grants of every relation and schema; extensions; the database's owner,
   grants and settings. Rows are printed with the same `TimeZone`, `DateStyle` and float settings
   on both sides. One difference and the new cluster is dropped, Sovrel starts again on the old
   one, which was never changed.
6. **Switch and check health.** The old cluster stops, moves to the spare port and is set to
   start only by hand; the new one becomes `<MAJOR>/main` on the original port (`DATABASE_URL`
   doesn't change) and starts at boot. `SOVREL_SETUP_PG_MAJOR` in `sovrel.env` moves, and the
   unit files are written again (the backup's `pg_dump` path follows it). Sovrel starts; if it
   isn't healthy in time, the switch is undone. The timers come back and a first backup runs.
7. **Keep the old cluster** stopped until `sovrel upgrade postgres --forget-old`, which drops it
   and removes its packages. `sovrel status` and the IT page say it is kept.

**Rollback** (`--rollback`) is the same path towards the kept major: it copies today's data into
a new cluster of the kept major, compares, and only then drops the stale kept cluster and
switches. Nothing written since the upgrade is lost. If PostgreSQL won't take the dump (a newer
major's feature the older can't read), it stops before the switch and Sovrel stays as it was.

**Undoing after the switch** (a failed health check, or `--abort`): the old cluster goes back on
the original port and Sovrel starts on it first. Then the copy is compared with it: identical, it
is dropped (or, for an undone rollback, kept as the kept cluster); different, Sovrel may have
written to it, so it is kept, stopped, as `<MAJOR>/failed` for the admin to look at, and the next
move refuses until it is dropped. Files a dropped cluster leaves behind (an admin's `conf.d`
files) are moved aside, not deleted.

**Interrupted runs** (power loss, a killed terminal): `--resume` starts the copy over if it was
cut off before the switch (the old cluster is untouched), or finishes the switch; `--abort` ends
on the old cluster. Both were tested by killing the command in each stage.

Why dump and restore, not `pg_upgrade --link`: it rebuilds every page under the new major's
defaults (data checksums, collation versions), works in both directions, the Docker 17 to 18
upgrade used it, and Sovrel's database is small enough that the extra minutes don't matter (a
37 MB database moves in about 20 seconds). The Linux update job tests 18 to 19, `--rollback` to
18, and `--forget-old`.

### HTTPS: Caddy

**Open (D4): Caddy, or HTTPS built into Sovrel.** Recommended: Caddy, from its own apt repository
(Cloudsmith), as the Docker profile does today.

- Setup writes `/etc/caddy/sites/sovrel.caddy` and adds `import sites/*.caddy` to the
  Caddyfile, so an operator's other sites keep working:

    ```text
    auth.example.com {
        reverse_proxy unix//run/sovrel/caddy/sovrel.sock
    }
    ```

- Built into Sovrel (an ACME client in the binary) would remove a package, but adds certificate
  storage, renewal, HTTP/3 and OCSP to our code, and Caddy already does all of that well. Not
  recommended.
- "A proxy you already run" (nginx, Traefik) stays supported, as in the Docker guide.

### Cloudflare Tunnel

An install option on Linux and Windows, offered by setup next to Caddy, "a proxy I already run"
and "this machine only". With it, nothing listens on a public port.

- **Installs** `cloudflared` from Cloudflare's apt repository (`pkg.cloudflare.com`), or its
  Windows release (below).
- **Creates the tunnel, if asked.** Given a Cloudflare API token (Tunnel Edit, DNS Edit, Zone
  Read, as on Admin → Tunnel today) and the hostname, setup does what Admin → Tunnel does
  (`tunnel.rs`): finds the zone, creates a remotely managed tunnel, routes the hostname to
  Sovrel's tunnel listener, points DNS at it and fetches the connector token. Because this
  happens before the first start, EVE sign-in works at once, without the local-admin detour the
  Docker guide needs today. The API token is then sealed into `tunnel_config` exactly as Admin →
  Tunnel would, so later changes stay on that page.
- **Or takes a connector token** from the dashboard, for operators who made the tunnel themselves.
- **Runs the connector** as our own unit, `sovrel-cloudflared.service`, rather than
  `cloudflared service install`, so it runs as an unprivileged dynamic user with the token as a
  credential and its metrics on `127.0.0.1:20241` (`TUNNEL_METRICS_URL` for the IT page). The
  connector gets only its token: no vault key and no database access.

### Telling Caddy, the tunnel and local programs apart

In Compose each edge has its own address (`.10` Caddy, `.11` connector), and Sovrel trusts
`CF-Connecting-IP` only from the connector. On one host, every local process is `127.0.0.1`, so
trusting forwarding headers from loopback would let any local program pick its own client IP
(rate limits, audit log, the IT page's peer).

**Plan:** Sovrel listens on Unix sockets, one per edge, and trusts headers by socket, not by
address:

| Socket | Who can connect | Trusted headers |
|---|---|---|
| `/run/sovrel/caddy/sovrel.sock` | group `caddy` | `X-Forwarded-For` |
| `/run/sovrel/tunnel/sovrel.sock` | group `sovrel-tunnel` (the connector) | `CF-Connecting-IP` |
| `127.0.0.1:8080` (optional) | anything local | none |

**Code change (built, slice 3):** listeners from config
(`LISTEN=unix:/run/sovrel/caddy.sock?trust=xff,unix:/run/sovrel/tunnel.sock?trust=cf,127.0.0.1:8080?trust=none`,
`crates/core-api/src/listen.rs`), each with its own trust; axum 0.8 serves a `UnixListener`. Windows has no Unix-socket listener in
Tokio, so it uses one loopback port per edge instead (see [Windows](#windows)). **To verify:** that a remotely managed
tunnel (token from the dashboard) accepts a `unix:` origin. **Verified (spike 0.1):** it does, so
the loopback-port fallback isn't needed on Linux.

### Backups

Backups were `docker/backup/backup.sh`: `pg_dump`, a read-back check, `age` encryption to a
post-quantum recipient, the AWS CLI for S3-compatible copies, retention, a Discord notice, and
the status row for the IT page.

**Decided (D5): ported to Rust** (slice 6, `crates/backup`, the `sovrel-backup` program). The
backup image runs it, and `backup.sh`/`restore.sh` remain as names that call it. It still runs
`psql` for the status row and the restore's role checks, since bare metal ships it next to
`pg_dump`. S3 goes through `rusty-s3` (presigned requests) and `reqwest`. One upload holds at
most 5 GiB (no multipart yet); a larger backup stays local and the status says so. The options
were:

- **Port to `sovrel backup`** (recommended): `run`, `now`, `prune`, `fetch`, `health`, `list`,
  `export`, in the binary. It still runs `pg_dump`/`pg_restore` (they must match the server's
  major) and the `age` program (the Rust `age` crate can't do post-quantum recipients yet). S3 goes
  through a Rust client, so the AWS CLI isn't needed. Windows becomes possible later. The Docker
  backup image can switch to the same code, which leaves one implementation to test.
- **Run `backup.sh` on the host:** quicker to ship, but needs the AWS CLI (large, Python-based or
  a 200 MB bundle) and `age` 1.4 on the host, and keeps two runtimes for one job.

Either way it runs as `sovrel-backup.service` with a `sovrel-backup.timer` (daily at
`BACKUP_HOUR`, `Persistent=true` so a missed run happens at boot), as its own user, writing only
to `/var/lib/sovrel/backups`. The app's user can't read backups.

`age` 1.4 isn't in Debian or Ubuntu yet (trixie has 1.2), so the release tarball carries the
official `age` and `age-keygen` binaries for its platform. The build pins their SHA-256 and
checks each download's Sigsum proof against age's published keys (age's `SIGSUM.md`).
`sovrel doctor` checks the version.

## Windows

Same design as Linux; what differs is below. Built for Windows Server 2022/2025 and Windows 10 22H2/11, x64; tested
on the two Server versions only.

### Files and accounts

| Path | Holds | Access |
|---|---|---|
| `C:\Program Files\Sovrel\releases\v0.7.0\` | One unpacked release: `sovrel.exe`, `age.exe`, `age-keygen.exe` | Administrators write, everyone read; `sovrel service install` also grants `NT SERVICE\Sovrel` and `NT SERVICE\SovrelBackup` read and execute on the files already there (an inheritable ACE on the folder does not reach them) |
| `C:\ProgramData\Sovrel\sovrel.env` | Sovrel's settings that are not secret | Administrators, SYSTEM, `NT SERVICE\Sovrel` read |
| `C:\ProgramData\Sovrel\backup.env` | The backup's settings | Administrators, SYSTEM, `NT SERVICE\SovrelBackup` read |
| `C:\ProgramData\Sovrel\credentials\sovrel\`, `credentials\backup\` | One file per secret, a folder per service | Administrators, SYSTEM, and that folder's service, read |
| `C:\ProgramData\Sovrel\credentials\tunnel\`, `tunnel\` | The connector token; cloudflared's log | Administrators, SYSTEM, `NT SERVICE\SovrelTunnel` (read; modify) |
| `C:\ProgramData\Sovrel\credentials\postgres\`, `downloads\` | The PostgreSQL superuser's password (when setup installed it); vendor files while setup runs them | Administrators, SYSTEM |
| `C:\ProgramData\Sovrel\caddy\`, `caddy\data\` | The Caddyfile; Caddy's certificates and log | Administrators, SYSTEM, `NT SERVICE\SovrelCaddy` (read; modify) |
| `C:\Program Files\Sovrel\components\<name>-<version>\` | `caddy.exe`, `cloudflared.exe` | As the releases |
| `C:\ProgramData\Sovrel\backups\`, `backup-state\` | Encrypted backups, the backup's status | Administrators, SYSTEM, `NT SERVICE\SovrelBackup` modify |
| `C:\ProgramData\Sovrel\logs\` | Daily log files, 14 days | Administrators, SYSTEM, both services modify |
| `C:\ProgramData\Sovrel\state\` | Update log, rollback copies | Administrators, SYSTEM |

These ACLs are set explicitly (inheritance off, nobody else), since `ProgramData` is readable by
every user by default. A folder per service, rather than one folder with an ACL per file, keeps
the secrets loader simple: each service's `CREDENTIALS_DIRECTORY` holds only files it may read.
**Built (slice 12):** `crates/winsvc` holds the layout as SDDL, with the service SIDs computed
from the names (`S-1-5-80-` and the SHA-1 of the upper-case name), and `sovrel service install`
applies it.

### Services

- **Sovrel** is a native Windows service: `sovrel.exe serve` talks to the service manager itself
  (the `windows-service` crate), so there is no NSSM or WinSW. It logs on as
  `NT AUTHORITY\LocalService` (no password). Its SID type is unrestricted, so the process token
  also carries `NT SERVICE\Sovrel`, and the ACLs above grant that SID rather than LocalService.
- **SovrelBackup** is a second service that logs on as the same `LocalService` account, with
  `NT SERVICE\SovrelBackup` on its token, and wakes at `BACKUP_HOUR` like the Docker backup
  container. A Windows service is simpler to keep least-privileged than a Task Scheduler job.
  `LocalService` already has a profile, so the first start does not copy `C:\Users\Default`.
- **Automatic updates** (when the policy is on) are an hourly Task Scheduler task that runs
  `sovrel update auto` as SYSTEM. It checks the policy and window itself (see
  [Automatic updates](#automatic-updates)).
- **Logs** go to the Windows Event Log (start, stop, errors) and to rolling files in `logs\`;
  `sovrel logs` reads the files.

**Built (slice 12), `crates/winsvc`:** shared by `sovrel.exe serve --service` and
`sovrel-backup.exe service`.
- **Registering:** `sovrel service install` creates `C:\ProgramData\Sovrel` with the ACLs above
  (keeping what's there) and registers or updates both services to run
  `C:\Program Files\Sovrel\current\…`. The service manager follows that junction, so a later
  update only has to repoint `current` and restart. Both services log on as
  `NT AUTHORITY\LocalService` with an empty password; a re-install moves an existing service
  that had a different account. Install also grants Users and the two service SIDs read and
  execute on every file of the install tree (the grant has to touch the files, because the zip
  is unpacked first). Users get no write. That repairs an install whose release still has the
  temp folder's private ACL. It sets each service SID type to unrestricted, and re-applies
  the folder ACLs to files already inside. They start
  automatically (delayed), and the service manager restarts them 5 s after a failure (twice,
  then every 60 s; the count resets after a day), including when the program stops with an
  error rather than crashing. `sovrel service remove` stops and removes them and keeps the
  data. Setup (slice 13) calls the same code.
- **Settings:** the service manager passes none, so each service reads its own file
  (`sovrel.env`, `backup.env`), always points `CREDENTIALS_DIRECTORY` at its credentials
  folder, and puts its own folder (for `age.exe`) and `SOVREL_PATH` (PostgreSQL's tools)
  before `PATH`. The backup's folders default to `backups\` and `backup-state\`.
  `PGPASSFILE` defaults to `credentials\backup\pgpass`. A machine-wide `PGPASSWORD` is
  dropped unless the settings file set it: libpq would otherwise skip the password file.
- **Stopping:** a stop or shutdown makes Sovrel take no new connections and gives open ones up to
  10 s; background jobs get 5 s. The backup service ends at once; a backup it cut short is taken
  at the next start, as the daemon already does when the newest daily backup is over a day old.
  If the backup daemon thread panics or exits, the service stops with an error so the service
  manager can restart it.
- **Logs:** standard output and error (so the log lines, and a panic's message) go to
  `logs\sovrel-<day>.log` or `logs\backup-<day>.log`, a new file each UTC day, 14 kept. Each
  service may create files in `logs\`; each log file is readable and writable by its own
  service only. Start, stop and failure also go to the Application log under the sources
  `Sovrel` and `SovrelBackup`, registered with .NET's generic message file so Event Viewer
  shows the text.
- **Edges:** nothing new: `LISTEN` already takes one loopback port per edge with its own trust
  (slice 3). Setup writes it.
- **CI** runs `scripts/test-windows-services.ps1` on GitHub's Windows Server 2022 and 2025
  runners: the release installed in `C:\Program Files\Sovrel`, both services registered
  (twice, and again after a switch to LocalSystem) to run `current\` as
  `NT AUTHORITY\LocalService` with unrestricted SID type, Sovrel started to `--health`, its
  log file and events; killed and restarted by the service manager; stopped cleanly;
  SovrelBackup took a backup that decrypts and lists; a normal user (a network logon,
  impersonated) could read the release and none of the settings, credentials, backups or logs;
  `service remove` kept the data.

### Updates and rollback

Each release has its own folder, so nothing running is overwritten. `sovrel update` stages the new
folder, stops the service, points the `current` junction at the new release, starts it and
checks health. The services keep running `current\…`, as Linux runs `/opt/sovrel/current`. The
same steps and the same [rollback](#rollback) rules as Linux otherwise: pointing `current` back
is enough only when no migrations ran.

### PostgreSQL

- **Installed by setup:** the EDB installer, which is the Windows download the PostgreSQL project
  lists, run unattended for major 18, listening on `127.0.0.1` only. Or bring your own.
- **Sign-in (decided 2026-12-21): a random password per role**, over `127.0.0.1` with
  `scram-sha-256`: `sovrel_app`'s in `credentials\sovrel\database-url`, `sovrel_owner`'s in
  `credentials\backup\pgpass`. The first plan was SSPI with no passwords (experiment 0.2). It
  worked while each service had a virtual account, but both now log on as `LocalService`, and
  SSPI presents the logon account, not the service SID. The two services would then look the
  same to PostgreSQL, and so would any other LocalService process. This follows from how SSPI
  works; it wasn't tried. The files' ACLs name the service SIDs, so they keep the two apart.
- **Administrators' commands** (`migrate` in setup, `admin`, `mfa-reset`, `superadmin`) read
  `sovrel_owner`'s password from `credentials\backup\pgpass`, which only Administrators and the
  backup service can.
- **Minor updates:** Windows has no `unattended-upgrades`, so `sovrel` takes this job: `sovrel
  components update` (run by the update task in its window, or by hand) backs up, then runs the
  newer EDB installer for the same major.
- **Major upgrades:** `sovrel upgrade postgres` installs the new major beside the old one on
  another port, dumps and restores, swaps ports, and keeps the old one stopped until
  `--forget-old`. Same shape as Linux, and the same code decides (`pgmove.rs`). There is one
  server per major, so a rollback copies into the kept server, whose old copy is dropped only
  once Sovrel runs there again. A server setup didn't install, or one that holds other
  databases, isn't moved.

### Caddy and the tunnel

- **Caddy:** the official `caddy.exe`, as the service `SovrelCaddy`, with a Caddyfile of its own.
  Its admin port is off, since any local program could change the configuration through it, so a
  config change restarts the service instead of running `caddy reload`. Setup opens ports 80 and
  443 (and UDP 443, for HTTP/3) for `caddy.exe` in Windows Firewall only when Caddy is chosen.
- **cloudflared:** the official Windows release, as the service `SovrelTunnel` with the token
  file and the metrics address, set up as on Linux (tunnel created by setup, or a connector
  token). Both services log on as `LocalService` with their own service SID, like Sovrel's.
- **Updates for both** come from `sovrel components update`, which moves them to the versions the
  Sovrel release names, each checked against the SHA-256 in that release. With the tunnel option, cloudflared's own
  self-updater never runs on Windows (experiment 0.4), so only one thing moves it.

### Setup on Windows (built, slice 13)

`crates/core-api/src/host/`: `flow.rs` holds what both systems share (options, questions, plan,
the Cloudflare API), `setup.rs` the Linux steps and `win.rs` the Windows ones.

- **Order:** folders and services, PostgreSQL, secrets and settings, the schema, the tunnel or
  Caddy, start and first backup, `doctor`. A run that stops is continued by running it again.
- **Downloads** are fixed versions with their SHA-256 in `win.rs`, checked in a folder only
  Administrators can write to. `SOVREL_DOWNLOADS=<folder>` takes them from a folder instead,
  for a server without internet access.
- **An existing PostgreSQL 18** is used when `SOVREL_POSTGRES_PASSWORD` gives its `postgres`
  password for the run. Setup then adds the roles and database, stores no superuser password
  and changes none of the server's settings.
- **Repair** puts back permissions, services, the roles' passwords and the firewall rules. It
  asks nothing and changes no secret.
- **Removal:** `sovrel service remove` removes Sovrel's services and firewall rules.
  `C:\ProgramData\Sovrel` and PostgreSQL stay; setup brings the install back.
- **CI** runs `scripts/test-windows-setup.ps1` on Windows Server 2022 (Caddy) and 2025 (tunnel).

### Operating it on Windows (built, slice 14)

The rules are the same code on both systems: `ops.rs`, `update.rs`, `release.rs` and `pgmove.rs`.
What differs is in `osunix.rs` and `pgupgrade.rs` for Linux, and in `winops.rs`, `winpg.rs` and
`wincomp.rs` for Windows.

- **Switching a release** changes the target of the `current` junction in one step, so there is
  no moment without it. The new release then registers the services itself, as its version
  expects them. While an update runs, the Sovrel service is disabled: the service manager could
  otherwise restart a crashed one in the middle of a restore.
- **Backups during an update** run `sovrel-backup.exe now` with the backup service's settings
  and credentials. Backup keys (the operator's, and the one-run key of the rollback copy) go to
  `age` on its standard input and never to disk, on Linux too.
- **Putting a database back** needs PostgreSQL's `postgres` user, so an update checks that it can
  sign in before anything stops. For a server setup didn't install, give the password in
  `SOVREL_POSTGRES_PASSWORD`, or keep it in `credentials\postgres\existing-server-password` for
  automatic updates.
- **Automatic updates** are the task `\Sovrel\Update` in Task Scheduler: hourly, as SYSTEM, up to
  15 minutes late. Its output goes to `logs\update-<day>.log` (`sovrel logs --update`).
- **`sovrel components update`** also runs after each finished `sovrel update`, and at each
  scheduled check inside the window. A Caddy or cloudflared that doesn't stay up is replaced by
  the one before. What failed isn't tried again by itself; `sovrel components update` does.
- **CI** runs `scripts/test-windows-update.ps1` on Windows Server 2025: the Linux update test's
  cases, an older PostgreSQL and Caddy brought up to date, the scheduled task itself, and an
  upgrade to PostgreSQL 19 killed half-way and undone.

### The IT page and docs on Windows (built, slice 15)

- **Install kind.** The Windows services set `SOVREL_INSTALL=windows` themselves, so an older
  settings file needs no change. The IT page's cheat sheet, System Health and the server's hints
  then name commands for an administrator PowerShell. Telemetry still says `bare-metal`: the
  report's fields and values stay the ones it documents.
- **`sovrel backup`** (Linux too) backs up now. It was `systemctl start sovrel-backup.service` on
  Linux, and nothing on Windows.
- **Docs.** `docs/wiki/Windows.md` (with de/ru/zh drafts), built like the Linux page, plus the
  SmartScreen warning (D8), `sovrel components`, and removal.

### Telling the edges apart

Tokio has no Unix-socket listener on Windows. Sovrel listens on one loopback port per edge, each
with its own trust: `127.0.0.1:8080` (local, trusts nothing), `:8081` (Caddy, trusts
`X-Forwarded-For`), `:8082` (tunnel, trusts `CF-Connecting-IP`). With `--port`, the edges are the
next two ports. Any local program could connect
to `:8082` and claim a client address. On a single-purpose server that's acceptable, and the
install guide says so.

### Building it

`x86_64-pc-windows-msvc` on GitHub's Windows runners. Wasmtime supports Windows x64. There's no
OpenSSL to build, so no Perl or NASM in CI: `aws-lc-sys` links its prebuilt NASM objects when
NASM isn't installed. CI installs the zip on Windows Server 2022 and 2025 and runs the same install,
backup, restore and update test as Linux.

**Open (D8): code signing.** An unsigned `sovrel.exe` downloaded from the internet gets a
SmartScreen warning ("Windows protected your PC") and some antivirus suspicion. Sigstore proves
the file is ours to `sovrel` itself, but Windows doesn't read it. Options: Authenticode through
Azure Artifact Signing (a monthly fee, identity checked by Microsoft), a bought certificate
(yearly, more), or ship unsigned and document the warning. Recommended: Azure Artifact Signing
if the owner qualifies, otherwise unsigned at first.

## The `sovrel` commands on bare metal

The command list is IT operations' table. What changes underneath:

The "Docker install" column is the installer image as of PR 136 (open). Bare metal keeps its
command names, so the docs and the IT page's cheat sheet differ only in the prefix.

| Command | Docker install (installer image) | Bare metal |
|---|---|---|
| `setup` (new, bare metal only) | `init` | Below |
| `status` | Built: services + newest backup, JSON | `systemctl` + backup status + package versions |
| `logs` | Built: `docker compose logs` | `journalctl -u sovrel`; Windows: the log files |
| `components update` (new) | Not needed: images are pinned per release | Windows only: PostgreSQL minor, Caddy, cloudflared. Linux leaves this to apt |
| `backup`, `backup list`, `backup export`, `backup-key`, `restore` | Built, through the backup container | `sovrel backup …` / `restore` in-process, as root |
| `update` | Built: pull, verify, recreate changed services | Unpack a release, migrate, switch, restart |
| `rollback` | Built: once, after a finished update; restores the backup when migrations changed | Same rules ([Rollback](#rollback)) |
| `update policy`, `update auto` | Built: writes the schedule for the operator to install | Same names and split; registers the schedule itself ([Automatic updates](#automatic-updates)) |
| `upgrade postgres` | Planned | `pg_upgradecluster --method=dump`; Windows: side by side |
| `doctor` | Built: settings, services, health, disks, backups, clock, image signatures | The same checks, plus unit files matching the release, sandbox settings, socket permissions, apt repos, package versions, glibc |

### `sovrel setup`

Started by one line, served from the GitHub release (`releases/latest/download/…`), so there's no
new domain to trust:

```bash
curl -fsSL https://github.com/Thrainkrilleve/Sovrel/releases/latest/download/install.sh | sudo sh
```

```powershell
# PowerShell, as Administrator
irm https://github.com/Thrainkrilleve/Sovrel/releases/latest/download/install.ps1 | iex
```

Either script can be downloaded and read first. It downloads the release for this machine,
verifies `SHA256SUMS` against its Sigstore bundle, unpacks it, and hands over to `sovrel setup`.

**Built for Linux (slice 7), `docker/linux/install.sh`:** it checks the architecture and glibc
before downloading anything, and refuses root-less runs except `--dry-run`. The Sigstore check
needs `cosign` (3 or newer) on the host, with the same identity rule as `release-verify`; without
it the script says so and relies on HTTPS from GitHub (`SOVREL_REQUIRE_SIGNATURE=1` makes it
refuse instead). Either way the tarball must match `SHA256SUMS`, and every entry must sit in its
one top folder. It never replaces an install: once `/opt/sovrel/current` points at another
release, it sends the operator to `sovrel update`. A release without `sovrel setup` (until slice
8) stops after unpacking and says so. From slice 8 it hands over to `sovrel setup`.
**Built for Windows (slice 11), `packaging/windows/install.ps1`:** the same rules for 64-bit
Windows 10 22H2, Windows 11 and Windows Server 2022 or newer, run as Administrator (or
`-DryRun`). It checks `SHA256SUMS` with `cosign` when that is installed, the zip against
`SHA256SUMS`, and that every entry sits in its one top folder; unpacks into
`C:\Program Files\Sovrel\releases\<version>`, points the `current` junction at it and puts
that on the system PATH. A same-drive move out of the installer's temp folder would keep that
folder's private ACL, so the unpacked release is reset to inherit this folder: Users can read
and run it, and only Administrators can write. Under `irm … | iex` it runs in its own scope, so
nothing it sets stays in the administrator's session. From slice 13 it hands over to
`sovrel setup`; before that it stopped after unpacking.

**The Windows zip (slice 11), `packaging/windows/build.ps1`:** built natively on a Windows runner
(`x86_64-pc-windows-msvc`, `cargo auditable`). It holds `sovrel.exe`, `sovrel-backup.exe`, the
official `age.exe` and `age-keygen.exe` (v1.4.0, hash pinned and Sigsum proof checked as in the
Linux build), the licences, `manual-step.txt` and `VERSION`. Entries are sorted and carry the
commit's time. Not Authenticode-signed (D8), so SmartScreen may warn; its hash is in the signed
`SHA256SUMS`. CI (`scripts/test-windows-zip.ps1`) runs `install.ps1` against a local copy of the
release on Windows Server 2022 and 2025, checks it refuses a bad hash, an entry outside the
folder and a second install over another release, then migrates PostgreSQL 18 (EnterpriseDB's
binaries, hash pinned), starts `sovrel serve` and waits for `--health`.

Setup offers the same three ways in as the installer image: menus in the terminal, the browser
page on `localhost` (with its token link), or flags for scripts. Then setup, as root or
Administrator:

1. **Checks** the distribution, glibc, systemd, architecture, free disk, the clock, and that
   ports 80/443 are free if Caddy is chosen. Refuses to run over a Docker install of Sovrel on
   the same host unless told to migrate it (below).
2. **Asks** the same questions as the installer image's `init` (public URL, EVE app, HTTPS path:
   Cloudflare Tunnel, Caddy, own proxy or local only; Discord; backup offsite), or reads them
   from flags. For the EVE app it shows the exact callback URL and scope list to paste on
   developers.eveonline.com, with a copy button on the page.
3. **Shows the plan:** every apt repo, package, user, file and unit it will add. `--dry-run`
   stops here and prints the commands.
4. **Installs** the vendor repositories and packages, creates the users, the folders, the
   PostgreSQL cluster, roles and `pg_ident`/`pg_hba` lines, writes `sovrel.env` and the
   credentials, installs the units (services on Windows). With the tunnel option, it creates the
   tunnel and DNS record, or takes the connector token.
5. **Generates** the vault key, the backup key pair (secret shown once, never written), and the
   one-time setup link, exactly as `init` does.
6. **Starts** Sovrel, waits for health, takes the first backup, runs `sovrel doctor` and shows
   its checks, and prints the setup link. Signing in through it with EVE makes that character
   superadmin.

Setup is safe to run again: it fixes drift (a missing unit, a wrong permission) and changes
nothing it doesn't own.

**Built for Linux (slice 8), `crates/core-api/src/host/`:** `sovrel setup` and `sovrel doctor`
are commands of the `sovrel` binary, using `crates/setup` for the questions, secrets and texts
the installer image also uses. What changed from the plan above, and what it does exactly:

- **Ways in.** Questions in the terminal (secrets hidden), flags or the same environment
  variables `init` reads (`sovrel setup --help`), or `--web`: a page on `127.0.0.1` only, opened
  by a token link that becomes a cookie, refusing other `Host` names and cross-site posts. From
  another computer: `ssh -L 9000:127.0.0.1:9000 <host>`. `install.sh` hands setup the terminal
  (`/dev/tty`) when it runs as `curl … | sudo sh`, and passes on any option it doesn't know
  itself, so a scripted install is one line: `curl … | sudo sh -s -- --https caddy --public-url
  https://auth.example.com --yes` (with `EVE_CLIENT_ID` and `EVE_CLIENT_SECRET` in the
  environment). `--yes` asks nothing: optional answers stay empty and defaults apply. Discord and the off-site copy aren't asked;
  `backup.env` has the `BACKUP_S3_*` lines ready to fill in.
- **Credentials must work.** Before anything changes, setup starts a throwaway unit with one
  `LoadCredential=` and checks it arrives. systemd builds a service's credentials folder in a
  private mount namespace and relies on `/` being a shared mount to make it visible; inside a
  container whose root isn't shared (plain Docker; possibly some LXC setups) the service would
  start with `CREDENTIALS_DIRECTORY` pointing at nothing. Setup refuses there and says why. The
  test containers run `mount --make-rshared /` before systemd, as a real host has it.
- **Plan first.** Every run prints its plan (repositories with their key fingerprints, packages,
  users, files, units). `--dry-run` stops there; otherwise it asks before changing anything,
  unless `--yes`.
- **Vendor keys ship in the binary.** The PostgreSQL, Caddy and Cloudflare apt keys are in
  `host/keys/` and checked against pinned fingerprints before they're written (`host/pgp.rs`).
  PostgreSQL and Caddy publish theirs; Cloudflare doesn't, so its pin is the key
  `pkg.cloudflare.com` serves (2025 key, `CC94 B39C 77AE 7342 A68B 8962 8A68 2D30 8D4E 5E73`).
  A repository the host already has (for example apt.postgresql.org with its own key file) is
  used as it is, since two entries with different keys make apt refuse both.
- **One folder per edge socket.** The sockets are `/run/sovrel/caddy/sovrel.sock` and
  `/run/sovrel/tunnel/sovrel.sock`, each in a setgid folder (2750) whose group is that edge's, so
  Caddy can't reach the tunnel's socket (and claim a `CF-Connecting-IP`), nor the connector
  Caddy's. The unit makes the folder (`ExecStartPre=+install -d …`); Sovrel binds the socket
  0660. `127.0.0.1:<port>` stays on for health checks and local use, trusting no header (or
  `X-Forwarded-For` with "a proxy I already run", which reaches Sovrel there).
- **The connector** runs as the system user `sovrel-tunnel`, not a dynamic user, because the
  socket folder's group must exist before it starts. Its token is a systemd credential
  (`run --token-file %d/tunnel-token`). With an API token, setup creates the tunnel as Admin → Tunnel does and
  stores it there, so the page manages it later; with a dashboard token, `TUNNEL_CONNECTOR=external`.
  With neither, the connector waits until `sovrel setup --tunnel-token …` (or
  `--cloudflare-api-token …`) adds one.
- **PostgreSQL.** The cluster's port comes from `pg_lsclusters`, so a host with another
  PostgreSQL keeps it. `listen_addresses = ''` is set only on a cluster setup created (recorded
  in `/var/lib/sovrel/state`). The `pg_hba`/`pg_ident` lines sit between `# BEGIN sovrel` and
  `# END sovrel` markers and are put back on every run.
- **Running it again** reads `sovrel.env` and repairs: no questions, no new secret; units,
  folders, owners, modes and PostgreSQL's lines are put back. Changing an answer is an edit to
  `sovrel.env` (or, for the tunnel, a flag).
- **`sovrel doctor`** (bare metal) checks the release link, the distribution and glibc, the
  settings' and credentials' owners and modes, the units (running, enabled), health, the edge's
  socket, the newest backup's age, the clock and free disk. Any failure exits 1.
- **Tests.** Unit tests for the files it writes, the key check and the answers;
  `scripts/test-linux-setup.sh` runs real installs in containers with systemd on Debian 12/13
  and Ubuntu 24.04/26.04, one HTTPS choice each, then a repair run; CI also runs it on the
  GitHub Ubuntu runner itself, which already has PostgreSQL 16.
- **Not in this slice:** bring-your-own PostgreSQL (D3's second option), restoring a Docker
  install's backup onto a new host (`--restore`, see
  [Moving between Docker and bare metal](#moving-between-docker-and-bare-metal)), Windows, and
  the update, rollback and logs commands (slice 9).

**Built for Linux (slice 9), `crates/core-api/src/host/{release,ops,update}.rs`:** `sovrel update`,
`update policy`, `update auto`, `rollback`, `restore`, `status` and `logs`, as designed below,
with these choices:

- **Finding a release.** `SHA256SUMS` from `…/releases/latest/download/` (or
  `…/download/<tag>/`), checked against its Sigstore bundle with the built-in trusted root
  (`release-verify`); a tag signature must name the version the list holds. The version comes
  from the signed list. The tarball must match its hash before it is unpacked into
  `releases/<version>/`, marked with that hash so `update auto` can hand a staged release to its
  own binary without downloading it again. `SOVREL_RELEASES_URL` points at another server laid
  out the same way; only a test build (`--features core-api/test-unsigned`) accepts an unsigned
  list from it.
- **A manual step** (`manual-step.txt` in the new tarball) stops the update and shows the step;
  `update auto` tells Discord once instead.
- **The run.** A backup (`sovrel-backup.service`, so the offsite copy too), then the rollback
  copy (`pg_dump` encrypted to a key made for the run, the key in `/dev/shm`), always, as the
  installer does. Sovrel stops, the new binary migrates as `sovrel_owner`, `current` switches in
  one rename, and the new binary's `sovrel setup --units` writes the unit files it expects. The
  health check gives up after three minutes or three restarts by systemd.
- **Rollback in the run, and `rollback` later.** A database restore puts the database aside
  (renamed), restores the dump whole with `pg_restore --create` as `postgres`, and drops the
  old one only once that worked; on failure it is renamed back. Restoring whole means tables a
  newer release added go too, which `pg_restore --clean` would leave behind. `rollback` needs
  the backup secret key when it restores (`--key-file`, or pasted in the terminal into a file in
  `/dev/shm`). If the old release then fails to start, the new one is put back.
- **Records.** `last-update.json` and `updates.log` in `/var/lib/sovrel/state`, and
  `system_config` 'update.last' in the installer's shape (shared now: `sovrel_setup::updates`),
  so the IT page reads both kinds of install the same way. `update policy` saves
  `update-policy.json` there and writes and enables `sovrel-update.timer` (hourly, up to 15
  minutes late at random). Two releases stay on disk.
- **`restore`** lists the backups, or backs up the database as it is now and restores one,
  then migrates it with the current release (an older backup can be behind).
- **`sovrel doctor`** also checks the unit files against what the running release writes, the
  last update, and that the update timer matches the policy.
- **Tests.** `scripts/test-linux-update.sh` builds two test releases from the tree (the second
  with one extra migration), makes a broken third and a renamed fourth, serves them as GitHub
  does, and runs: a failing update (rolled back in the run, data intact), a migrating update and
  its rollback (the backup restored, later writes gone, the role rules intact), an update without
  migrations and its rollback (nothing lost), a restore round trip, and `update auto` outside and
  inside its window. CI runs it on amd64.
- **Not in this slice:** `upgrade postgres` (PostgreSQL 18 to 19 and back). It touches every
  place that assumes 18 (the package names, the backup unit's `PATH`, the doctor) and nothing
  needs it before PostgreSQL 18 nears its end; it gets a slice of its own.

**Built for Linux (slice 10):** the IT page and the docs.

- **Install kind.** `SOVREL_INSTALL` says which install a process runs in: the Sovrel image
  sets `docker`, the unit `sovrel setup` writes sets `bare-metal`, anything else is `other`
  (`crates/core-api/src/install.rs`). The IT page shows it with the build (Linux tarballs now
  carry the commit and `SOVREL_BUILD=release` from the release workflow), System Health's
  warnings and the server's other hints (backup log, tunnel restart, migrations, rollback, the
  setup link) name the commands of that install, and telemetry sends it (report schema 2; the
  receiver takes schema 1 and 2, and needs its `install` column before a release sends it).
- **The cheat sheet** (`web/src/lib/hostCommands.ts`) has a Docker list and a bare-metal list;
  `other` gets Docker's. `npm test` in `web/` checks that a Linux install never shows a Docker
  command and that each list holds the commands it must.
- **Account commands as root.** `sovrel admin`, `mfa-reset` and `superadmin` run by root on a
  Linux install take the database as `sovrel_owner` over the socket, the vault key's credential
  file and `PUBLIC_URL` from the install, as `sovrel update` does; with `DATABASE_URL` given,
  nothing changes.
- **Docs.** `docs/wiki/Linux.md` (with de/ru/zh drafts): install, where things are, everyday
  commands, updates, backups, settings, and the move from Docker (a backup, the old vault key
  in place of the new one, `sovrel restore`, then DNS or the tunnel token). Requirements,
  Installation, Home and Server Health link to it.
- **Found on the way:** two backups within one second got the same file name, so the second
  replaced the first and `sovrel restore` saw no new backup. `backup_now` now waits for the
  next second.

### `sovrel update`

The steps of IT operations, with these differences:

1. **Check:** as designed, plus `manual-step.txt` from the new tarball.
2. **Verify:** download the tarball and `SHA256SUMS`, check the Sigstore bundle against the
   release workflow's identity, then the tarball's hash.
3. **Back up**, and wait for the offsite copy.
4. **Stage:** unpack into `releases/<new>/`. Nothing running has changed yet.
5. **Rollback copy:** as the installer does today (`pg_dump` encrypted to a throwaway key in
   `/dev/shm`), only when the new release adds migrations.
6. **Migrate** with the new binary, as `sovrel_owner`. This needs a new rule for migrations: the
   old release must keep working on the new schema (add, don't rename or drop in the same
   release), so the old process can keep serving for those seconds. That rule isn't written down
   today. Until it is, update stops the old process before migrating, which costs a little more
   downtime and changes nothing else. A release that can't follow the rule carries a manual step.
7. **Swap** `current` to the new release, update unit files if they changed
   (`systemctl daemon-reload`), restart `sovrel` and the backup timer.
8. **Health:** `/api/v1/health` within a few minutes, no start-up error in the journal.
9. **On failure:** stop the new process; if migrations ran, restore the rollback copy first
   (the old binary refuses to start on a schema it doesn't know); then point `current` back and
   start the old release.
10. **Record** the result as PR 136 does: `last-update.json` in `state/` and the same record in
    `system_config` ('update.last', the `LastUpdate` shape in `installer_update.rs`), so the IT
    page reads both kinds of install the same way. `recreated` lists the services restarted. Then
    `updates.log` and Discord.

Downtime is one process restart, a few seconds. Rollback within a run doesn't download anything.

### Rollback

Today Sovrel runs `sqlx::migrate!` at every start (`main.rs`), and sqlx refuses to start when the
database has migrations the binary doesn't know. So after any update that changed the database,
the old binary won't start on it. That makes two cases:

- **No migrations changed:** switch `current` (or the Windows service path) back and restart.
  Seconds, no data lost.
- **Migrations changed:** restore the backup taken at step 3, as PR 136's `rollback` does for
  Docker: a backup of the database as it is now first, then the restore, then the old release.
  Everything written since the update is lost, and `rollback` says so, with the update's age,
  before it asks.

`sovrel rollback` undoes the last finished update, once, with the installer's rules. Slice 2
keeps this behaviour on purpose: an app that refuses a newer schema with a clear message
("this database is from v0.8.0; restore the pre-update backup or update") is safer than one
that guesses. Letting an old release run on a newer schema would need the migration rule in
step 6 to be written down and enforced in CI first; that's a later choice, not part of this plan.

### Automatic updates

The same names and split as PR 136:

- `sovrel update policy off|patch|all [--window HH:MM-HH:MM]` saves `UPDATE_POLICY` and
  `UPDATE_WINDOW` (UTC). On bare metal it runs on the host as root, so it registers the schedule
  itself: a `sovrel-update.timer` (hourly) on Linux, a Task Scheduler task on Windows. That's the
  one difference from Docker, where a container can only print the command.
- **`sovrel update auto`** is what the schedule runs. It stops when the policy is off, outside
  the window, before one update has finished by hand, or when
  [the IT page's switch](it-operations.md#the-switch-on-the-it-page) is off. Otherwise it finds the newer release
  the policy allows, downloads and verifies its `SHA256SUMS` bundle and tarball, stages it, and
  runs the **new** release's `sovrel update --auto`, so the newest code drives the update, as the
  newer installer image does on Docker.
- **`sovrel update --auto`** is the inner step: the update itself, stopping for anything that
  needs a person (a manual step, a required new setting) and telling Discord once per release. It
  leaves alone a release that failed here or was rolled back by hand, as on Docker.

## Easier than Alliance Auth

The bar is Alliance Auth's own bare-metal guide
([installation](https://allianceauth.readthedocs.io/en/v5.1.0/installation/allianceauth.html),
v5.1.0, checked 2026-12-20): six parts of commands (dependencies, database setup, the Auth
install, services, web server, updating), for Ubuntu 22.04/24.04 and CentOS Stream 9/10. Windows
isn't mentioned.

| | Alliance Auth | Sovrel bare metal (this plan) |
|---|---|---|
| Systems | Ubuntu 22.04/24.04, CentOS Stream 9/10 | Debian, Ubuntu, Windows |
| Start | Read the guide, run its commands in order | One line, then answer the questions |
| Software to install by hand | Python 3.12 (a PPA on Ubuntu), MariaDB, Redis, build tools, Supervisor, Gunicorn, nginx or Apache | None. Setup installs PostgreSQL, and Caddy or cloudflared if chosen |
| Database | Create user and database, grants, time zones, `mysql_secure_installation` | Done by setup, no password to choose |
| Settings | Edit `local.py` by hand: URL, database, EVE app, email | Answers written for you; secrets generated |
| First admin | `manage.py createsuperuser` | Sign in with EVE through the setup link |
| Running processes | Gunicorn, Celery workers and Celery beat under Supervisor, plus Redis | One service, plus the backup service |
| HTTPS | A separate nginx or Apache guide, certificates on your own | Tunnel or Caddy picked in setup, working at the end of it |
| Backups | Not part of the install | Encrypted daily backups from the first start |
| Updates | `pip install -U`, `allianceauth update`, `migrate`, `collectstatic`, `supervisorctl restart` | `sovrel update`: verify, back up, migrate, health check, roll back on failure. Or automatic |
| Checking it's right | `manage.py check` | `sovrel doctor`, and the IT page |

What makes the difference, and must stay true while this is built:

- **Nothing to edit by hand** on a normal install. Every setting has a question, a flag, or a
  safe default. `sovrel.env` exists for later changes, not for the install.
- **Every failure says what to do next,** in the terminal and on the page: a port in use, the
  clock off, a callback URL that doesn't match, a DNS record already there.
- **Safe to run again.** Setup and `doctor` repair rather than refuse.
- **A test:** a fresh Debian, Ubuntu and Windows VM go from nothing to a signed-in superadmin
  with no step outside setup except creating the EVE application. CI runs it minus the real EVE
  sign-in; the owner times it once by hand per platform before the docs call it supported.

## Updates and security fixes

Two update paths, kept apart on purpose:

- **Sovrel** updates only through `sovrel update` (by hand, or the timer that `sovrel update
  policy` installs). Never through apt.
- **PostgreSQL minors, Caddy, cloudflared and the OS** come from their apt repositories on Linux,
  and from `sovrel components update` on Windows (see [Windows](#windows)).

**Open (D6): who applies the second kind.** Recommended: `unattended-upgrades`, which Debian and
Ubuntu already run for security fixes. Setup adds the three vendor repositories to its allowed
origins, so a Caddy or Postgres security release lands within a day without us shipping
anything. A PostgreSQL minor restart drops connections for a second; Sovrel's pool reconnects.
The alternative is for `sovrel update` to hold those packages (`apt-mark hold`) and move them
itself in its window, which keeps restarts inside the window but makes us the bottleneck for
every vendor fix. Majors never move on their own either way: the repo packages are per-major
(`postgresql-18`), and Caddy majors are rare.

`sovrel doctor` and the IT page show each component's version and warn when one is behind its
repository or past its vendor's support date.

## Signature checks on the host

IT operations' open question 1, which bare metal makes concrete.

**Open (D7): build Sigstore verification into `sovrel`, or require `cosign` on the host.**
Recommended: built in, using `sigstore-verify` (sigstore-rust; chosen in spike 0.5) for bundle verification (Fulcio certificate,
Rekor inclusion, the workflow identity and issuer), with tests against real bundles from our
releases. `cosign` stays a documented manual check. The bootstrap script is the one place that
can't use the built-in check before the binary exists; it verifies with `cosign` if present, and
otherwise against `SHA256SUMS` fetched over HTTPS from GitHub, and says which it did.

## Moving between Docker and bare metal

Both installs use the same database schema, the same backup format and the same vault key. So a
move either way is: take a backup on the old install, run `sovrel setup --restore <file>` (or
`init` and `restore` on Docker) with the same `VAULT_MASTER_KEYS`, check, then point DNS or the
tunnel at the new host. Setup can do it on one host too: stop the containers, restore, start the
service, and leave the Docker volumes in place until `--forget-old`.

## Security summary

- **Release integrity:** tarball hash signed by the release workflow, checked before unpacking.
  The binary on disk is root-owned and not writable by `sovrel`.
- **Least privilege:** the app runs as `sovrel` with no capabilities, a read-only filesystem
  view, its own socket directory and only the `sovrel_app` database role. Migrations and restores
  run as root through the host commands only, as IT operations requires.
- **Secrets:** systemd credentials, root-readable on disk, never in the environment or the logs.
  No database passwords on a local install.
- **Edge trust:** forwarding headers trusted per socket, not per loopback address.
- **Backups:** encrypted to a key the server doesn't hold; the app can't read them; offsite
  credentials can't delete, where the provider allows.
- **Known weaker than Docker:** no network namespace between Sovrel and PostgreSQL (the socket
  and `peer` mapping replace it), and the host's other software shares the kernel without a
  container boundary. Wasmtime's JIT rules out `MemoryDenyWriteExecute`. The threat model gains
  a bare-metal section in the first build PR.

## Code changes Sovrel needs

| Change | Also helps Docker |
|---|---|
| Secrets from `$CREDENTIALS_DIRECTORY` or `<NAME>_FILE` | Yes (Compose secrets) |
| `sovrel migrate` as a step; the app starts without migrating and without the owner password | Yes (IT operations slice 2) |
| Listeners from config: Unix sockets, header trust per listener | Partly |
| `sovrel backup` / `restore` in Rust | Yes, if the backup image switches |
| Built-in Sigstore bundle verification | Yes (`sovrel update` on Docker) |
| Install kind (`docker`/`bare-metal`) on the IT page, its cheat sheet, telemetry | |
| Windows service mode (`windows-service`), Windows paths and ACLs, loopback listeners per edge | |
| Creating the tunnel from setup, sharing `tunnel.rs`'s Cloudflare API code | |
| `sovrel setup`, and bare-metal paths in `status`, `logs`, `update`, `rollback`, `upgrade postgres`, `doctor` | |

## Build plan

Five phases. Each numbered item is one PR, merged with CI green. Phase 1 makes the Docker install
better on its own, so nothing is wasted if bare metal pauses. Sizes are rough: S is a day or
two of work, M under a week, L more.

Bare metal ships as a **preview** in ordinary releases (docs say "preview", the IT page shows the
install kind) until phase 5 signs it off.

### Phase 0: check the unknowns (no product code)

Short experiments, each answered in this doc before the slice that depends on it starts.

| # | Question | Decides | How |
|---|---|---|---|
| 0.1 | Does a remotely managed tunnel accept a `unix:` origin? | Linux edge trust (slice 3) | Make a test tunnel by API with a `unix:` service, run cloudflared, send a request |
| 0.2 | Does SSPI map `NT SERVICE\Sovrel` to a role? | Windows DB sign-in (slice 13) | Windows Server 2025 VM, EDB 18, a test service account |
| 0.3 | Does Wasmtime build and run add-ons on `windows-msvc`? Does the bookworm-built binary run on Ubuntu 24.04/26.04 and Debian 13? | Slices 7 and 11 | A throwaway CI job |
| 0.4 | Does cloudflared's Windows service update itself? Does it take the token from a file? | Slice 13 | Read the source and try it |
| 0.5 | Does the `sigstore` crate verify our existing `docker-compose.yml.sigstore.json` against the release identity? | Slice 4 (D7) | A small test program on the v0.6.8 assets |

**0.1, answered (2026-12-20): yes.** A remotely managed tunnel was created through the API with the
ingress service `unix:/sock/app.sock`. The API stored it as given; the connector, run with only its
token, logged the configuration and served a public request over the socket (HTTP 200). The origin
received `CF-Connecting-IP` and `X-Forwarded-For`, so per-socket trust works as planned. The test
tunnel and its DNS record were deleted afterwards. Cloudflare's API reference lists `unix://` too;
the docs use `unix:/path`, which is the form tested.

**0.5, answered (2026-12-20): yes, with a different crate.** Both crates verified the v0.6.8
`docker-compose.yml` against its bundle (Sigstore bundle v0.3) and refused a tampered file and a
wrong identity:

| | `sigstore-verify` 0.18 (sigstore-rust) | `sigstore` 0.16 (sigstore-rs) |
|---|---|---|
| Checks | Certificate chain, SCT, Rekor entry, identity and issuer; the result says which ran | The same, as one pass/fail |
| Offline | Production trusted root built in; TUF refresh optional | Fetches the root through TUF |
| Size | 183 crates, `aws-lc-rs`, no OpenSSL, builds on `windows-msvc` | 358 crates, marked "experimental" |
| Identity | Exact match only; a prefix is checked on the result | Exact match |

Slice 4 uses **`sigstore-verify`**, with the built-in root and an optional TUF refresh.

**0.2, answered (2026-12-21): yes.** On GitHub's Windows Server 2022 and 2025 runners
(PostgreSQL 14 and 17 from the runner image; SSPI hasn't changed since), the server ran as a
service under NetworkService, as the EDB installer sets it up, with `sspi map=sovrel
include_realm=1` on `127.0.0.1`. Two throwaway services ran `psql` under the virtual accounts
`NT SERVICE\SovrelProbe` and `NT SERVICE\SovrelProbeOwner`. PostgreSQL logged the identity as
`NT SERVICE\SovrelProbe` and mapped the name `SovrelProbe@NT SERVICE`, so these `pg_ident.conf`
lines are enough:

```
sovrel  "Sovrel@NT SERVICE"        sovrel_app
sovrel  "SovrelBackup@NT SERVICE"  sovrel_owner
```

Each account signed in as its own role (`SELECT current_user` answered `sovrel_app` and
`sovrel_owner`). Each was refused the other's role, and the administrator who ran the test, who
signs in as `runneradmin@<host>`, was refused both. Slice 13 uses SSPI; the `scram-sha-256`
fallback isn't needed. Notes for slice 13:
- The roles must exist before the first sign-in: `CREATE DATABASE` can't share a transaction with
  the `CREATE ROLE` statements.
- Listen on `127.0.0.1` only, as planned.
- With the server running as NetworkService, local SSPI works with no SPN to set up.
- Administrators sign in as `<user>@<COMPUTERNAME>` (or `<user>@<DOMAIN>`). The commands they
  run (`migrate`, `update`, `restore`) need `sovrel_owner`, as root has on Linux. Either setup
  maps the admin who installs, or those commands run their database work in a short-lived
  process under `NT SERVICE\SovrelBackup`. To decide in slice 13.
- **Superseded:** slice 12 logs Sovrel and SovrelBackup on as `NT AUTHORITY\LocalService`, so
  slice 13 uses passwords after all. See [PostgreSQL](#postgresql-1) under Windows for why.

**0.3, answered (2026-12-21): yes, both halves.**
- **Windows:** the add-on runtime ran natively on `x86_64-pc-windows-msvc`, using Sovrel's own
  Wasmtime engine and settings, in a temporary test that wasn't committed:
  - The real fleet-rewards add-on (`wasm32-wasip2`, 518 kB) compiled and linked against
    Sovrel's add-on interface in 0.57 s.
  - Compiled code ran.
  - A runaway loop was stopped by the epoch deadline after about 450 ms.
  - An out-of-bounds read and unbounded recursion became clean traps (`MemoryOutOfBounds`,
    `StackOverflow`), and the engine kept working afterwards.
- **Linux:** slice 7's tarball test answers the other half. The bookworm-built binary runs on
  Debian 12 and 13 and Ubuntu 24.04 and 26.04, and is refused with a clear message on Ubuntu
  22.04 and Alpine (glibc 2.36 needed).
- **Gap, closed in slice 11:** CI ran no add-on in Wasmtime on any OS. Now
  `addons::runtime`'s tests build a small module that misbehaves (a runaway loop, a stray read,
  unbounded recursion) and check each is contained, in every `cargo test` on Linux and in the
  Windows job. The Windows job also compiles and links the real fleet-rewards build
  (`SOVREL_TEST_ADDON_WASM`).

**0.4, answered (2026-12-21) from cloudflared's source (December 2026):**
- **Updates:** the Windows build never updates itself. `supportAutoUpdate` returns false on
  Windows and logs that it doesn't. `sovrel components update` is the only thing that moves it,
  as planned, with nothing to turn off.
- **Token from a file:** `tunnel run --token-file <path>` has existed since 2025.4. Since
  2026-07 (a security fix), cloudflared's own `service install <token>` writes the token to a file
  that only Administrators and SYSTEM can read, and starts the service with `--token-file`.
- **What Sovrel does instead:** that built-in install runs as LocalSystem. Sovrel registers its
  own service under `NT SERVICE\SovrelTunnel`, running `cloudflared tunnel run --token-file
  C:\ProgramData\Sovrel\credentials\tunnel-token --metrics 127.0.0.1:20241`, with the token
  file readable by that account only.

**Found on the way:** releases made with the Release button (v0.6.6 to v0.6.8) are signed as
`release.yml@refs/heads/main`, because the button runs the workflow on `main`; only tag pushes give
`@refs/tags/v…`. The installer's `update` accepts only the tag form, so slice 4 (and a fix to the
installer before then) must accept the identity the button produces, or the button must sign from
the tag.

### Phase 1: foundations, shared with Docker

| # | Slice | Delivers | Tested by | Size |
|---|---|---|---|---|
| 1 | **Secrets from files** (built) | Every secret readable from `$CREDENTIALS_DIRECTORY/<name>` or `<NAME>_FILE`, falling back to the variable. Docker can move secrets out of `.env` later | Unit tests for the order of precedence; Docker CI unchanged | S |
| 2 | **Migrations as a step** (built: `core-api migrate`, Compose's `migrate` service) | `sovrel migrate` as the schema owner; the app starts without migrating and without the owner password (IT operations slice 2). The installer's `update` calls `migrate`. On start the app compares the schema with what it knows: older refuses ("run `sovrel migrate`"), newer refuses ("restore the pre-update backup, or update"), both with a clear message | Existing upgrade and installer-update tests; tests for a schema older and a schema newer than the binary; `rollback` after a migrating update still restores the backup and starts | M |
| 3 | **Listeners and per-listener trust** (built: `LISTEN`, `listen.rs`) | `LISTEN=` with several listeners, Unix sockets on Linux, ports on Windows, each with its own header trust. Docker defaults keep today's behaviour | Integration tests: each listener honours only its own header; a spoofed header on the others is ignored | M |
| 4 | **Release verification library** (built: `crates/release-verify`, on `sigstore-verify`) | A small crate that checks a Sigstore bundle against the release workflow's identity, used later by `update` on both installs | Real bundles from past releases pass; a tampered file, another identity, and a wrong bundle fail | M |
| 5 | **Shared setup library** (built: `crates/setup`, the installer's `init`) | The installer's questions, `.env` writing, key and setup-link generation moved into a crate both the installer and `sovrel setup` use | Installer tests unchanged and green | M |
| 6 | **Backups in Rust** (D5; built: `crates/backup`, the backup image runs it) | `sovrel backup run/now/prune/fetch/health/list/export` and `restore`: `pg_dump`, `age`, S3 through a Rust client, the same status row and file names. The backup image switches to it | The existing backup round-trip job, plus: old script's files restore with the new code; S3 against MinIO; Discord notice against a stub | L |

Slices 2 and 5 touch the installer. They wait until the owner's current installer work has merged,
and start from it.

### Phase 2: Linux

| # | Slice | Delivers | Tested by | Size |
|---|---|---|---|---|
| 7 | **Linux release artifacts** (built: `docker/linux`, `scripts/test-linux-tarball.sh`) | `linux-amd64` and `linux-arm64` tarballs from the bookworm builder, `age` included, `SHA256SUMS` signed with a Sigstore bundle, `install.sh` as a release asset | CI starts the binary and runs `--health` against Postgres on Debian 12/13 and Ubuntu 24.04/26.04, both architectures; the release workflow's dry run | M |
| 8 | **`sovrel setup` on Linux** | The one-line install: checks, questions (terminal, browser page, flags), apt repos, users, PostgreSQL with peer auth, systemd units, Caddy or the tunnel (created by API or from a token), backup timer, first backup, `doctor`, setup link. `--dry-run` | On GitHub's Ubuntu runner (a real VM with systemd): fresh install to healthy, local admin sign-in, first backup, `doctor` clean. Debian 12/13 in a systemd container. Run twice to prove it's safe to repeat | L |
| 9 | **Linux operations** | `update` (staged release, migrate, switch, health, rollback in the run), `rollback` after a finished update (switch back, or restore the backup when migrations ran), `restore`, `upgrade postgres` (`pg_upgradecluster`), `status`, `logs`, `doctor` in full, `update policy` and `update auto` with a systemd timer, the `update.last` record | End to end: install the previous release's tarball, update to the tree's build; a deliberately broken release must roll back with data intact; `rollback` after a migrating update and after a non-migrating one; `update auto` outside and inside the window; restore round trip; PostgreSQL 18 to 19 and back; the IT page shows the record | L |
| 10 | **IT page and Linux docs** | Install kind on the IT page and in telemetry; the cheat sheet shows bare-metal commands; install guide page for Linux, Requirements, the Docker-to-bare-metal move; de/ru/zh drafts | Docs site build and links check; a UI test for the cheat sheet per install kind | M |

After slice 10, a release can say "Linux bare metal (preview)".

### Phase 3: Windows

Slices 11 and 12 can start once slice 3 is in, in parallel with phase 2.

| # | Slice | Delivers | Tested by | Size |
|---|---|---|---|---|
| 11 | **Windows release artifacts** (built: `packaging/windows`, `scripts/test-windows-zip.ps1`) | `windows-x64` zip, `age.exe`, `install.ps1`, in `SHA256SUMS`; unsigned per D8. No OpenSSL build | CI builds on `windows-2022` and `windows-2025` runners and runs `--health` | M |
| 12 | **Windows service mode** (built: `crates/winsvc`, `sovrel service`, `scripts/test-windows-services.ps1`) | `sovrel.exe serve` as a native service under `NT AUTHORITY\LocalService` with unrestricted SID `NT SERVICE\Sovrel`, the `SovrelBackup` service the same way, ACLs on `ProgramData`, Event Log and rolling files, loopback listeners per edge | On the Windows runners: register, start, stop, crash restart; ACL check that a normal user can't read credentials or backups | M |
| 13 | **`sovrel setup` on Windows** (built: `host/win.rs`, `scripts/test-windows-setup.ps1`) | EDB PostgreSQL unattended, a password per role, Caddy service and firewall rule, cloudflared service, the tunnel option as on Linux, first backup, `doctor`, setup link | Windows runners: fresh install to healthy, run twice, uninstall leaves the data folders | L |
| 14 | **Windows operations** (built: `host/winops.rs`, `host/winpg.rs`, `host/wincomp.rs`, `scripts/test-windows-update.ps1`) | `update`, `rollback`, `restore`, `upgrade postgres` side by side, `components update`, `update policy` and `update auto` as a Task Scheduler task | The same end-to-end test as slice 9, on Windows | L |
| 15 | **Windows docs** (built: `docs/wiki/Windows.md`, the `windows` install kind, `sovrel backup`) | Install guide page for Windows, SmartScreen note if unsigned, de/ru/zh drafts | Docs build | S |

After slice 15, a release can say "Windows bare metal (preview)".

### Phase 4: the easier-than-AA pass

| # | Slice | Delivers | Tested by | Size |
|---|---|---|---|---|
| 16 | **Polish from a real run** | The owner installs on fresh Debian, Ubuntu and Windows VMs with a stopwatch; every question, pause, unclear message or extra step found becomes a fix in this PR | The owner's second run: nothing outside setup except the EVE app, and faster than the first | M |

### Phase 5: out of preview

The docs drop "preview" when all of these hold:

- Slices 1–16 merged, and the end-to-end jobs green for four weeks of releases.
- A move from Docker to bare metal and back, done once on a copy of a real install.
- The threat model has its bare-metal section; the security summary above is checked against
  what was built.
- At least one install other than a test VM has run a bare-metal update by itself.

### Order at a glance

```text
Phase 0 ──┬─> 1, 2*, 3, 4, 5*, 6        (* after the current installer work merges)
          │
          ├─> 7 ─> 8 ─> 9 ─> 10          Linux preview
          │
          └─> 11, 12 (after 3) ─> 13 ─> 14 ─> 15     Windows preview
                                               └─> 16 ─> phase 5
```

## Open decisions

| # | Question | Recommendation |
|---|---|---|
| D1 | Which hosts first | **Decided 2026-12-20:** Debian 12/13 and Ubuntu 24.04/26.04 (amd64 + arm64), and Windows Server 2022/2025 and 10/11 (x64). RHEL later if asked for |
| D2 | Packaging | Signed tarball managed by `sovrel`. No apt repo of our own yet |
| D3 | PostgreSQL | Installed from apt.postgresql.org by setup, peer auth, no passwords; bring-your-own also supported |
| D4 | HTTPS | Caddy from its vendor, or the Cloudflare Tunnel (**decided 2026-12-20:** offered by setup on both). No ACME inside Sovrel |
| D5 | Backups | Port `backup.sh` to Rust, shared with the Docker image |
| D6 | OS-level updates | Linux: `unattended-upgrades` applies Postgres minors, Caddy and cloudflared. Windows: `sovrel components update` in the update window |
| D7 | Signature checks | Built into `sovrel` (`sigstore-verify`, spike 0.5) |
| D8 | Windows code signing | Azure Artifact Signing if the owner qualifies, otherwise unsigned at first with the SmartScreen warning documented |
