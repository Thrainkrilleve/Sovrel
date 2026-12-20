<!-- SPDX-FileCopyrightText: 2026 Thrainkrilleve -->
<!-- SPDX-License-Identifier: AGPL-3.0-only -->

# Bare-metal install

Status: **draft plan, 2026-12-20.** Nothing here is built. The decisions marked **Open** wait for
the owner. It extends [IT operations](it-operations.md), which defines the host commands and the
update steps, [Installer](installer.md), which built the first of them for Docker, and
[Keeping every component current](upgrades.md).

## The goal

Run Sovrel on a plain Linux server without Docker, with the same guarantees the Docker install
has today:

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

## What makes this easier than it sounds

Sovrel is already shaped for it:

- **One binary.** The web UI is embedded (`rust-embed`) and the migrations are compiled in.
  There are no static files, no template folder and no Python.
- **No state on disk.** Add-on packages, their storage, uploads and the backup status all live in
  PostgreSQL. The app needs a database, its settings and its secrets. Nothing else.
- **Few system libraries.** `rustls` for HTTPS clients and the database, OpenSSL (`libssl3`) only
  for `webauthn-rs`, and CA certificates.
- **Releases are already signed** with keyless cosign, and the compose file already ships with a
  Sigstore bundle (`docker-compose.yml.sigstore.json`). The same release job can sign tarballs.
- **The update steps are already designed** and built once, in the installer image. Bare metal
  swaps "pull an image" for "unpack a release", and gets faster rollback for free.

## Supported hosts

| Host | Status in this plan |
|---|---|
| Debian 12 (bookworm) and 13 (trixie), amd64 and arm64 | Supported, the main target |
| Ubuntu 24.04 and 26.04 LTS, amd64 and arm64 | Supported |
| Other systemd distributions with glibc 2.36 or newer | Works, not tested. `sovrel doctor` says so |
| RHEL 9/10 and its rebuilds (Rocky, Alma) | **Open (D1).** Same binary; needs `dnf` paths in setup and a test job |
| Windows Server 2022/2025 without Docker | **Open (D1).** Recommended: not now. Docker Desktop already covers Windows |
| Ubuntu 22.04, Debian 11, Alpine (musl) | Not supported (glibc too old, or musl) |

**glibc baseline.** The release binary is built in a Debian bookworm builder, so it needs glibc
2.36 or newer. When the container images move to trixie (upgrades.md), the bare-metal build
stays on the bookworm builder until bookworm LTS ends (2028-06-30), so Ubuntu 24.04 (glibc 2.39)
keeps working. CI starts the binary on each supported distribution.

**Why not a static musl build:** Wasmtime and the allocator are slower on musl, OpenSSL would have
to be vendored, and every supported target has glibc anyway.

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

**Open (D2): tarball managed by `sovrel`, or our own apt repository.**

| | Signed tarball + `sovrel` (recommended) | Our own `.deb` packages and apt repository |
|---|---|---|
| Install | One `curl` of a bootstrap script, or download + verify by hand | Add a repo and key, `apt install sovrel` |
| Updates | `sovrel update`: backup, migrate, swap, health, rollback | `apt upgrade` restarts Sovrel whenever unattended-upgrades runs, with no backup or rollback, unless the package refuses and defers to `sovrel update` |
| Rollback | Switch a symlink back | `apt install sovrel=<old>`; dpkg has no rollback of its own |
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
| `/var/lib/sovrel/state/` | `updates.log`, the last update's record, rollback copies | root, 0700 |
| `/run/sovrel/` | The app's listening sockets | sovrel, 0750 |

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

**Major upgrades** (`sovrel upgrade postgres`): `apt install postgresql-19`, then
`pg_upgradecluster --method=dump 18 main`, which builds a new cluster from a dump and swaps the
ports, leaving the 18 cluster stopped and intact. `sovrel upgrade postgres --rollback` swaps
back; `--forget-old` drops it. Same shape as the Docker upgrade script that moved 17 to 18:
dump and restore (checksums differ between initdb defaults, and a dump is the path we've
tested), old data kept until the operator lets it go. A backup is taken first, as always.

### HTTPS: Caddy

**Open (D4): Caddy, or HTTPS built into Sovrel.** Recommended: Caddy, from its own apt repository
(Cloudsmith), as the Docker profile does today.

- Setup writes `/etc/caddy/sites/sovrel.caddy` and adds `import sites/*.caddy` to the
  Caddyfile, so an operator's other sites keep working:

    ```text
    auth.example.com {
        reverse_proxy unix//run/sovrel/caddy.sock
    }
    ```

- Built into Sovrel (an ACME client in the binary) would remove a package, but adds certificate
  storage, renewal, HTTP/3 and OCSP to our code, and Caddy already does all of that well. Not
  recommended.
- "A proxy you already run" (nginx, Traefik) stays supported, as in the Docker guide.

### Cloudflare Tunnel

`cloudflared` from Cloudflare's apt repository (`pkg.cloudflare.com`). Setup installs our own
unit, `sovrel-cloudflared.service`, rather than `cloudflared service install`, so it runs as an
unprivileged dynamic user with the token as a credential and its metrics on
`127.0.0.1:20241` (`TUNNEL_METRICS_URL` for the IT page).

### Telling Caddy, the tunnel and local programs apart

In Compose each edge has its own address (`.10` Caddy, `.11` connector), and Sovrel trusts
`CF-Connecting-IP` only from the connector. On one host, every local process is `127.0.0.1`, so
trusting forwarding headers from loopback would let any local program pick its own client IP
(rate limits, audit log, the IT page's peer).

**Plan:** Sovrel listens on Unix sockets, one per edge, and trusts headers by socket, not by
address:

| Socket | Who can connect | Trusted headers |
|---|---|---|
| `/run/sovrel/caddy.sock` | group `caddy` | `X-Forwarded-For` |
| `/run/sovrel/tunnel.sock` | the connector's group | `CF-Connecting-IP` |
| `127.0.0.1:8080` (optional) | anything local | none |

**Code change:** listeners from config (`LISTEN=unix:/run/sovrel/caddy.sock?trust=xff,…`), each
with its own trust; axum 0.8 serves a `UnixListener`. **To verify:** that a remotely managed
tunnel (token from the dashboard) accepts a `unix:` origin. If it doesn't, the connector gets a
dedicated loopback port, and the doc says plainly that local users can then spoof the tunnel's
header. A single-purpose server has no other local users, so that's an acceptable fallback.

### Backups

Today's backups are `docker/backup/backup.sh`: `pg_dump`, a read-back check, `age` encryption to a
post-quantum recipient, the AWS CLI for S3-compatible copies, retention, a Discord notice, and
the status row for the IT page.

**Open (D5): port it to Rust, or run the shell script on the host.** Recommended: port it.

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
official `age` and `age-keygen` binaries for its platform, checked against age's published
checksums in the release job. `sovrel doctor` checks the version.

## The `sovrel` commands on bare metal

The command list is IT operations' table. What changes underneath:

| Command | Docker install | Bare metal |
|---|---|---|
| `setup` (new, bare metal only) | Installer image `init` | Below |
| `status` | `docker compose ps` + backup status | `systemctl` + backup status + package versions |
| `logs` | `docker compose logs` | `journalctl -u sovrel` |
| `backup …`, `restore` | Backup container | `sovrel backup` / `restore` in-process, as root |
| `update`, `rollback` | Pull images, recreate | Unpack a release, swap the symlink, restart |
| `upgrade postgres` | Dump/restore in volumes | `pg_upgradecluster --method=dump` |
| `doctor` | | Adds: unit files match the release, sandbox settings, socket permissions, apt repos present, package versions current, glibc |

### `sovrel setup`

Started by a short bootstrap script (`curl … | sh` for those who want it, or download and read
first) that downloads the tarball, verifies `SHA256SUMS` against its Sigstore bundle, unpacks it,
and hands over to `sovrel setup`. Then setup, run as root:

1. **Checks** the distribution, glibc, systemd, architecture, free disk, the clock, and that
   ports 80/443 are free if Caddy is chosen. Refuses to run over a Docker install of Sovrel on
   the same host unless told to migrate it (below).
2. **Asks** the same questions as the installer image's `init` (public URL, EVE app, HTTPS path:
   tunnel, Caddy, own proxy or local only; Discord; backup offsite), or reads them from flags.
3. **Shows the plan:** every apt repo, package, user, file and unit it will add. `--dry-run`
   stops here and prints the commands.
4. **Installs** the vendor repositories and packages, creates the users, the folders, the
   PostgreSQL cluster, roles and `pg_ident`/`pg_hba` lines, writes `sovrel.env` and the
   credentials, installs the units.
5. **Generates** the vault key, the backup key pair (secret shown once, never written), and the
   one-time setup link, exactly as `init` does.
6. **Starts** Sovrel, waits for health, takes the first backup, and prints the setup link.

Setup is safe to run again: it fixes drift (a missing unit, a wrong permission) and changes
nothing it doesn't own.

### `sovrel update`

The same nine steps as IT operations, with these differences:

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
9. **On failure:** point `current` back, restart, and restore the rollback copy if migrations ran.
   Then report to `updates.log`, the IT page and Discord.

Downtime is one process restart, a few seconds. Rollback within a run doesn't download anything.

## Updates and security fixes

Two update paths, kept apart on purpose:

- **Sovrel** updates only through `sovrel update` (by hand, or the timer that `sovrel update
  policy` installs). Never through apt.
- **PostgreSQL minors, Caddy, cloudflared and the OS** come from their apt repositories.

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
Recommended: built in, using the `sigstore` crate's bundle verification (Fulcio certificate,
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
| `sovrel setup`, and bare-metal paths in `status`, `logs`, `update`, `rollback`, `upgrade postgres`, `doctor` | |

## Build slices

Each slice is one PR, merged green. Slices 1–3 are useful to Docker installs on their own.

1. **Secrets from files and migrations as a step.** No bare-metal code yet.
2. **Release tarballs.** Build in the bookworm builder, sign `SHA256SUMS`, bundle `age`. CI starts
   the binary on Debian 12/13 and Ubuntu 24.04/26.04 for both architectures.
3. **Backups in Rust** (if D5 goes that way), with the backup image switched over behind a test of
   old and new producing restorable dumps.
4. **Listeners and edge trust per socket,** with the tunnel check above.
5. **`sovrel setup`** for Debian and Ubuntu, with `--dry-run`, tested in a systemd container in CI
   (install, sign-in with a test token, backup, restore).
6. **`update`, `rollback`, `upgrade postgres`, `doctor`** on bare metal, with an e2e test from the
   previous release's tarball to the tree's.
7. **Docs:** a bare-metal page in the install guide, the move between Docker and bare metal, and
   de/ru/zh drafts. Requirements updated.
8. **Later, if chosen:** RHEL family; Windows service.

The installer image work in progress isn't touched by any of these; slices 5 and 6 reuse its
`.env` questions and update logic by moving shared code into a library both binaries use.

## Open decisions

| # | Question | Recommendation |
|---|---|---|
| D1 | Which hosts first | Debian 12/13 and Ubuntu 24.04/26.04, amd64 + arm64. RHEL later if asked for. No bare-metal Windows for now |
| D2 | Packaging | Signed tarball managed by `sovrel`. No apt repo of our own yet |
| D3 | PostgreSQL | Installed from apt.postgresql.org by setup, peer auth, no passwords; bring-your-own also supported |
| D4 | HTTPS | Caddy from its apt repo, socket upstream. No ACME inside Sovrel |
| D5 | Backups | Port `backup.sh` to Rust, shared with the Docker image |
| D6 | OS-level updates | `unattended-upgrades` applies Postgres minors, Caddy and cloudflared |
| D7 | Signature checks | Built into `sovrel` (sigstore crate) |
