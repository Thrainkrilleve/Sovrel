<!-- SPDX-FileCopyrightText: 2026 Thrainkrilleve -->
<!-- SPDX-License-Identifier: AGPL-3.0-only -->

# Changelog

## Unreleased

`v0.7.0-rc.5` is a test release of what is listed here, for trying the installs without Docker.
Install it by naming it; the normal install commands stay on the newest release.

### Added

- **Live updates for connected apps.** An admin can give an app a webhook address, and Sovrel tells
  it within about a minute when a pilot's State or groups change or they lose access, so it doesn't
  have to keep asking. Posts are signed. They cover pilots who share their groups with the app.
- **Two more add-ons.** *Fleet Activity* is a leaderboard of fleets by pilot and corporation, with
  an optional weekly summary on Discord. *Structure Fuel* shows every structure's fuel and timers on
  one page and alerts Discord at the hours you choose.
- **Add-ons can read structures** (interface 0.1.4), if their package asks and you approve: name,
  type, system, state, fuel and timers. Never a holding corporation's.
- **A starter add-on to copy**, in `examples/addons/starter`, with a script that installs what it
  needs and builds the package.
- **An OpenAPI file for the read API**, `docs/openapi-read-api.yaml`.

### Changed

- **What a pilot shares stays shared until they turn it off.** Nobody is asked again after an
  update, or when you connect another app or add-on:
  - Signing in has no extra screen. The sign-in page says what is read and links the privacy policy.
  - Adding a character can share what your organisation asks for, and what the pilot's other
    characters share, in the same EVE sign-in (**Add and share** or **Just add**).
  - Signing a character in again asks EVE for everything it shared before.
  - Connected apps open straight away, and add-ons may borrow what a character shares. Your access
    rules, and the categories you approve, decide what they get. Pilots turn a category off on
    Characters & Tokens, or one app or add-on on Connected Services, and it stays off.

  **After updating:** installed add-ons can use the categories you approved for every member who
  shares them, also members who were never asked. Apps and add-ons a pilot had revoked or stopped
  stay off, going by the audit log. The privacy policy says all this, so its version is now **5**.
  You don't have to change `CONSENT_POLICY_VERSION`: an older number in your `.env` or settings
  file no longer counts.
- **Change a setting in one place.** On an install without Docker, `sovrel setup --public-url
  https://auth.example.com` now moves the whole install to that address: the settings, Caddy's
  certificate or the tunnel and its DNS record, and the services. `--https`, `--port` and the EVE
  application work the same way, and so does the setup page. It shows what will change, asks
  first, and lists what only you can change, such as the EVE callback. With Docker, Caddy now
  takes its domain from `PUBLIC_URL`, so `SOVREL_DOMAIN` is no longer used.

- **Wasmtime 52** runs the add-ons. Installed add-ons keep working as they are. Building Sovrel from
  source now needs Rust 1.98 or newer.
- **The backup image** takes Alpine's latest fixes when it's built, and no longer carries `gosu`, a
  program from the PostgreSQL image that it never ran.
- **Setup explains the HTTPS choices.** The question now says what `tunnel`, `caddy`, `proxy` and
  `none` each mean and need, and which to take if you're not sure.
- **Permission checks before the page's own code.** Admin and officer routes now refuse at the
  router, and a test fails if a new route has neither a permission nor a written reason. Reading
  through every route found none that was open. Some refusals now answer 403 or 404 instead of 400.
- **Docs for more than one alliance, and for other tools.** How separate alliances share a wiki or
  forum, settings for Discourse and Wiki.js 3, and which common tools can't sign in with Sovrel yet.

### Fixed

- **Setup no longer shows a used superadmin link.** Changing a setting showed the one-time link
  again after the superadmin had signed in. It never worked twice, but it looked like it would.
- **Cloudflare's new permission name.** The API token's `Cloudflare Tunnel` permission is also
  called `Cloudflare One Connector: cloudflared` now; setup, Admin → Tunnel and the guide name both.
- **`sovrel setup` works over SSH on Windows.** PostgreSQL's installer stopped with `Error
  writing file ... temp_check_comspec.bat`, because over SSH Windows gives `WORKGROUP` as the
  account's domain. Setup now gives the installer the real account. When that installer does
  fail, the message names the log that has the reason.
- **A new Docker install no longer fails on its first backup.** The backup could start while the
  database's tables were still being made, fail, and wait an hour, so the installer reported the
  whole install as failed. A first failure is now tried again after 30 seconds, and the backup
  service waits for the tables, so the first backup is never an empty one.
- **A new database is ready before anything uses it.** On the first start of an empty Docker
  install, PostgreSQL could be reported healthy a moment before its first restart. Restoring a
  backup on a new machine could fail at that moment and had to be run again.
- **Going back to an older release works after an update that added tables.** Undoing an update
  with the Docker installer, and restoring a backup made by an older release, stopped with `cannot
  drop constraint`. Nothing was lost, but Sovrel stayed on the newer release. A restore now empties
  the database first, in the same step, so if it fails the database is still as it was.
- **An update that is cut off can be finished.** After a reboot or a closed terminal halfway,
  `update` said Sovrel was already on the new release while the old one still ran, or nothing did.
  Running `update` again now finishes it, and `rollback` undoes it, with and without Docker.
- **Asking a command for help no longer runs it.** `sovrel service remove --help` removed the Windows
  services, `sovrel admin disable --help` turned the local admin off, and the backup and installer
  commands acted too. `--help` and `-h` now only say what a command does.
- **The local admin account can use add-on pages.** They stayed on "Loading…" and weren't in its
  menu, so it couldn't change an add-on's settings.
- **Setup says how to make the EVE application.** It now asks for the address first, then shows
  where to create the application and the exact callback URL for that address. A required answer
  left empty says so instead of asking again without a word. The Docker installer asks in the
  same order.
- **A test release stays put and hears about the real one.** An install on `v0.7.0-rc.1` with
  automatic updates set to `all` would have moved back to v0.6.8. Updates never go to an older
  release now unless you name it, the IT page shows when v0.7.0 is out, and add-ons no longer
  warn that they weren't made for a test release.
- **Sovrel starts on a fresh Windows Server.** `sovrel.exe` and `sovrel-backup.exe` needed
  Microsoft's Visual C++ runtime, which a new server doesn't have. It is now linked in.
- **Setup shows the backup key even when a later step fails.** The secret key was only shown at
  the very end, so a first run that stopped after making it lost it. The vault key shown is now
  always the one in use, also when an earlier run had made it.
- **Windows release readable by a normal user.** `install.ps1` unpacks into a temp folder and
  moves that folder into `C:\Program Files\Sovrel`. A same-drive move kept the temp folder's
  private ACL, so `BUILTIN\Users` could not read or run the release the installer puts on
  PATH. The installer now resets the unpacked release to inherit Program Files, and
  `sovrel service install` grants Users read and execute on the files already there, which
  also repairs an install that still has the old ACL. Users still cannot write the release,
  and still cannot read the settings, secrets, backups or logs under `C:\ProgramData\Sovrel`.
- **API scan stopped by maintenance mode.** Schemathesis runs as a superadmin and could
  `PUT /api/v1/admin/it/maintenance`, which turns on the same gate as Admin → Emergency.
  Later requests then answered 503. That path is left out of the fuzzing, as the emergency
  routes already were.
- **A refused request no longer turns into a 502.** When Sovrel answered without reading what was
  sent, for example because the session had ended, it closed the connection while Caddy or
  another proxy was still sending. The visitor then saw a 502 instead of Sovrel's answer.

### Added

- **A guide for Windows without Docker** (bare-metal slice 15, a preview): installing, updates,
  backups, moving from Docker, removal, and what to do when Windows warns about an unsigned
  program. The IT page's host commands and the server's own messages now name the Windows
  commands on a Windows install, instead of Docker's.
- **`sovrel backup`** backs up the database now, on Linux and Windows installs without Docker.
- **Updating, rolling back and restoring on Windows** (bare-metal slice 14, a preview). `sovrel
  update`, `rollback`, `restore`, `status`, `logs` and `upgrade postgres` now work on a Windows
  install, with the same rules as on Linux: a backup first, and if the new release fails, the
  database and the old release are put back in the same run. `sovrel update policy` sets up an
  hourly task in Task Scheduler. `sovrel upgrade postgres` installs PostgreSQL 19 beside 18,
  compares every table before it switches, and can move back without losing a row. The new
  `sovrel components` shows PostgreSQL, Caddy and cloudflared, and `sovrel components update`
  moves them to the versions the Sovrel release was tested with; a finished `sovrel update` does
  that too. `sovrel doctor` on Windows now also reports on updates.
- **`sovrel setup` on Windows** (bare-metal slice 13, a preview). `install.ps1` now hands over
  to setup, which asks the same questions as on Linux (in the terminal, by flags, or on a page
  with `--web`), shows its plan, and then installs PostgreSQL 18 with EnterpriseDB's installer,
  creates the database and its two roles, writes the settings and secrets, migrates, starts the
  services, takes the first backup and runs `sovrel doctor`. Each role gets a random password
  of its own, in a file only its service can read, and PostgreSQL listens on `127.0.0.1` only.
  HTTPS is by Cloudflare Tunnel or Caddy, each as a service of its own (with Caddy, Windows
  Firewall opens ports 80 and 443), or by a proxy you run. Every download is a fixed version
  checked against a hash in Sovrel itself. Running setup again repairs the install and keeps
  every secret. `sovrel service remove` takes the services and firewall rules away and keeps
  the data.
- **Sovrel as Windows services** (bare-metal slice 12, a preview). `sovrel service install`
  registers two services, Sovrel and SovrelBackup, both logging on as `NT AUTHORITY\LocalService`
  with no password, running `C:\Program Files\Sovrel\current\`, and creates
  `C:\ProgramData\Sovrel` so that only Administrators, SYSTEM and the right service SID can read
  the settings, secrets, backups and logs. Each service SID type is unrestricted, so the
  process still carries `NT SERVICE\Sovrel` or `NT SERVICE\SovrelBackup`. Those SIDs get read
  and execute on the release's files. Windows restarts a service that fails. Each writes a
  daily log file (14 days kept) and notes start, stop and failure in the Windows Event Log.
  `sovrel service remove` takes them away and keeps the data. Setup on Windows, which fills in
  the settings and the database, comes with a later release. The backup service reads
  `credentials\backup\pgpass` and ignores a machine-wide `PGPASSWORD`, which libpq would
  otherwise prefer over the password file.
- **A Windows release, files only for now** (bare-metal slice 11, a preview). Each release
  gains `sovrel-<version>-windows-x64.zip` (Sovrel, its backup program and age, built on Windows)
  and `install.ps1`, which checks the zip against the signed `SHA256SUMS` and unpacks it into
  `C:\Program Files\Sovrel`. Setting Sovrel up as Windows services comes with a later release.
  The zip isn't code-signed yet, so Windows SmartScreen may warn. CI now builds the zip and starts
  it on Windows Server 2022 and 2025, and checks that the add-on engine contains misbehaving code
  on Linux and Windows.
- **`sovrel upgrade postgres`: a newer PostgreSQL without losing a row** (Linux without Docker,
  a preview). It stops Sovrel, backs up, copies the database into a new PostgreSQL 19 cluster
  beside the old one and compares every table row by row before anything switches; any
  difference, or a new version that isn't healthy, and Sovrel starts again on the old one,
  unchanged. The old version is kept, stopped, until `--forget-old`; `--rollback` moves back by
  copying today's data, so nothing written since is lost. An interrupted run is finished with
  `--resume` or undone with `--abort`. The installed version is now a setting
  (`SOVREL_SETUP_PG_MAJOR`), which the backup, `doctor` and `setup` follow. `sovrel status` and
  the IT page show the version and a kept old one ([Linux](docs/wiki/Linux.md)).
- **Who runs this site, on the privacy page.** Both installers (the Docker installer and
  `sovrel setup`) ask, optionally, who runs the site and how pilots reach them about their data.
  The privacy page's "Who runs this site" names them (`SITE_OPERATOR`) and gives the contact
  (`SITE_CONTACT`); unset, it names the organisation at the top of Sovrel's tree instead of "its
  administrators". Existing installs can add both to `.env` or `/etc/sovrel/sovrel.env`
  ([Configuration](docs/wiki/Configuration.md)). The page's usage-report sentence now also says
  the report includes the install kind.
- **The IT page and docs for Linux without Docker** (bare-metal slice 10, a preview). The IT
  page knows whether Sovrel runs in Docker or on Linux without it: the build line says so, the
  **Host commands** cheat sheet lists `sudo sovrel …` commands on a Linux install, and the
  warnings and server messages name that install's commands. On a Linux install, `sovrel admin`,
  `sovrel mfa-reset` and `sovrel superadmin` work as root with no settings to pass. The daily
  usage report, when turned on, also sends the install kind (`docker`, `bare-metal` or
  `other`). New guide: [Linux without Docker](docs/wiki/Linux.md), with the move from Docker.
- **Operating a Linux install** (bare-metal slice 9, a preview). `sovrel update [VERSION]`
  checks the release's signature (built in, no `cosign` needed) and hash, backs up, takes a
  rollback copy, migrates with the new release and switches to it; if it doesn't come up, the
  database and the old release are put back in the same run. `sovrel rollback` undoes the last
  update once (restoring the backup taken before it when it ran migrations), `sovrel restore`
  lists or restores backups, `sovrel update policy off|patch|all [--window]` turns on automatic
  updates with an hourly timer, and `sovrel status` and `sovrel logs` show how it runs. Updates
  are recorded for the IT page the same way as on Docker. CI runs every path end to end in a
  container with systemd.
- **`sovrel setup` on Linux** (bare-metal slice 8, a preview). After `install.sh` unpacks a
  release, `sovrel setup` installs Sovrel as a systemd service on Debian 12/13 or Ubuntu
  24.04/26.04: PostgreSQL 18 from its own apt repository, with no database passwords (the
  service signs in over the local socket as `sovrel_app` only); Caddy, a Cloudflare Tunnel
  (created with an API token, or run from a dashboard token), a proxy you run, or local only;
  the users, settings, credentials and sandboxed units; a daily backup timer and the first
  backup. It asks in the terminal, takes flags for scripts, or serves a page on `127.0.0.1`
  (`--web`). It shows its plan first (`--dry-run` stops there), shows the backup key and the
  setup link once, and running it again repairs the install without asking or changing a
  secret. `sovrel doctor` checks a bare-metal install. CI runs real installs in containers with
  systemd and on the GitHub runner itself.
- **Linux release tarballs** (bare-metal slice 7, a preview with no setup yet). Each release
  now also carries `sovrel-<version>-linux-amd64.tar.gz` and `-linux-arm64.tar.gz` (the server,
  the backup program and age 1.4, built on Debian bookworm for glibc 2.36 or newer),
  `install.sh`, and `SHA256SUMS` with its Sigstore bundle. `install.sh` checks the host, the
  signature when `cosign` is installed, and the tarball's hash, then unpacks it into
  `/opt/sovrel` and links `/usr/local/bin/sovrel`. Setting it up as a service comes with
  `sovrel setup`. CI installs and starts the tarball on Debian 12 and 13 and Ubuntu 24.04 and
  26.04, on both architectures. The server answers `sovrel --version` and `sovrel serve`; an
  unknown command now exits with an error instead of starting the server.
- **Backups in Rust** (`crates/backup`, bare-metal slice 6). The backup image now runs the
  `sovrel-backup` program in place of `backup.sh` and `restore.sh`. It writes the same files,
  names, status row, log lines and Discord notices, and it has the same refusals. Backups taken
  before restore with it (tested on a v0.6.8 backup). The S3-compatible copy no longer needs the
  AWS CLI, which leaves the image, so the image is smaller. One upload holds at most 5 GiB; a
  larger backup stays in the local folder and the status says the off-site copy failed.
  `backup.sh` and `restore.sh` still work as before, and `list` and `export` are new commands.
  A git checkout's backup image is now built from the repository root and compiles the program,
  which takes a few minutes the first time.
- **Setup shared by both installs** (`crates/setup`, bare-metal slice 5). The questions a new
  install asks, the checks on the answers, the database passwords, the vault key, the backup key
  pair, `.env` and the one-time setup link now come from one crate that the installer image's
  `init` and the coming bare-metal `sovrel setup` both use. `init` moved from the shell script
  into the installer program; its questions, environment variables, files and output are the
  same, and a test install's name still picks the same network ranges. `upgrade` stays in the
  shell script for now.
- **Several listeners, each with its own header trust** (`LISTEN`, bare-metal slice 3). For example
  `unix:/run/sovrel/caddy.sock?trust=xff,unix:/run/sovrel/tunnel.sock?trust=cf,127.0.0.1:8080?trust=none`:
  Caddy's socket believes only `X-Forwarded-For`, the tunnel's only `CF-Connecting-IP`, and the
  local port no header, so a program on the same host can't choose its own client IP. The
  tunnel's origin follows the `cf` listener. Without `LISTEN` nothing changes (`BIND_ADDR`,
  `TRUSTED_PROXIES`), so Docker installs are unaffected. Admin → System shows the
  listener a request came in on.
- **Release signatures checked in Rust** (`crates/release-verify`, bare-metal slice 4). It checks a
  release file's Sigstore bundle offline, against Sigstore's built-in trusted root, and accepts only
  the release workflow on a `v*` tag or on `main`. Tested on the real v0.6.6–v0.6.8 files. Nothing
  uses it yet; `update` will, in place of calling cosign.
- **Migrations are a step of their own.** `core-api migrate` applies them as the schema owner
  and exits; `docker-compose.yml` runs it as a one-off `migrate` service before `sovrel` starts,
  so the running app no longer holds the owner's password (`DATABASE_MIGRATE_URL` moved from
  `sovrel` to `migrate`). At start Sovrel checks the schema against its build and refuses a
  database that is behind, ahead, edited or half-migrated, with a message saying what to do.
  The installer runs `migrate` again after a restore or a rollback, and counts a finished
  `migrate` as healthy. `docker compose up -d` still does everything. A
  `docker-compose.override.yml` that builds Sovrel must give `migrate` the same image
  ([Installation](docs/wiki/Installation.md#building-sovrel-yourself)). Bare metal, slice 2.
- **Secrets from files.** The seven settings that hold secrets (`DATABASE_URL`,
  `DATABASE_MIGRATE_URL`, `EVE_CLIENT_SECRET`, `VAULT_MASTER_KEYS`, `DISCORD_CLIENT_SECRET`,
  `DISCORD_BOT_TOKEN`, `SOVREL_SETUP_TOKEN`) can come from a systemd credential
  (`$CREDENTIALS_DIRECTORY/<name>`) or a `<NAME>_FILE` path instead of the environment.
  Setting both `<NAME>_FILE` and `<NAME>` is refused. The standard Compose file is unchanged.
  The first slice of the bare-metal install.
- **The installer can undo an update.** `rollback`, or **Undo the last update** in the menus
  and on the page, goes back to the release before the last finished update. Each update now
  keeps that release's `docker-compose.yml` and `.env`, and the name of the backup it took
  first, in `.sovrel/` in the install folder. When the update changed the database, the
  backup is restored too, and rollback says first that changes since the update are lost;
  otherwise the database is left alone.
- **Automatic updates.** `update policy off|patch|all [--window 03:00-05:00]` (or **Automatic
  updates** in the menus) saves the policy in `.env` and writes an hourly schedule: a systemd
  timer, a cron line or a Windows Task Scheduler task, turned on with the one command it prints.
  Each run checks the newest installer's signature before it hands over, runs the same update
  as by hand, and waits for a person, with one Discord notice, when a release needs a decision.
  They start only after one update has finished by hand. Off by default.
- **`doctor`**, or **Check this install**: the settings, vault key, `PUBLIC_URL`, services,
  the address from outside, disk space, backups and their off-site copy, the clock, and the
  images' signatures, each with what to do. `start` runs the settings checks first and refuses
  to start on a failure.
- **`backup export <name> [<folder>]`** copies one backup out, still encrypted, to `exports/`
  or any folder on the host, and checks the copy. **`backup list`** lists the backups.
- **Admin → IT** shows the automatic-update policy and the last update (from, to, by hand or
  automatic, the services it recreated, and whether it was rolled back), and warns when the
  last update failed and was rolled back. The command sheet lists the installer's commands.

### Fixed

- **The installer accepts releases made with the Release button.** They are signed by the release
  workflow on `main` rather than on a tag, and `update` refused their signatures (v0.6.6 to v0.6.8).
  The installer and the documented `cosign verify` commands now accept a `v*` tag or `main`, and
  nothing else.

## [0.6.8] - 2026-12-19

### Changed

- **`backup-key` needs a terminal.** The installer shows the new backup secret key once and
  doesn't store it. Run without a terminal, that line could end up in Docker's log or a
  script's, so the command now refuses before it makes a key. Add `-it`, or use the menu or
  the page.

### Fixed

- **A pilot's page no longer fails after Refresh.** Refresh marked the pilot's data as due with
  a date the server couldn't read, so the page failed with an error until the data was fetched
  again, and for good for data no longer fetched. Pilots stuck like that are repaired by
  migration 0060.
- **Installing an add-on from a GitHub release address works.** Sovrel followed no redirects
  when reading a package (or an app's manifest) from an address, and GitHub redirects every
  release download, so it failed with "answered 302". It now follows up to 5 redirects, and
  checks every one as it checks the first: https only, public addresses only.
- **A merge that fails no longer removes Discord roles.** When both accounts were linked to
  Discord, the account being merged away lost its roles before the merge ran, so a merge
  refused partway left that account in place without its roles. The roles are now removed
  only once the merge is done. Removing, moving and merging also no longer report an error
  for a change that went through.

## [0.6.7] - 2026-12-18

### Added

- **Account tools for admins (Admin → Users).** On an account's panel an admin can now
  remove a character, move a character to another account, merge two accounts of the same
  person, suspend an account for a while (it can't sign in and has no Discord roles, but
  nothing is deleted), and delete an account as the pilot's own Erase would. Each asks for a
  fresh MFA confirmation, and only a superadmin uses them on a superadmin. A superadmin can
  also reset someone's two-step sign-in from the panel instead of the server command.
- **Pilots can remove their own alts** on Characters. CCP is told to end the alt's access, and
  what Sovrel stored for it is deleted.
- **Add-ons can read fleets and pages (add-on interface 0.1.3).** An add-on can now ask to
  read fleets and who was in them (PAPs), and the corporation, alliance and coalition pages
  with who belongs to and leads each. It asks with `fleets = true` and `pages = true` under
  `[sovrel]`, and the admin approves it at install. On the add-on's card an admin can limit
  fleet reads to chosen pages, and see how much it read in the last 7 days. `page-roles`
  also says why someone leads a page (CEO, Director or leadership group), so an add-on can
  give rights to in-game CEOs and Directors.
- **R3V-Coin add-on (`addons/fleet-rewards`).** Pilots earn coins for the fleets they fly and
  spend them in a store. Each corporation, alliance and the coalition can run its own program
  with its own coins. One payout per account per fleet, with coins per fleet type set by
  managers, a 24 hour hold, 90 days paid back when a program starts, and removed PAPs taken
  back for 30 days. The store front has a store with pictures and filters, item pages, orders
  with codes for the in-game contract, a wallet, and transfers and gifts between members that
  an approver signs off (100 coins per transfer by default). In-game CEOs and Directors run
  their own program; anyone else needs the add-on's permissions. Every change is audited.
- **Add-on pages can save files and know the pilot's language.** `Sovrel.download(name, text)`
  saves a `.csv`, `.txt` or `.json` file (up to 20 MB) for a page, and `Sovrel.me()` now gives
  `locale`, the language the pilot chose; the page reloads when it changes.
- **R3V-Coin in German, Russian and Simplified Chinese, with a real CSV export.** The store
  front and the officers' pages follow the pilot's Sovrel language, including the add-on's
  error messages, and Settings downloads the ledger as a CSV file. A fleet that is deleted or
  vanishes keeps its coins: there is no clawback.
- **Add-on pages can show EVE pictures.** With `[ui] images = ["images.evetech.net"]` an
  add-on's pages may load ship renders, portraits and logos from EVE's image server, and from
  no other site.
- **Safer add-on storage.** `kv.batch-if` writes only when its checks still hold, so two
  requests can't spend the same balance. Keys under `[storage] append_only` prefixes can be
  added but never changed or deleted.
- **Add-ons can write to the audit log.** `host.audit` adds entries named after the add-on
  (`addon.<slug>.<action>`). Add-ons built for interface 0.1.2 run unchanged.

- **Restore a backup from the installer.** `restore` (also **Restore a backup** in the
  installer's menus and page) lists the backups, asks for the backup secret key without showing
  it, backs up the database as it is now, then stops Sovrel, restores and starts it again. The
  key stays in the backup container's memory. A failed restore leaves the database unchanged,
  and each restore goes to `restores.log` and the operations Discord webhook.

### Changed

- **Refresh checks for a new release.** Refresh on the IT page now also asks GitHub for the
  latest Sovrel release (at most once a minute), and the regular check runs every six hours
  instead of once a day. Before, a release that came out after the server's last check showed
  up only up to a day later.
- **Ascended: find a pilot by name.** The mark dialog searches names instead of asking for an
  EVE character ID. Registered pilots match any part of the name; a pilot who never registered
  is found by their full name at EVE. Pilots already on the page are shown but can't be picked.
  A character ID still works.

### Fixed

- **Security: wasmtime 51.0.2.** The add-on runtime is updated for RUSTSEC-2026-0691, -0692
  and -0693. Add-ons need no changes.
- **Erase my account works again.** Erasing takes the pilot's names out of their audit-log
  entries, but the audit log refused that change, so Erase failed for any account with an
  audit entry, after its ESI grants were already revoked. The audit log now allows exactly
  that change (migration 0059) and is otherwise still append-only.
- **"Link an alt" opens full size again.** On the Overview, the sign-in dialog opened inside
  the small "Link an alt" tile, as a box with scrollbars. The tile's entrance animation kept the
  dialog inside it. The dialog is now drawn over the whole page wherever it is opened from.
- **Red logos no longer turn the site magenta.** The accent colour comes from the
  corporation or alliance logo. A red or amber colour is kept away from the error and warning
  colours, but it was shifted round the colour wheel, so red became magenta and amber became
  green. Sovrel now uses the logo's next most common colour instead, or the default sky blue when
  the logo has none. Colours worked out before are worked out again.

## [0.6.6] - 2026-12-13

### Fixed

- **Release files.** The v0.6.5 release page has no `docker-compose.yml`,
  `docker-compose.yml.sigstore.json` or `env.example`, because it was published before the
  build finished and GitHub locks a published release. v0.6.6 is the same code as v0.6.5, released
  again with those files. The v0.6.5 images are fine; anyone who installed or updated to v0.6.5
  with the installer needs no action. To install by hand, use the v0.6.6 files.

## [0.6.5] - 2026-12-13

### New

- **Installer.** Each release publishes a signed `sovrel-installer` image. In an empty folder,
  `docker run --rm -it -v "${PWD}:/work" ghcr.io/thrainkrilleve/sovrel-installer:<release> init`
  asks for the EVE application, the address and how HTTPS is provided. It then writes
  `docker-compose.yml`, `.env` (random database passwords, the vault key, the backup key pair's
  public half and a setup token) and `backups/`, and shows the backup secret key and the vault
  key once. The same line with `upgrade` moves an install to that release and reports new
  settings. No clone, no key commands. See Installation and Upgrading.
- **The installer as a page, menus or commands.** One `docker run` line with `:latest` opens
  menus in the terminal, or a page in the browser on the same computer (through an SSH tunnel
  on a server without a screen). Both install, start, show status, back up, set up a missing
  backup key, show the log, and update. The same image takes plain commands (`init`, `start`,
  `status`, `update`, `backup`, `backup-key`, `logs`) for scripts. Images are built for amd64
  (Intel and AMD) and arm64.
- **Updates check and roll back.** `update` verifies every new image's signature before
  anything changes, takes a backup and an encrypted rollback copy of the database, writes the
  new compose file and settings, starts the new release and waits for every service to be
  healthy. If anything fails it puts the old files back, restores the database when new
  migrations ran, and starts the old release. Each result goes to `updates.log` and the
  operations Discord webhook. It stops before changing anything for a manual step in the
  release notes, a PostgreSQL major upgrade, a missing backup key or a git checkout.
- **Test installs next to a real one.** An install name gives an install its own containers,
  database, port and network range. The compose file's two network ranges are now settings
  (`SOVREL_EDGE_NET`, `SOVREL_INTERNAL_NET`) with the old values as defaults. The installer
  picks a free port for one, and refuses to run Compose in a folder whose project's containers
  were started from another folder, so a second install can't take over the first.
- **Signed backup and connector images.** The release workflow builds and signs
  `sovrel-backup` and `sovrel-cloudflared` like Sovrel. The release attaches a
  `docker-compose.yml` that pins all three by digest, signed with `cosign sign-blob`. The
  repository's compose file still builds those two from a checkout.
- **Setup link for the first superadmin.** `PUBLIC_URL/sso/setup?token=…` (from the installer,
  or the log): the first EVE sign-in through it becomes superadmin, once. It does nothing after
  that, or while any superadmin exists. `core-api superadmin grant` still works.
- **Backups fail loudly.** The `backup` service has a healthcheck: `unhealthy` without a key,
  after a failed run, or with no backup for 36 hours. A banner on every page tells admins with
  Server health access when backups are failing.

- **Ascended.** An admin with `members.memorial` can mark a pilot who has died — the main and
  every alt, or one character who never registered, by EVE character ID — with a date and an
  optional note. They leave Members & compliance (character totals, missing tokens, needs
  action, Discord, and the registration gap) and background jobs stop collecting their private
  EVE data, refreshing their token, checking the account and changing their groups. Discord
  roles are left as they are; an admin changes those in Discord. The Ascended page under
  Members is visible to signed-in members. Undo puts them back. The memorial is not deleted
  by data retention, and it stores only public identity plus the date and note. See Organisation.

### Fixed

- **Desktop layout regressions.** The training queue scrolls inside the card again, and skill
  levels and time left use the interface font with tabular numerals. Command Overview puts
  the pilot cards under the welcome banner, in a grid. The audit log uses the width of the
  page, with timestamps in that same font. The tunnel status card stacks its counts and the
  stop/restart hint. Wide tables scroll inside the page instead of being clipped.

- **Character sweep log.** `esi.character.sweep` used to finish with `removed=N`. That number
  is rows deleted from stored character data: either the 180-day retention of journal,
  transactions, skill history, mail, notifications and finished contracts and orders, or
  snapshot and detail rows whose token no longer grants that section. It is not characters
  removed from the member list, and member counts do not change because of it. The line now
  says `retention_purged` and `scopes_forgotten`.

### Changed

- **Desktop layout.** Groups & SIGs and Admin → Access Control → Groups are compact
  searchable tables (name, type, members, status, join or leave) instead of large tiles.
  The character training queue lines skill, level and time left up in columns, with the
  progress bar under the skill that is training. The list scrolls inside the card.
  Blacklist and the audit log are server-paged tables
  (`limit` 25, 50 or 100, plus `offset`), with a total, sortable columns and, on the
  audit log, actor, action and date filters. A bad page size or offset is rejected, and
  both endpoints still refuse anyone without permission before they read a row. Command
  Overview, Characters, Home, Members, Applications, the HR queue, Organisation and the
  IT page use the width of a desktop window. Text selection, focus rings and native
  controls follow the theme accent. Selected rows are a raised surface with a thin accent
  rail, inset so the label stays aligned with the other rows. The character page
  keeps one header: the overview no longer repeats the portrait and name, and
  MAIN, born date, security status and Refresh now live on that banner.
  Comfortable and Compact density is remembered in this browser.

## [0.6.1] - 2026-12-13

### Fixed

- Version numbers now report 0.6.1. v0.6.0 was published with 0.5.1 version metadata.

## [0.6.0] - 2026-12-13

### New

- **Background-check rules are built in the browser.** Admin → Background Checks → Rules stores
  detection rules as data in your database. No code, and nothing to publish: an export is a
  versioned JSON pack you keep, and a bad import is rejected as a whole. A generic starter
  pack can be added in one click and stays off until you enable it. `SOVREL_REPORTER_CHECKS`
  is no longer compiled in. If the variable is still set, the build warns and startup logs an
  error, then continues. See Development and Organisation. This is for v0.6.0.

- **Encrypted backups and an optional off-site copy.** The `backup` service encrypts each dump
  with age (a post-quantum recipient; the secret key stays off the server) and can upload only
  that file to an S3-compatible store, including Cloudflare R2. Without a recipient the job
  refuses to write a dump. Set `BACKUP_AGE_RECIPIENT` before updating an existing install, and
  recreate the service with `docker compose up -d --build backup` (or `docker compose up -d --build`
  for the whole stack). `docker compose pull` does not rebuild that image.
  `docker/backup/restore.sh` decrypts, creates `sovrel_app` if it is missing, and restores.
  Admin → IT shows encryption and the off-site result. See Backups.

- **Alliance Auth import brings app data.** Besides accounts, States and groups, the export and
  **Admin → Import** now carry blacklist entries (aa-blacklist), fleets and PAPs (AFAT),
  doctrines and fits (Fittings), SRP requests (aasrp) and buyback program settings. The preview
  asks which corporation or alliance fleets, doctrines, SRP and buyback go to; the result lists
  what was left out. Importing again adds only what is new. See Moving from Alliance Auth.

- **More on the IT page.** The Server card shows the build (version, the commit it came from,
  and whether it's the signed release image or an image built on the server) and, with a
  Cloudflare tunnel, whether the connector is connected, with how many connections and how often
  it restarted. A **Recent IT actions** list shows the last ten retries, static data checks,
  Discord re-checks and maintenance switches, with who and when, to those who can read the audit
  log. **Database backups** shows the free space on the backup disk, and the page warns when it
  runs low. See Operations → The IT page.

### Changed

- **No PostgreSQL 17 to 18 upgrade step.** Compose and CI run PostgreSQL 18
  (`postgres:18.7-alpine`). The one-time script, its test, and the Postgres upgrade
  workflow are removed. Upgrading a Sovrel release is unchanged: back up, check out the
  tag, then `docker compose pull` and `docker compose up -d`. See Upgrading.
- **Members, Structures and Organisation.** Structures opens with a count of structures,
  low fuel, reinforced hulls and services that are offline. Fuel is a bar plus time left,
  with a warning under seven days and a critical mark under one day or with no fuel. Structure
  state is a pill, and upcoming timers are listed soonest first. Corporation connections sit in
  a slim status row. Members opens with a count of characters and of valid, incomplete and
  missing ESI tokens. Filter chips stay on one line, with the rest behind More. Check results
  are compact badges, and a selected pilot opens in a side panel. Registration by corporation
  folds away. Organisation shows a collapsible tree of coalition, alliances and corporations
  with member counts, and a note that alliances see only their own data while coalition
  leadership sees all. Leader and leadership-group editing for each alliance sits behind Edit.
- **Web interface.** Status colours use the ok, warn, crit and info tokens, so a warning
  never depends on a one-off amber or red class. A corporation accent whose hue would look
  like a warning or a critical state is nudged clear of those hues, or falls back to the
  default sky accent. Cards use one corner radius, inputs and buttons another, and badges
  stay pills. Pages share one width, and wide tables use the full main column. Sidebar
  headings, table headers and other 10–11px or low-contrast text are at least 13px and
  meet WCAG AA on the navy background. Inter and JetBrains Mono are bundled with the app
  (SIL Open Font License, see NOTICE) instead of being named but not loaded. On a narrow
  screen the sidebar is a drawer opened from the top bar. List pages show a shared
  skeleton while they load.
- **Background checks are set up on Admin → Background Checks.** Thresholds, the Discord
  webhook, the blacklist sheet, the hostile and friendly lists, and the digest are all on
  that page. No JSON file or environment variable is required. A fresh install starts from
  values a typical corporation can tune (a Medium donation at 1 billion ISK, hostile standing
  -5, friendly standing +5, 90-day member windows, a 30-day corporation hop, and so on). A
  value saved on the page wins over `REPORTER_THRESHOLD_*`, which wins over
  `REPORTER_THRESHOLDS_FILE`, which wins over those starting values. A bad file or variable
  still refuses to boot. Detection rules are built on the Rules tab, not at build time.
  See Configuration and Development.
- **Minimum supported Rust is 1.97** (`rust-version` on the workspace), the floor of the
  locked tree (wasmtime 51). CI still builds with 1.100.1.
- **The cloudflared connector reports its status** on the Compose network (`--metrics
  0.0.0.0:20241`, no port published), and Compose gives Sovrel `TUNNEL_METRICS_URL` when a
  tunnel token is set. The connector image is rebuilt with the release's new tag.
- **The backup service records the backup disk's size and free space** with each run.

### Fixed

- **Player structure names.** Character → Assets (and clones, contracts, market orders, and
  other places a structure ID is shown) named a citadel `Player structure #…`. Sovrel now
  uses a name already stored by the corporation structures sweep, then
  `GET /universe/structures/{id}/` with the asset owner's token, then another member's token
  that has `esi-universe.read_structures.v1` and might be allowed to dock. A name is cached
  for 7 days. A 403 is cached for that character for a day. When nobody can name it, the page
  shows "Unknown structure in &lt;system&gt;" when the system is known, and the ID is in a
  tooltip. The scope is not part of the first sign-in. It is requested when a pilot grants
  Skills & clones, Location & ship, Assets, Contracts, Market orders, or Find stations and
  structures. An older token still opens those pages; names appear after one more sign-in
  with that character. See Development.
- **Killmails link to zKillboard.** On the Kills tab each killmail, and the victim's
  character, corporation and alliance, open the matching zKillboard page in a new tab.
  On My SRP the ship name is that link.
- **Discord avatars and nicknames.** The avatar URL is built from the user ID and hash
  (animated hashes use gif; no hash uses Discord's default avatar). The hash is refreshed
  from the guild member, and the content security policy allows `cdn.discordapp.com`. A
  nickname Discord will not set — the server owner, or a member whose top role is above the
  bot — is explained in plain language and is not tried again for a day.
- **Structures, Corporation wallets and Members open on the main corporation.** The main
  corporation is the alliance's executor when you lead it, otherwise the non-holding
  corporation you lead with the most registered mains. The last choice on each page is
  remembered in this browser.
- **Admin → Tunnel showed no connector data** when cloudflared runs as its own service.
  The metrics address has to be `0.0.0.0:20241` (`TUNNEL_METRICS`, which cloudflared reads),
  and the page now shows whether the connector is up, how many edge connections it has, and
  a few request counters. If Sovrel cannot reach that port, the page says why.

- **Two unreleased migrations were both numbered 0054**, so the server and the tests
  refused to start (`VersionMismatch(54)`). Background-check rules stay `0054`. The
  Alliance Auth app-data import is `0055`. Neither has shipped.
- **Privacy wording.** Turning a data category off stops new collection. The data already stored
  for that category is deleted at once. Findings already made are kept for the report retention
  (7 to 365 days, 180 by default) after they were last seen, then deleted. If the pilot has an
  application they have not withdrawn, a copy of what was stored is kept for that same period,
  counted from the switch-off, then deleted. While a category is still shared, journal entries,
  transactions, skill-point history, mail headers, notifications, and finished contracts and
  orders older than 180 days are deleted. Killmails are kept.
- **MFA:** a TOTP-only account can still enroll its first passkey from a stolen session plus a
  phished authenticator code. That case, and recovery with `core-api mfa-reset`, is documented.
  Tests cover passkey registration and assertion, `set_required` and `keep_last_factor`.
- **SECURITY.md** describes the supported line as the latest release and `main`.
- **Host commands:** "Back up now" on the IT page is now
  `docker compose exec backup sh /usr/local/bin/backup.sh now`, which works on every install.

## v0.5.1 (2026-12-12)

Same code as v0.5.0. v0.5.0's GitHub release went out with only the generated list of pull
requests, so it left out the upgrade steps, including the **manual PostgreSQL 17 to 18 step**.
This release carries them. If you already run v0.5.0 and Sovrel is healthy, you can stay on it.

### Upgrading from v0.5.0

No database changes and no new settings.

1. Back up: `docker compose exec backup sh /usr/local/bin/backup.sh now`.
2. `git fetch --tags && git checkout v0.5.1`, verify the image with `cosign verify` and put the
   new digest in `SOVREL_IMAGE` in `.env` (Installation, step 2).
3. `docker compose pull && docker compose up -d` (add `--profile caddy` to both if you use it).

### Upgrading from v0.4.0

Follow **Upgrading from v0.4.0** under v0.5.0 below, checking out `v0.5.1` in step 2. In short:
back up, check out `v0.5.1` and set `SOVREL_IMAGE`, then run `scripts/upgrade-postgres.sh run`
**before** `docker compose up -d`. The PostgreSQL 18 image refuses to start on 17's data, so
starting first loses nothing; run the script then. Also add `esi-search.search_structures.v1`
to your EVE application, and grant *Run buyback programs* (`ops.buyback.manage`) to whoever runs
buyback programs, since page leaders no longer can without it.

### Fixed

- **v0.5.0 upgrade notes:** they now list migration 0053 (IT page actions) beside 0051 and 0052.

## v0.5.0 (2026-12-12)

### Upgrading from v0.4.0

This release moves PostgreSQL from 17 to 18 and switches Compose to the signed release image, so
follow these steps in order. The script named below is in the v0.5.0 tag, not in current `main`.

1. **Back up first:** `docker compose exec backup sh /usr/local/bin/backup.sh now`. Three migrations (0051 add-on
   jobs, 0052 add-on reads, 0053 IT page actions) run automatically at start.
2. **Check out `v0.5.0`** (`git fetch --tags && git checkout v0.5.0`). Its `docker-compose.yml`
   pulls the signed image instead of building Sovrel: verify it with `cosign verify` and put the
   digest in `SOVREL_IMAGE` in `.env` (Installation, step 2). If you made a
   `docker-compose.override.yml` to run the signed image on v0.4.0, delete it.
3. **Move the database to PostgreSQL 18 before starting:** `scripts/upgrade-postgres.sh run`.
   Then `docker compose up -d` (add `--profile caddy` if you use it). More below.
4. **New optional settings in `.env`:** `SOVREL_IMAGE` (step 2) and `TRUSTED_PROXIES_EXTRA` (a
   proxy of your own on the host). Nothing else needs changing.

- **Buyback: only `ops.buyback.manage` holders run programs now.** Page leaders no longer can
  without it. Grant *Run buyback programs* through a group to whoever should run them.
- **Add `esi-search.search_structures.v1` to your EVE application** (developers.eveonline.com)
  so managers can search stations and structures for buyback programs.
- **PostgreSQL moves from 17 to 18, and this needs a manual step.** Check out the release, then
  run `scripts/upgrade-postgres.sh run` **before** `docker compose up -d`. It dumps the database,
  keeps the Postgres 17 data in the volume for a rollback, restores into Postgres 18 and checks
  every table's row count. The 18 image refuses to start on 17's data, so starting first loses
  nothing; run the script then. The `pgdata` volume is now
  mounted at `/var/lib/postgresql`, the 18 image's layout.
- A self-hosted CI runner needs a `postgres-18` data folder (docs/security/ci.md).

### New

- **The IT page.** Admin → System Health is now **Admin → IT**. Besides what it showed before,
  it lists the background job queue (waiting, retrying, running and failed jobs per queue) and
  each failed job's last error, with a **Retry** button. It shows the database schema version and
  the last EVE static data check, and can check for new static data now, re-check every linked
  pilot's Discord roles, and turn maintenance mode on or off. A **Host commands** section lists
  the server commands for logs, backups, updates and accounts, ready to copy. Each action has its
  own permission: `it.retry_job`, `it.trigger_sde_import`, `it.trigger_discord_sync` and
  `it.maintenance_mode` (Access Control). Superadmins have them all; reading the page is still
  `admin.system.view`. See Operations → The IT page.
- **Buyback Programs.** Management → Buyback Programs lists the programs you run and starts new
  ones. Each program has its own page: ISK bought in the last 30 days and all time, open quotes,
  problems, ISK per day, top items and top sellers, its quotes and its settings. Operations →
  Buyback is now only for selling.
- **Find stations and structures.** "Where to contract" on a buyback program searches stations
  and the structures the buyback character can dock at, through ESI search. It needs the new
  optional *Find stations and structures* sharing (`esi-search.search_structures.v1`) on that
  character.
- **Add-on jobs and network.** An add-on can run background jobs on a schedule (every minute
  at the shortest, 60 seconds per run) and fetch from the hosts it lists, which the admin
  approves at install: https only, public addresses only, no redirects followed. Each add-on's
  card on Admin → Add-ons lists its jobs with their last and next run; a job that fails five
  times in a row is paused until an admin resumes it. Add-ons built for requests only keep
  working; ones with jobs build for the new `addon-with-jobs` world. The example add-on reads
  EVE's server status. Migration 0051.
- **Add-ons read Sovrel.** An add-on can read the member list (mains, corporations, States,
  groups), borrow ESI tokens like an app, and post to a Discord channel, each only if its
  package asks and the admin approves. Borrowing needs each pilot's agreement: the add-on's page
  asks the first time, and **Connected Services** lists the add-ons a pilot lends to, with a
  **Stop lending** button. An add-on's categories count for automatic scope levels. Admins set
  its Discord channel (a webhook) on its card. Migration 0052.
- **Add-on author kit.** `sovrel-addon` starts an add-on from a Rust or TypeScript template
  (`new`), builds it, packs and signs it (`pack`, `keygen`), and with `dev` reinstalls it on a
  local Sovrel at each save while printing its log. Install it with
  `cargo install --git https://github.com/Thrainkrilleve/Sovrel sovrel-addon`; `core-api addon`
  runs the same commands. The new wiki page **Writing add-ons** covers every host call, the
  limits and publishing. A second example, **Kill feed**, shows the organisation's kills from
  zKillboard on a page and posts new ones to Discord.

### Fixed

- **Buyback pricing no longer hangs.** Jita prices were read one item at a time inside the
  request, so a long paste kept "Price it" waiting for minutes and past Cloudflare's 100-second
  timeout. Prices are now read eight at a time, every page of orders is read, and the request
  answers within about 40 seconds: items still waiting are listed, and pressing **Price it
  again** finishes them, since every price that arrived is kept.
- **Buyback contract checks carry on past a bad contract.** One contract whose items ESI
  wouldn't return stopped every other quote of the program from being checked, with no message.
  The others are now checked, and the program shows which contract couldn't be read.
- **Buyback opens on a page that runs a program.** The manager form always started on the
  first page in its list, so a program saved for another page (an alliance, say) looked unsaved
  after coming back. The list now also shows which pages run a program.
- **Allowing an add-on later.** A pilot who answered "Not now" on an add-on's consent screen
  can now allow it on **Connected Services**, which lists every add-on that borrows EVE access,
  not only the allowed ones.
- **Guests can't list add-on consents.** `/api/v1/me/addon-consents` was open to Guests, who
  could see which add-ons the organisation runs and what EVE access they borrow. It is closed to
  them now.
- **A loan is cached only once it is recorded.** For add-ons and apps alike, a lent ESI token
  went into the cache before the loan and its audit entry were saved; now it is cached after.
- **Compiled add-on code is kept only for installed add-ons.** Packages under review, and the
  code an update replaces, no longer stay in memory.
- **Host calls stop at the call's deadline.** Every host call an add-on makes (fetch, Discord,
  storage, Sovrel reads, ESI loans) is cut off when the request's 5 seconds or the job's 60
  seconds run out. Before, a slow `fetch` could hold a request for about 15 seconds.
- **Add-on calls to ESI share Sovrel's error budget.** `fetch` to `esi.evetech.net` is refused
  while 50 or fewer of ESI's 100 errors a minute are left, and its answers (and any 420) update
  Sovrel's tracker. Sovrel's own calls keep going down to 10.
- **Settings Compose dropped.** `HSTS_INCLUDE_SUBDOMAINS` and the four `OIDC_*_PER_MINUTE`
  limits in `.env` never reached the container. Compose passes them now.
- **A proxy of your own on the host.** `TRUSTED_PROXIES_EXTRA` in `.env` adds its address to
  the proxies Compose trusts; before, its forwarding headers were ignored.
- **Vite dev server.** It proxied `/oauth2`, which matches no route. It now proxies the OIDC
  endpoints, `/discord` and `/.well-known`.
- **Release notes always carry the image digest.** When a release for the tag already exists,
  the release workflow adds the digest to it instead of making a second, draft release.

### Changed

- **Compose runs the signed release image.** `docker-compose.yml` no longer builds Sovrel: it
  pulls `ghcr.io/thrainkrilleve/sovrel` at the release tag, or the image in `SOVREL_IMAGE`,
  which should be the digest checked with `cosign verify`. Only the small `cloudflared`
  connector is still built locally. `.env.example` is laid out for Compose, with the settings
  for running `core-api` outside Docker in a development section.
- **Admin → Tunnel keeps the Cloudflare API token.** It is stored sealed with the vault key,
  moved to the newest key at startup after a vault key rotation, and replaced whenever a new
  one is pasted. Changing the hostname or removing the tunnel no longer asks for it again. The
  connector token is still shown once and not stored.

- **The Alliance Auth exporter is MIT.** `integrations/allianceauth` (`aa-sovrel-export`) is now
  under the MIT license, because it runs inside Alliance Auth beside plugins whose licenses
  can't be combined with AGPL code. Sovrel itself stays AGPL-3.0-only. The exporter's README
  says it is unofficial (help through Sovrel's issues), and that large installs should use the
  `sovrel_export` command rather than the download button.

## v0.4.0 (2026-12-10)

### Upgrading from v0.3.0

- **Back up first.** Six migrations (0045 to 0050) run automatically at start: the Alliance
  Auth import, smart groups, scopes follow features, add-ons, apps in the menu and custom
  menus.
- Then `docker compose up -d --build` (or pull `ghcr.io/thrainkrilleve/sovrel:v0.4.0`).
- **Guests see less.** Pilots in the default State (Guest) now reach only their own pages and
  recruitment. If you relied on Guests seeing Home, groups or timers, move those pilots into a
  member State.
- **Scope levels become Automatic.** Categories you set by hand keep their level; the rest
  follow the modules and apps that are on. Check Admin → Organisation after upgrading.
- No new settings in `.env`.

### New

- **Custom menus.** Pilots can arrange their own menu with **Customize menu**: reorder
  sections and pages, move a page or app to another section, hide pages and pin favourites to a
  **Favourites** section at the top. Admins set the organisation's default on Admin →
  Organisation → **Default menu**. A layout only arranges the menu; it never changes who may
  open a page.
- **Add-ons, first version.** Admin → Add-ons installs add-ons from a package file or an https
  address. Each runs as WebAssembly in a sandbox with time, memory and storage limits, and has
  its own API at `/api/v1/addons/<slug>/`, its own storage and its own permissions in Access
  Control. The install screen lists what it asks for in plain words and checks its Ed25519
  signature (the key is remembered; a new key needs accepting). Installing needs
  `admin.addons.manage` and a passkey. `core-api addon keygen` and `core-api addon pack` build
  and sign packages; `examples/addons/hello` is an example.
- **Add-on pages.** An add-on can add pages to the menu (in the section it names, under the
  page's own permission). They open inside Sovrel in a sandboxed frame that can't read
  Sovrel's cookies or pages and has no network; the page talks to its add-on's API through a
  small bridge (`/addon-ui/sovrel-addon.js`: `call`, `me`, `theme`, `navigate`, `resize`).
  Jobs, network access and reading Sovrel come next.
- **Scopes follow features.** EVE scope categories are now **Automatic** by default: a module
  that's on or an app that borrows a category makes it Requested, and it drops back to Optional
  when nothing needs it. Levels set by hand stay as set. Admin → Organisation shows what needs
  each category.
- **Module switches.** Structures and timers, Fleets and PAPs, Doctrines, SRP and Buyback can be
  turned off on Admin → Organisation. Off hides the pages and refuses the API; the data stays.
- **Add an app from its address.** Admin → OIDC Clients reads an app's
  `/.well-known/sovrel-app.json` manifest and fills in the client. A one-time setup link hands
  the app its client id and secret (`POST /ext/v1/app-setup`). **Update from app** shows what
  the manifest changed before you save.
- **Apps in the menu.** Apps that sign in with Sovrel now appear in an **Apps** section of the
  menu for the pilots their access rules let in, and open in a new tab. Each app has an address
  members open (from the manifest's `url`, or the site behind its first redirect URI) and a
  **Show in members' Apps menu** switch for bots and background services. Guests see none.
- **Import from Alliance Auth** (Admin → Import, superadmins). Export with the read-only
  `aa-sovrel-export` app or its script (`integrations/allianceauth/`), upload the file, read the
  preview, choose which Sovrel permissions stand in for AA's, then apply. Brings accounts,
  characters (matched by owner hash), States (AA's replace Sovrel's), groups, memberships,
  group requests and Discord links; importing a newer export later adds only what is new. No
  ESI tokens: pilots sign in and share their categories again. Migration 0045. See
  [Alliance Auth import](docs/design/aa-import.md).
- **Smart groups.** A group can have rules: a character in a corporation, alliance or faction,
  every character fully shared, in (or not in) another group, in a State, PAPs in the last N
  days, Discord linked. **Automatic** groups are filled by their rules; other groups with rules
  need them to pass to join or be approved. A member who stops passing gets 0 to 30 days of
  grace, then leaves; members added by hand stay and are flagged. Rules are edited under
  Access Control → Groups, with a preview. The Alliance Auth import brings Secure Groups over
  as rules. Migration 0046. See [Smart groups](docs/design/smart-groups.md).

### Changed

- **Guests see only their own pages and recruitment.** A pilot in the default State (Guest),
  unless a superadmin, now reaches only Overview, Characters, Services, Security and
  Recruitment. Everything else (Home, Groups, SRP, timers, fleets, doctrines, buyback and every
  management page) is hidden and refused by the server, and Guests hold no permissions, even
  from a group they're in. Moving into a member State opens the rest on the next request.

## v0.3.0 (2026-12-10)

### Upgrading from v0.2.1

- **Back up first.** Twelve migrations (0033 to 0044) run automatically at start: the local
  admin account, structures, timers, holding corporations, fleets, doctrines, SRP, buyback,
  the fit simulator's data file, the ESI token loan, and recruitment with the HR snapshot.
- Then `docker compose up -d --build` (or pull `ghcr.io/thrainkrilleve/sovrel:v0.3.0`).
- **Consent version 4.** The privacy policy now covers the HR snapshot. If your `.env` sets
  `CONSENT_POLICY_VERSION`, raise it to 4; pilots accept the policy again at their next
  sign-in.
- **New `backup` service** in Docker Compose: daily dumps into `BACKUP_DIR` (`./backups` by
  default). Copy that folder off the server. Optional settings in `.env.example`.
- **Outbound HTTPS to `registry.npmjs.org`** for the fit simulator's data file, fetched with
  the SDE. Without it, fits show no stats; everything else works.
- **Cloudflare Web Analytics:** if it is on for your domain, its injected script is blocked by
  Sovrel's Content Security Policy and shows as console errors. Turn off its automatic setup.

### New

- **Recruitment and applications.** A corporation's leaders write a recruiting page (headline,
  about us, requirements) with their own questions, and pick a recruiter group. Open pages are
  listed at `/join` and on the sign-in page; pilots apply with a character and follow their
  applications under **Recruitment**. Leaders and recruiters review under **Management →
  Applications**: claim, approve, reject, keep a private note, and open the applicant's account
  and report while the application is open. HR and superadmins see every corporation.
- **HR snapshot.** If a pilot with an application switches a category off, Sovrel keeps a
  read-only copy of what it held (at most 5,000 rows per table) for the people who may read
  their account, shown on the **HR snapshot** tab. The pilot never sees it; it is deleted when
  the category is shared again or after the report retention (180 days by default). The
  privacy policy says so, so the consent version is now **4**: if your `.env` sets
  `CONSENT_POLICY_VERSION`, raise it to 4 and pilots accept the policy again at their next
  sign-in. Migration 0044. See [Recruitment](docs/design/recruitment.md).
- **Fit simulator.** Each doctrine fit shows its ship stats: DPS and volley, EHP and
  resistances, capacitor, speed and align time, targeting and lock times, and CPU, powergrid
  and calibration use. Pick *All skills V* or one of your characters to see the fit with their
  real skills, plus anything they couldn't fit. Turn each module off, on, running or
  overheated (Bastion and siege modules too), pick the ammo or script in each module, and
  choose how many drones or fighter squadrons are out; the stats follow. Shield boost, armour
  and hull repair and passive shield recharge show in HP/s and EHP/s. Fits read from the game
  load the ammo in their cargo and keep their drones and fighters in their bays. Uses EVEShip.fit's dogma engine (MIT); the
  server fetches its data file (`@eveshipfit/sde` from the npm registry) with the SDE, so
  allow outbound HTTPS to `registry.npmjs.org`. Migration 0042. See
  [Operations → Doctrines and fittings](docs/wiki/Operations.md#doctrines-and-fittings).
- **ESI token loan for apps.** An app that signs in with Sovrel can borrow a short-lived EVE
  access token for a pilot's character (`POST /ext/v1/esi-token`), so it needs no EVE
  application of its own. Admins tick the categories on the app in **Admin → OIDC Clients**;
  pilots agree on the consent screen; only categories a character shares are lent, narrowed
  at EVE SSO to those scopes, never a refresh token. **Connected Services** shows what each app
  borrowed. Userinfo also gains `character_id`, `character_name`, `characters` and
  `app_access`, the claims Wormies reads. Migration 0043. See [ESI token loan](docs/design/esi-token-loan.md).
- **Ship replacement (SRP).** **My SRP** lists your characters' losses from the last 30
  days to claim, or takes a pasted killmail link, tied to a fleet or to the corporation or
  alliance that should pay. **SRP Payouts** lets leaders and `ops.srp.approve` holders approve
  with an amount or reject with a reason, mark claims paid in batches, and export the payment
  list. See [Operations → Ship replacement](docs/wiki/Operations.md#ship-replacement-srp).
- **Buyback.** Operations → Buyback. Leaders and `ops.buyback.manage` holders run a program
  for a page: a buyback character, a location, a share of Jita buy and a quote time. Pilots
  paste items, get a quote priced from the best Jita 4-4 buy orders, and contract to the
  buyback character with the quote's code; Sovrel checks the contract's price and items and
  marks it matched or flags the problem. See
  [Operations → Buyback](docs/wiki/Operations.md#buyback).
- **Doctrines and fittings.** Operations → Doctrines. Pilots with `ops.doctrines.manage` and
  leaders post doctrines for a page and add fits from an EFT paste or their saved fittings in
  game. Pilots copy a fit, save it to their own fittings in game, and see which of their
  characters can fly it and what skills are missing; leaders see who can fly it. Add
  `esi-fittings.read_fittings.v1` and `esi-fittings.write_fittings.v1` to your EVE
  application. See [Operations → Doctrines and fittings](docs/wiki/Operations.md#doctrines-and-fittings).
- **Fleets and PAPs.** Operations → Fleets & PAPs. FCs (`ops.fleets.manage`) and leaders
  create a fleet for a page; members see it. PAPs come from the FC's EVE fleet (tracked every 5
  minutes, the FC shares the new **Fleet command** category and is fleet boss) or from a PAP
  link pasted in fleet chat. Pilots see **My PAPs**; leaders see who was there and
  **Statistics** per pilot, corporation and fleet type, with a CSV export. Add
  `esi-fleets.read_fleet.v1` to your EVE application. See
  [Operations → Fleets and PAPs](docs/wiki/Operations.md#fleets-and-paps).
- **Reminders for Requested categories.** When Admin → Organisation sets a category to
  Requested, pilots see a card on Home and Characters listing what each character hasn't
  shared yet, with **Share** (one EVE sign-in) and **Not now**. Members & Compliance gets a
  column per Requested category (granted, no answer, declined, switched off, no token), a
  **No answer** filter, and the same columns in the CSV export. See
  [Operations → Consent and pilot data](docs/wiki/Operations.md#consent-and-pilot-data).
- **Languages.** The web app has a language menu (footer, and the sign-in screen). It starts in
  the language you picked, then your browser's language, then English. German, Russian and
  Chinese (Simplified) are the first other languages, on the menus, sign-in and the timer board; other
  pages are still English. Dates,
  numbers and countdowns follow the language; EVE time stays UTC. The docs have a language
  switcher too, with the home page in German, Russian and Chinese. Translators: Sovrel is on
  [Weblate](https://weblate.thrainkrill.space/engage/sovrel/); see
  [Languages](docs/design/i18n.md#translating-in-weblate).
- **Share several EVE categories with one sign-in.** On Characters, tick every category you
  want to share for a character, then press **Share N with one EVE sign-in**: one screen lists
  them and one EVE sign-in asks for all of them, instead of one sign-in per category.
  **Turn all on** and **Turn all off** switch every category for a character at once (turning
  all on ends in one sign-in for whatever isn't shared yet). A character page with several
  unshared sections has a **Share all** button. Admins can set every category to Off, Optional
  or Requested at once on Admin → Organisation. See
  [Operations → Consent and pilot data](docs/wiki/Operations.md#consent-and-pilot-data).
- **Automatic database backups.** A `backup` service in Docker Compose backs the database up
  daily (03:00 UTC, kept 14 days, into `./backups`), checks each backup and never deletes the
  last good ones. System Health shows the last good backup and warns when backups fail or
  stop. Copy the folder off the server. See [Operations → Backups](docs/wiki/Operations.md#backups).
- **Local admin account.** An optional superadmin that signs in without EVE, for when EVE
  sign-in is down or no EVE superadmin can sign in. Make it with
  `docker compose exec sovrel core-api admin init`: username, password, authenticator app and
  ten recovery codes. Sign in at `/admin-login`. It has no characters, sees only admin pages and
  Security, and always needs a second factor for dangerous actions. `core-api admin` also has
  `status`, `disable`, `enable`, `password`, `reset-mfa` and `recovery-codes`. Migration 0033
  adds its tables at start. See
  [Operations](docs/wiki/Operations.md#local-admin-account).
- **Structures** (Operations → Structures). Leaders connect a corporation with a Station
  Manager or Director character; Sovrel lists its Upwell structures with state, reinforcement
  timers, fuel and services, and keeps 90 days of structure notifications. With a Discord
  webhook set, attacks, reinforcements and fuel under 7, 3 and 1 days are posted there.
  Migration 0034 adds the tables. **Add `esi-corporations.read_structures.v1` to your EVE
  application** before connecting. See [Operations](docs/wiki/Operations.md#structures).
- **Timer board** (Operations → Timer Board). Structure and sovereignty timers for your
  corporation, alliance and coalition, each posted for one page and seen only by that page and
  the pages under it. Pilots with `ops.timers.manage` add timers for their own pages, leaders for
  the pages they lead; a time can be typed as EVE shows it (`1d 4h 30m`) or as EVE time.
  Reinforced, anchoring and unanchoring structures connected under Structures add their own
  timers, and so do reinforcement notifications for skyhooks, sovereignty hubs, customs offices
  and mercenary dens. Leaders set a Discord webhook per page: new timers are posted as they're
  added, with reminders at the times the page picks (24 h to 5 min before, an hour by default)
  and an optional `@here`, `@everyone` or role ping (picked from the Discord server's roles when
  the Discord bot is set up). Migrations 0035 and 0036 add the tables. See [Operations](docs/wiki/Operations.md#timer-board).

- **Holding corporations.** A corporation's CEO, directors or leadership group add the
  corporations it keeps outside the alliance on its Home page. Only that corporation's leaders
  see them, alongside their own wallets, structures and members. Alliance and coalition pages
  leave them out, and being in one gives no access. Timers from their structures go to the
  corporation's board. Migration 0037 adds the column. See
  [Operations](docs/wiki/Operations.md#holding-corporations).

### Fixed

- Updated `p521` for RUSTSEC-2026-0662. Only the passkey library uses it, to verify
  signatures; Sovrel never signs with a P-521 key.
- **HR Audit Queue** no longer fails (500) when it lists an applicant nobody has claimed.
- The sign-in page no longer asks Google for fonts that the Content Security Policy blocked
  anyway; pages use system fonts as before.
- The startup warning about requests without a client IP sharing one rate-limit bucket no
  longer shows on every start. Sovrel still warns when `TRUSTED_PROXIES` isn't set, or when a
  request really arrives without a client IP.

### Changed

- **Collapsible sidebar sections.** Click a section heading (Personal, Operations, Management,
  Admin) to fold it away. Each pilot's choice is remembered in this browser, and the section
  holding the page you're on always stays open.

## v0.2.1 (2026-12-08)

### Upgrading from v0.2.0

- **Check `.env` has `EVE_CLIENT_SECRET` and `PUBLIC_URL`.** Both are now required; Sovrel and
  Docker Compose stop at startup and name the missing one. Installs that followed the
  Installation guide already set both.
- Then `docker compose up -d --build` (or pull `ghcr.io/thrainkrilleve/sovrel:v0.2.1`). One
  new table (`scope_answers`, migration 0032) is added automatically at start.
- **Sign-in now asks EVE only for identity and corporation roles.** Tokens pilots already have
  keep what they share. New pilots and new alts share other categories from the pages that
  need them. Check Admin → Organisation: a saved list became Requested (listed categories) and
  Optional (the rest).
- Optional: `UPDATE_CHECK=off` in `.env` if this server shouldn't ask GitHub for new releases.

### New

- **Update notice.** System Health shows the version this server runs and, once a day, checks
  GitHub for the latest Sovrel release. When a newer one is out it says so and links the
  release notes. Nothing about the install is sent; `UPDATE_CHECK=off` stops the check. See
  [Telemetry → Update check](docs/wiki/Telemetry.md#update-check).
- **A smaller sign-in.** Signing in asks EVE only for identity and corporation roles. Every
  other category is shared per character from the section that needs it (or from Characters),
  after a short screen for that one category. EVE's page must be answered with that same
  character. A later sign-in keeps what a character already shares. Pilots can answer
  **Not now**. HR applications still ask for everything. See
  [Scope model](docs/design/scope-model.md).
- **Category levels.** Admin → Organisation sets each category to Off, Optional or Requested,
  instead of a sign-in list. A saved list carries over: listed categories become Requested,
  the rest Optional.

### Changed

- `EVE_CLIENT_SECRET` and `PUBLIC_URL` are now required. Sovrel and Docker Compose stop at
  startup and name the missing setting.
- The app's logo and name read "S" and "SOVREL" (they still said "N" and "EVE SOVREL").
- Docker Compose passes `TELEMETRY_URL` through, so `TELEMETRY_URL=off` in `.env` works there.
- Admin → OIDC Clients has Copy buttons for the client ID and a new secret.
- Release images build each platform on a native runner instead of emulating arm64, so a
  release takes minutes instead of about an hour.
- The image builds the web UI once instead of once per platform, and keeps a separate build
  cache per platform.
- The telemetry Worker serves only on its custom domain (`workers_dev = false`).

### Docs

- Wider pages and roomier tables on the docs site.
- Getting Help links GitHub issues, and the security policy for vulnerabilities.
- New screenshots.
- `BIND_ADDR`: the documented default is now the real one, `127.0.0.1:8080`.

## v0.2.0 (2026-12-07)

### Upgrading from v0.1.0

EVE Nexus is renamed Sovrel. This is a fresh start: create a new database and a new `.env`
from `.env.example`; the database, roles, Compose project, cookies, token prefixes and
settings are all renamed.

- **Start from a new database.** The database is now `sovrel`, owned by `sovrel_owner`, and the
  app connects as `sovrel_app`. Migrations were edited once for the rename, so a v0.1.0 database
  won't start. Stop the old stack (`docker compose down`), then `docker compose up -d --build`:
  the renamed Compose project starts on new volumes ([Installation](docs/wiki/Installation.md)).
- **Make a new `.env`** from `.env.example`. Settings that started with the old name now start
  with `SOVREL_` (`SOVREL_DOMAIN`, `SOVREL_PORT`, …). `CONSENT_POLICY_VERSION` defaults to `3`.
- **The Compose service is `sovrel`.** If you use a Cloudflare Tunnel, set the public hostname's
  service to `http://sovrel:8080`.
- **Everyone signs in again, and outside apps need new client IDs and secrets.** Cookies and
  token prefixes (`svc_`, `svs_`, `svat_`, `svrt_`, `svcd_`) changed.
- The image is now `ghcr.io/thrainkrilleve/sovrel`.

### New

- **Read API v1 for outside apps.** `GET /ext/v1/me`, `/ext/v1/me/groups` and
  `/ext/v1/me/characters` with an OIDC access token, and a new `characters` scope. Unknown
  `/ext` paths answer a JSON 404. See [Read API](docs/design/read-api.md).
- **Privacy policy page** at `/privacy`, readable without signing in. The sign-in screen links
  to it and says that continuing means agreeing to it.
- **Opt-in telemetry** now has a working default receiver. It stays off until a superadmin turns
  it on. See [Telemetry](docs/wiki/Telemetry.md).

### Changed

- **Background-check reports are kept after a category is switched off.** Sovrel still deletes
  the data itself and stops new checks on it, but findings already made are kept as a record
  until the retention window ends (180 days by default, at most a year).
- **The "Who sees it" line for background checks is fixed:** leaders can read a report unless the
  pilot holds a higher post than they do.
- **The Security page says plainly** that "MFA required" needs a passkey or security key on your
  own account, and that an authenticator app is optional. The switch stays greyed out until you
  have one.

### Fixed

- An authenticator code now counts as proof on a sign-in that had never proved a second factor.
  Before, the code was accepted but forgotten, so an account with only an authenticator app
  couldn't add a passkey.

### Docs and project

- Docs site home rewritten. Install commands fixed (`POSTGRES_APP_PASSWORD`, the owner role for
  the superadmin, backup and restore commands). Requirements list Docker and the optional
  outbound hosts.
- Governance, code of conduct, architecture and assurance case documents; a coverage workflow;
  OpenSSF Best Practices passing badge; Scorecard on pull requests.

## v0.1.0 (2026-12-06)

First public release, as EVE Nexus: a signed multi-arch container image on GHCR with an SBOM
and build provenance.
