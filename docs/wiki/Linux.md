<!-- SPDX-FileCopyrightText: 2026 Thrainkrilleve -->
<!-- SPDX-License-Identifier: AGPL-3.0-only -->

# Linux without Docker (preview)

Sovrel can also run straight on a Linux server as a system service, with no Docker. One command
installs Sovrel, PostgreSQL 18, daily encrypted backups and HTTPS (Caddy or a Cloudflare
Tunnel), and leaves you with a working sign-in page.

**This is a preview.** Docker Compose ([Installation](Installation.md)) stays the default and
best-tested way to run Sovrel. Choose Linux without Docker if you don't want Docker on the
server, or want fewer moving parts on a small VPS. Both use the same database, backups and keys,
so you can [move from one to the other](#moving-from-docker).

## Before you start

- **A tested system:** Debian 12 or 13, or Ubuntu 24.04 or 26.04, on `amd64`. On `arm64`, only
  Debian 13 has been fully tested. Other Debian-based systems with glibc 2.36 or newer may work;
  setup tells you they aren't tested ([what we have tested](Requirements.md#what-we-have-tested)).
  Ubuntu 22.04, Debian 11 and Alpine don't work. The rest of
  [Requirements](Requirements.md) (memory, disk, network) is the same as for Docker.
- **A virtual machine or a real server,** not a container. systemd inside most containers can't
  hand Sovrel its secrets; setup checks this and stops before it changes anything.
- **`sudo` (root).** Setup adds packages, users and services.
- **Not a server already running Sovrel in Docker.** To move one, see
  [Moving from Docker](#moving-from-docker).
- **An EVE application,** made as in [Installation, step 1](Installation.md#1-register-an-eve-application).
  Keep its Client ID and Secret Key at hand.
- **How pilots will reach it:** a Cloudflare Tunnel (a domain on Cloudflare, no open ports),
  Caddy (ports 80 and 443 open, and DNS pointing at the server), a proxy you already run, or
  no address at all, to try it out on the server itself.

## Install

Run this on the server:

```bash
curl -fsSL https://github.com/Thrainkrilleve/Sovrel/releases/latest/download/install.sh | sudo sh
```

To read the script first:

```bash
curl -fsSLO https://github.com/Thrainkrilleve/Sovrel/releases/latest/download/install.sh
less install.sh
sudo sh install.sh
```

The script checks the server, downloads the newest release for it and checks it against the
release's signed list of files. With [`cosign`](https://docs.sigstore.dev/cosign/system_config/installation/)
installed it also checks the signature; `SOVREL_REQUIRE_SIGNATURE=1` makes it stop without
`cosign`. Then it starts `sovrel setup`, which:

1. **Asks its questions** in the terminal: the public address, the EVE application, and how
   pilots reach Sovrel. `sudo sovrel setup --web` asks them on a page instead (on the server's
   `127.0.0.1`; from your own computer, `ssh -L 9000:127.0.0.1:9000 <server>` first).
2. **Shows its plan:** every package, user, file and service it will add. Nothing changes until
   you say yes.
3. **Installs and starts** everything, takes the first backup and checks the result.
4. **Shows the backup secret key, once.** Backups are encrypted to it and the server doesn't
   keep it. Save it in a password manager or somewhere off the server now: without it, no backup
   can be restored.
5. **Shows the setup link.** Open it and sign in with EVE: that character becomes superadmin.
   It works once.

A scripted install is one line. Every question has an option (`sovrel setup --help`):

```bash
curl -fsSL https://github.com/Thrainkrilleve/Sovrel/releases/latest/download/install.sh \
  | sudo EVE_CLIENT_ID=... EVE_CLIENT_SECRET=... sh -s -- \
    --public-url https://auth.example.com --https caddy --yes
```

Running `sudo sovrel setup` again later repairs the install: it puts missing or changed services,
folders and permissions back, and asks nothing.

## What it puts where

| | |
|---|---|
| `/opt/sovrel/releases/<version>` | The releases on disk (the running one and the one before) |
| `/opt/sovrel/current` | Points at the running release; `/usr/local/bin/sovrel` is a link to it |
| `/etc/sovrel/sovrel.env` | Settings ([Configuration](Configuration.md)) |
| `/etc/sovrel/credentials/` | The secrets: the vault key, the EVE Secret Key, the setup link's token (root only) |
| `/etc/sovrel/backup.env` | The backup's settings, including the off-site copy |
| `/var/lib/sovrel/backups` | The daily backups, encrypted |
| `/var/lib/sovrel/state` | The update record and log |
| `sovrel.service` | Sovrel, as the `sovrel` user, sandboxed by systemd |
| `sovrel-backup.timer` | The daily backup |
| `postgresql@18-main` | PostgreSQL 18 (or the version you moved to, below), reached only through its local socket, without passwords |
| `caddy.service` or `sovrel-cloudflared.service` | HTTPS, when you chose it |

## Everyday commands

The IT page (Admin → IT, **Host commands**) shows these too, with copy buttons.

| To… | Run |
|---|---|
| See what's running | `sudo sovrel status` |
| Check the whole install | `sudo sovrel doctor` |
| Read Sovrel's log | `sudo sovrel logs -n 200` (follow it: `-f`) |
| Read another log | `sudo sovrel logs --backup`, `--update`, `--tunnel` or `--caddy` |
| Back up now | `sudo sovrel backup` |
| List the backups | `sudo sovrel restore` |
| See the local admin account | `sudo sovrel admin status` ([Local admin](Local-Admin.md)) |
| Clear an admin's second factor | `sudo sovrel mfa-reset "Character Name"` |
| Move to a newer PostgreSQL | `sudo sovrel upgrade postgres` ([below](#postgresql-versions)) |

Every command explains itself with `--help`.

## Updates

```bash
sudo sovrel update
```

It finds the newest release, checks its signature, and asks before it starts. Then it backs up,
stops Sovrel, updates the database, switches to the new release and waits for it to answer. If
the new release doesn't start, it puts the database and the old release back by itself, in the
same run, and says why. `sudo sovrel update --check` shows what an update would do without
changing anything.

**If an update is cut off** by a reboot or a closed terminal, run `sudo sovrel update` again. It finishes the
update; `sudo sovrel rollback` undoes it.

**Undo an update:** `sudo sovrel rollback`. If the update didn't change the database, the old
release simply starts again and nothing is lost. If it did, the backup taken just before the
update is restored, so anything written since is lost; it tells you how long ago that was before
it asks. It needs the backup secret key: `--key-file`, or it asks you to paste it.

**Automatic updates:**

```bash
sudo sovrel update policy patch --window 03:00-05:00
```

`patch` takes only patch releases (0.7.0 to 0.7.1), `all` takes every release, `off` turns them
off. The window is in UTC. An hourly timer checks, starting after your first update by hand. A
release that needs a manual step is never installed automatically; Sovrel tells your Discord
channel (`OPS_DISCORD_WEBHOOK` in `/etc/sovrel/backup.env`) instead.

A release that failed on this install, or that you rolled back, isn't tried again automatically.
The next release is, or run the update by hand.

Once they are set up, **Admin → IT** can turn them off and on again
([how](Server-Health.md#automatic-updates)).

## Backups

A backup runs every day (at 03:00 UTC unless you chose another hour), encrypted to your backup
key, and the last 14 days are kept in `/var/lib/sovrel/backups`. The IT page shows the newest
one.

**A copy off the server:** fill in the four `BACKUP_S3_*` lines in `/etc/sovrel/backup.env`
(any S3-compatible storage: Cloudflare R2, Backblaze B2, MinIO, AWS S3), then run
`sudo sovrel backup` and check `sudo sovrel logs --backup`.

**Restore a backup:**

```bash
sudo sovrel restore                       # list them
sudo sovrel restore <file>.dump.age --key-file /path/to/backup.key
```

It backs up the database as it is now first, puts the backup in its place, updates it to the
running release, and starts Sovrel again. More about keys: [Keys](Keys.md).

## PostgreSQL versions

New installs get PostgreSQL 18. To move to a newer version Sovrel supports (19):

```bash
sudo sovrel upgrade postgres --check   # what it would do
sudo sovrel upgrade postgres
```

Sovrel is down while it copies, about a minute for most sites. It backs up first, copies the
database into the new version beside the old one, and compares every table row by row before
anything switches. If anything differs, or Sovrel isn't healthy on the new version, it starts
again on the old one, unchanged. Settings you put in the old version's `conf.d` folder are
carried over; other changes to its `postgresql.conf` are listed for you to add again.

The old version is kept, stopped, so you can go back:

| To… | Run |
|---|---|
| Go back to the old version, keeping everything written since | `sudo sovrel upgrade postgres --rollback` |
| Remove the old version and free its disk | `sudo sovrel upgrade postgres --forget-old` |
| Finish a run that was interrupted | `sudo sovrel upgrade postgres --resume` |
| Undo a run that was interrupted | `sudo sovrel upgrade postgres --abort` |

Until an interrupted run is finished or undone, `update`, `rollback`, `restore`, `backup` and `setup` refuse
to start.

## Changing a setting

Change the address, how pilots reach it over HTTPS, the local port or the EVE application with one
command, on the installed Sovrel:

```bash
sudo sovrel setup --public-url https://auth.example.com
```

The options are those of the install (`--https`, `--port`, `--eve-client-id`, …). Everything that
depends on the setting follows: Sovrel's listener, Caddy or the tunnel with its DNS record, and
the services. Setup shows what will change and asks first, and at the end lists what only you can
do, such as the callback URL of your EVE application.

For the other settings, edit `/etc/sovrel/sovrel.env` (the settings are those in [Configuration](Configuration.md)), then
`sudo systemctl restart sovrel`. Secrets are files in `/etc/sovrel/credentials/`, one per secret;
after changing one, restart the same way. If you chose the Cloudflare Tunnel without giving it a
token, give it one later with `sudo sovrel setup --tunnel-token <token>`. Who runs the site and
how to reach them, for the privacy page, are `SITE_OPERATOR` and `SITE_CONTACT` in the same file.

## Moving from Docker

Both installs use the same database, backup format and vault key, so a move is a backup and a
restore. It goes to a new server: setup refuses a server where Sovrel already runs in Docker.

**We haven't tested the whole move yet,** only backing up and restoring on each kind of install.
Keep the Docker server and its backups until the new one works.

On the Docker server, in the install folder:

1. Stop Sovrel, so nothing is written after the backup: `docker compose stop sovrel`.
2. Back up: `docker compose exec backup sh /usr/local/bin/backup.sh now`. The newest file in
   `./backups` is it.
3. Copy that file to the new server, and note the `VAULT_MASTER_KEYS` line from `.env`. You also
   need the backup secret key you saved when you installed.

On the new server:

4. Install with the [one line above](#install), with the same public address, the same EVE
   application and the same way in. For a Cloudflare Tunnel, give setup no token yet (step 7).
5. Put the old vault key in place of the new one, so the ESI tokens in the backup can be read:

    ```bash
    sudo systemctl stop sovrel
    sudo sh -c 'umask 077; printf "%s" "<the VAULT_MASTER_KEYS value>" > /etc/sovrel/credentials/vault-master-keys'
    ```

6. Restore the backup. This starts Sovrel again:

    ```bash
    sudo cp <file>.dump.age /var/lib/sovrel/backups/
    sudo sovrel restore <file>.dump.age --key-file /path/to/backup.key
    ```

7. Point your DNS at the new server. With a Cloudflare Tunnel, stop the old connector
   (`docker compose stop cloudflared`) and run `sudo sovrel setup --tunnel-token <token>` with
   the same connector token on the new server.
8. Sign in and check Admin → IT. Keep the Docker install, stopped, until you're sure.

## When something's wrong

Start with `sudo sovrel doctor`: it checks the services, the settings and their permissions,
health, the newest backup, the clock and free disk, and says what to do about each problem.
Then the logs (`sudo sovrel logs`), and [Troubleshooting](Troubleshooting.md). When you ask for
help, say it's the Linux install without Docker, and include `sudo sovrel status`.
