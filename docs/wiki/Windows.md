<!-- SPDX-FileCopyrightText: 2026 Thrainkrilleve -->
<!-- SPDX-License-Identifier: AGPL-3.0-only -->

# Windows without Docker (preview)

Sovrel can also run straight on Windows Server as a service, with no Docker. One command installs
Sovrel, PostgreSQL 18, daily encrypted backups and HTTPS (Caddy or a Cloudflare Tunnel), and
leaves you with a working sign-in page.

**This is a preview.** Docker Compose ([Installation](Installation.md)) stays the default and
best-tested way to run Sovrel. Choose Windows without Docker if your server runs Windows and you
don't want Docker on it. Both use the same database, backups and keys, so you can
[move from one to the other](#moving-from-docker).

## Before you start

- **Windows Server 2022 or 2025, 64-bit (x64).** These are the only ones we have tested. The
  installer also runs on Windows 11 and Windows 10 22H2, but nobody has tested Sovrel there, so
  don't rely on it. Windows on ARM doesn't work. The rest of [Requirements](Requirements.md) (memory,
  network) is the same as for Docker. Setup needs 3 GB free on the system drive; 20 GB is a
  better start, for the database and backups.
- **An administrator account.** Setup adds programs, services and, with Caddy, firewall rules.
- **Not a machine already running Sovrel in Docker.** To move one, see
  [Moving from Docker](#moving-from-docker).
- **An EVE application,** made as in [Installation, step 1](Installation.md#1-register-an-eve-application).
  Keep its Client ID and Secret Key at hand.
- **How pilots will reach it:** a Cloudflare Tunnel (a domain on Cloudflare, no open ports),
  Caddy (ports 80 and 443 open, and DNS pointing at the server), a proxy you already run, or
  no address at all, to try it out on the server itself.
- **A server that stays on.** Sovrel is only reachable while Windows runs, so make sure it never
  goes to sleep.

## Install

Right-click Start, choose **Terminal (Admin)** or **Windows PowerShell (Admin)**, and run:

```powershell
irm https://github.com/Thrainkrilleve/Sovrel/releases/latest/download/install.ps1 | iex
```

To read the script first:

```powershell
irm https://github.com/Thrainkrilleve/Sovrel/releases/latest/download/install.ps1 -OutFile install.ps1
notepad install.ps1
powershell -ExecutionPolicy Bypass -File install.ps1
```

The script checks the machine, downloads the newest release for it and checks it against the
release's signed list of files. With [`cosign`](https://docs.sigstore.dev/cosign/system_config/installation/)
installed it also checks the signature; `$env:SOVREL_REQUIRE_SIGNATURE = '1'` makes it stop
without `cosign`. Then it starts `sovrel setup`, which:

1. **Asks its questions** in the terminal: the public address, the EVE application, and how
   pilots reach Sovrel. `sovrel setup --web` asks them on a page in the server's own
   browser instead.
2. **Shows its plan:** every program, file, service and firewall rule it will add. Nothing
   changes until you say yes.
3. **Installs and starts** everything, takes the first backup and checks the result. PostgreSQL
   takes the longest, a few minutes.
4. **Shows the backup secret key, once.** Backups are encrypted to it and the server doesn't
   keep it. Save it in a password manager or somewhere off the server now: without it, no backup
   can be restored.
5. **Shows the setup link.** Open it and sign in with EVE: that character becomes superadmin.
   It works once.

A scripted install needs no questions. Every one has an option (`sovrel setup --help`):

```powershell
$env:EVE_CLIENT_ID = '...'
$env:EVE_CLIENT_SECRET = '...'
irm https://github.com/Thrainkrilleve/Sovrel/releases/latest/download/install.ps1 -OutFile install.ps1
powershell -ExecutionPolicy Bypass -File install.ps1 --public-url https://auth.example.com --https caddy --yes
```

**PostgreSQL 18 is already on the server?** Setup can add Sovrel's database to it. Put the
password of its `postgres` user in `$env:SOVREL_POSTGRES_PASSWORD` first. Keeping that server up
to date stays your job.

Running `sovrel setup` again later repairs the install: it puts missing or changed services,
folders and permissions back, and asks nothing.

### If Windows warns about Sovrel

Sovrel's programs for Windows aren't code-signed yet. If you download the zip in a browser and
start `sovrel.exe` yourself, SmartScreen can say **Windows protected your PC**, and some
antivirus programs are suspicious of new, unsigned programs. The install command above normally
doesn't show the SmartScreen warning.

The warning says that Windows doesn't know the publisher, not that something was found. What
shows a file is really ours is the release's `SHA256SUMS`, which is signed by Sovrel's release
workflow. The install script compares the download with it. To check a zip yourself:

```powershell
Get-FileHash sovrel-<release>-windows-x64.zip
```

The hash must be the one listed for that file in `SHA256SUMS` on the
[release page](https://github.com/Thrainkrilleve/Sovrel/releases). If it is, choose **More info**
and **Run anyway**. If it isn't, delete the file and [tell us](Getting-Help.md). Don't turn off
SmartScreen or your antivirus for Sovrel.

## What it puts where

| | |
|---|---|
| `C:\Program Files\Sovrel\releases\<version>` | The releases on disk (the running one and the one before) |
| `C:\Program Files\Sovrel\current` | Points at the running release, and is on the system `PATH` |
| `C:\Program Files\Sovrel\components` | Caddy or `cloudflared`, when you chose one |
| `C:\ProgramData\Sovrel\sovrel.env` | Settings ([Configuration](Configuration.md)) |
| `C:\ProgramData\Sovrel\credentials\` | The secrets: the vault key, the EVE Secret Key, the database passwords, the setup link's token |
| `C:\ProgramData\Sovrel\backup.env` | The backup's settings, including the off-site copy |
| `C:\ProgramData\Sovrel\backups` | The daily backups, encrypted |
| `C:\ProgramData\Sovrel\logs` | The logs, 14 days of them |
| `C:\ProgramData\Sovrel\state` | The update record |
| `Sovrel` | The service that runs Sovrel, as `LocalService` with few rights |
| `SovrelBackup` | The service that makes the daily backup |
| `postgresql-x64-18` | PostgreSQL 18 (or the version you moved to, below), reached only from this machine |
| `SovrelCaddy` or `SovrelTunnel` | The service for HTTPS, when you chose it |

Only administrators, Windows itself and the one service that needs a file can read the settings,
secrets, backups and logs.

## Everyday commands

Run these in PowerShell opened **as administrator**. The IT page (Admin → IT, **Host commands**)
shows them too, with copy buttons.

| To… | Run |
|---|---|
| See what's running | `sovrel status` |
| Check the whole install | `sovrel doctor` |
| Read Sovrel's log | `sovrel logs -n 200` (follow it: `-f`) |
| Read another log | `sovrel logs --backup`, `--update`, `--tunnel` or `--caddy` |
| Back up now | `sovrel backup` |
| List the backups | `sovrel restore` |
| Restart Sovrel | `Restart-Service Sovrel` |
| See the local admin account | `sovrel admin status` ([Local admin](Local-Admin.md)) |
| Clear an admin's second factor | `sovrel mfa-reset "Character Name"` |
| See the versions of PostgreSQL, Caddy and `cloudflared` | `sovrel components` ([below](#postgresql-caddy-and-cloudflared)) |
| Move to a newer PostgreSQL | `sovrel upgrade postgres` ([below](#postgresql-versions)) |

Every command explains itself with `--help`. If PowerShell doesn't know `sovrel`, open a new
window: the `PATH` is read when it opens.

## Updates

```powershell
sovrel update
```

It finds the newest release, checks its signature, and asks before it starts. Then it backs up,
stops Sovrel, updates the database, switches to the new release and waits for it to answer. If
the new release doesn't start, it puts the database and the old release back by itself, in the
same run, and says why. `sovrel update --check` shows what an update would do without changing
anything.

**If an update is cut off** by a reboot or a closed terminal, run `sovrel update` again. It finishes the
update; `sovrel rollback` undoes it.

**Undo an update:** `sovrel rollback`. If the update didn't change the database, the old release
simply starts again and nothing is lost. If it did, the backup taken just before the update is
restored, so anything written since is lost; it tells you how long ago that was before it asks.
It needs the backup secret key: `--key-file`, or it asks you to paste it.

**Automatic updates:**

```powershell
sovrel update policy patch --window 03:00-05:00
```

`patch` takes only patch releases (0.7.0 to 0.7.1), `all` takes every release, `off` turns them
off. The window is in UTC. A task in Task Scheduler (`\Sovrel\Update`) checks every hour,
starting after your first update by hand. A release that needs a manual step is never installed
automatically; Sovrel tells your Discord channel (`OPS_DISCORD_WEBHOOK` in
`C:\ProgramData\Sovrel\backup.env`) instead.

A release that failed on this install, or that you rolled back, isn't tried again automatically.
The next release is, or run the update by hand.

Once they are set up, **Admin → IT** can turn them off and on again
([how](Server-Health.md#automatic-updates)).

Windows Update keeps updating Windows itself. After a restart, Sovrel's services start by
themselves, before anyone signs in.

### PostgreSQL, Caddy and cloudflared

Windows has no package manager that keeps these up to date, so Sovrel does it. Each release names
the versions it was tested with, and `sovrel update` moves them there when it's done. To do that
without a Sovrel update:

```powershell
sovrel components          # what is installed, and what this release was tested with
sovrel components update
```

A newer PostgreSQL 18 means a backup and a few minutes without Sovrel. If a new Caddy or
`cloudflared` doesn't keep running, the one before comes back. A PostgreSQL that was on the
machine before Sovrel is left alone.

## Backups

A backup runs every day (at 03:00 UTC unless you chose another hour), encrypted to your backup
key, and the last 14 days are kept in `C:\ProgramData\Sovrel\backups`. The IT page shows the
newest one.

**A copy off the server:** fill in the four `BACKUP_S3_*` lines in
`C:\ProgramData\Sovrel\backup.env` (any S3-compatible storage: Cloudflare R2, Backblaze B2,
MinIO, AWS S3), then run `Restart-Service SovrelBackup` and `sovrel backup`, and check
`sovrel logs --backup`.

**Restore a backup:**

```powershell
sovrel restore                       # list them
sovrel restore <file>.dump.age --key-file C:\path\to\backup.key
```

It backs up the database as it is now first, puts the backup in its place, updates it to the
running release, and starts Sovrel again. More about keys: [Keys](Keys.md).

## PostgreSQL versions

New installs get PostgreSQL 18. To move to a newer version Sovrel supports (19):

```powershell
sovrel upgrade postgres --check   # what it would do
sovrel upgrade postgres
```

It installs the new version beside the old one. Sovrel is down meanwhile, a few minutes for most
sites. It backs up first, copies the database, and compares every table row by row before
anything switches. If anything differs, or Sovrel isn't healthy on the new version, it starts
again on the old one, unchanged. Changes you made to the old version's `postgresql.conf` are
listed for you to add again. This works only for a PostgreSQL that Sovrel's setup installed and
that holds no other databases.

The old version is kept, stopped, so you can go back:

| To… | Run |
|---|---|
| Go back to the old version, keeping everything written since | `sovrel upgrade postgres --rollback` |
| Remove the old version and free its disk | `sovrel upgrade postgres --forget-old` |
| Finish a run that was interrupted | `sovrel upgrade postgres --resume` |
| Undo a run that was interrupted | `sovrel upgrade postgres --abort` |

Until an interrupted run is finished or undone, `update`, `rollback`, `restore`, `backup` and
`setup` refuse to start.

## Changing a setting

Change the address, how pilots reach it over HTTPS, the local port or the EVE application with one
command, on the installed Sovrel:

```powershell
sovrel setup --public-url https://auth.example.com
```

The options are those of the install (`--https`, `--port`, `--eve-client-id`, …). Everything that
depends on the setting follows: Sovrel's listener, Caddy or the tunnel with its DNS record, and
the services. Setup shows what will change and asks first, and at the end lists what only you can
do, such as the callback URL of your EVE application.

For the other settings, open `C:\ProgramData\Sovrel\sovrel.env` in an editor started as administrator (the settings are
those in [Configuration](Configuration.md)), then run `Restart-Service Sovrel`. Secrets are files
in `C:\ProgramData\Sovrel\credentials\sovrel\`, one per secret; after changing one, restart the
same way. If you chose the Cloudflare Tunnel without giving it a token, give it one later with
`sovrel setup --tunnel-token <token>`. Who runs the site and how to reach them, for the privacy
page, are `SITE_OPERATOR` and `SITE_CONTACT` in the same file.

## Moving from Docker

Both installs use the same database, backup format and vault key, so a move is a backup and a
restore. It goes to another machine: setup refuses one where Sovrel already runs in Docker.

**We haven't tested the whole move yet,** only backing up and restoring on each kind of install.
Keep the Docker server and its backups until the new one works.

On the Docker server, in the install folder:

1. Stop Sovrel, so nothing is written after the backup: `docker compose stop sovrel`.
2. Back up: `docker compose exec backup sh /usr/local/bin/backup.sh now`. The newest file in
   `./backups` is it.
3. Copy that file to the new machine, and note the `VAULT_MASTER_KEYS` line from `.env`. You also
   need the backup secret key you saved when you installed.

On the new machine, in an administrator PowerShell:

4. Install with the [command above](#install), with the same public address, the same EVE
   application and the same way in. For a Cloudflare Tunnel, give setup no token yet (step 7).
5. Put the old vault key in place of the new one, so the ESI tokens in the backup can be read:

    ```powershell
    Stop-Service Sovrel
    Set-Content C:\ProgramData\Sovrel\credentials\sovrel\vault-master-keys '<the VAULT_MASTER_KEYS value>' -NoNewline -Encoding ascii
    ```

6. Restore the backup. This starts Sovrel again:

    ```powershell
    Copy-Item <file>.dump.age C:\ProgramData\Sovrel\backups\
    sovrel restore <file>.dump.age --key-file C:\path\to\backup.key
    ```

7. Point your DNS at the new machine. With a Cloudflare Tunnel, stop the old connector
   (`docker compose stop cloudflared`) and run `sovrel setup --tunnel-token <token>` with the
   same connector token on the new machine.
8. Sign in and check Admin → IT. Keep the Docker install, stopped, until you're sure.

## Removing Sovrel

`sovrel service remove` removes Sovrel's services, its scheduled task and its firewall rules.
Your data stays in `C:\ProgramData\Sovrel` and in PostgreSQL, and `sovrel setup` brings the
install back.

To remove everything for good, uninstall PostgreSQL in Windows Settings → Apps, unless something
else uses it, then delete `C:\Program Files\Sovrel` and `C:\ProgramData\Sovrel`. That deletes the
backups on this machine and the vault key too. PostgreSQL's uninstaller leaves its data folder,
in `C:\Program Files\PostgreSQL`, for you to delete.

## When something's wrong

Start with `sovrel doctor`: it checks the services, the settings and their permissions, health,
the newest backup, the clock and free disk, and says what to do about each problem. Then the logs
(`sovrel logs`), and [Troubleshooting](Troubleshooting.md). A service that doesn't start also
leaves a note in Event Viewer, under Windows Logs → Application. When you ask for help, say it's
the Windows install without Docker, and include `sovrel status`.
