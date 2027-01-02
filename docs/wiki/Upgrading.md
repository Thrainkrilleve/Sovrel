<!-- SPDX-FileCopyrightText: 2026 Thrainkrilleve -->
<!-- SPDX-License-Identifier: AGPL-3.0-only -->

# Upgrading

Move an install to a new Sovrel release.

**Without Docker,** it's `sudo sovrel update` on [Linux](Linux.md#updates) and `sovrel update` on
[Windows](Windows.md#updates). Those pages also cover undoing an update and automatic updates. This
page is for Docker.

## Upgrading

Read the release notes on the [releases page](https://github.com/Thrainkrilleve/Sovrel/releases)
first. Then, in the folder the installer wrote, start the newest installer with the same line
as for the install:

```bash
docker run --rm -it --pull always -p 127.0.0.1:9000:9000 -v "${PWD}:/work" -v /var/run/docker.sock:/var/run/docker.sock ghcr.io/thrainkrilleve/sovrel-installer:latest
```

Choose **Update** (in the menu, or on the browser page). It shows what will change, asks for
any new setting that needs a value of yours, and then:

1. checks that every new Sovrel image is signed by the Sovrel release workflow, and refuses any
   that isn't, before anything changes;
2. downloads the new images;
3. takes a backup, with its offsite copy when one is set up;
4. takes a rollback copy of the database inside the installer, encrypted to a key made for
   this update and kept only in memory. Both are deleted when the update ends;
5. writes the new `docker-compose.yml` (the old one becomes `docker-compose.yml.bak`) and adds
   new settings to `.env`;
6. starts the new release, recreating only the services whose image changed, and waits until
   every service is healthy;
7. if anything fails, puts `docker-compose.yml` and `.env` back, restores the database from the
   rollback copy if new database changes ran, and starts the old release again.

If an update is cut off halfway, by a reboot or a closed terminal, run `update` again: it says so
and finishes it. `rollback` goes back to the old release instead.

The result is added to `updates.log` in the folder, and sent to the operations Discord webhook
when `OPS_DISCORD_WEBHOOK` is set. Then check **Admin → IT**.

Without a terminal, the same is one command: add `update --check` to see what would change, or
`update --yes` to run it. New required settings come from `-e NAME=value`, and
`--keep-image yes|no` answers the `SOVREL_IMAGE` question.

The update stops, and changes nothing, when:

- the release notes' manual step applies (the installer shows it),
- the new release moves PostgreSQL to a new major version (that needs a dump and restore),
- the install has no backup key (choose **Set up the backup key** first),
- the folder is a git checkout (below).

**Keep using the same folder.** The database volume is found from any folder, because the
project name is fixed (`name: sovrel`). But backups go to `./backups` next to the compose file
unless `BACKUP_DIR` says otherwise. In a new folder, the old backups would be left behind and
the IT page would show none.

**Check first, any time.** **Check this install** in the menus or on the page (`doctor` as a
command) checks the settings, the services, the address, disk space, the backups, the clock
and the images' signatures, and says what to do about each problem. `start` runs the settings
checks itself and refuses to start on a failure.

### Undoing an update

An update that finished but turns out wrong can be undone with **Undo the last update** in the
menus or on the page, or `rollback` (`rollback --check` only says what it would do). Each
finished update keeps the files of the release it left, and the name of the backup from step 3,
in `.sovrel/` in the install folder. Rollback:

1. checks the old release's images are signed;
2. if the update ran database changes, restores the backup from step 3, after a backup of the
   database as it is now. **Everything written since the update is lost** then, and rollback
   asks for the backup secret key (or `-e BACKUP_KEY`). It says how long ago the update was
   before it asks to go ahead. An update without database changes is undone without touching
   the database, so nothing is lost;
3. puts the old `docker-compose.yml` and `.env` back;
4. starts the old release. If any step fails, the newer release is put back and started.

Only the last update can be undone, once. It is recorded in `updates.log`, sent to Discord, and
shown on **Admin → IT**.

### Automatic updates

Off unless you turn them on. **Automatic updates** in the menus, or:

```bash
docker run --rm -it -v "${PWD}:/work" -v /var/run/docker.sock:/var/run/docker.sock \
  ghcr.io/thrainkrilleve/sovrel-installer:latest update policy patch --window 03:00-05:00
```

- `off`: updates are run by hand. Admin → IT says when a release is out.
- `patch`: patch releases only (0.7.0 to 0.7.1). Anything bigger waits for you.
- `all`: every release.

`--window` is when updates may run, on a 24-hour clock in UTC; without it they run whenever a
release is found. The policy is saved in `.env` (`UPDATE_POLICY`, `UPDATE_WINDOW`).

A container can't add a schedule to the computer it runs on, so the installer writes it into
the install folder and prints the one command that turns it on: a systemd timer on Linux
(`sovrel-update.service` and `sovrel-update.timer`, or a cron line without systemd), or a Task
Scheduler task on Windows (`sovrel-update.cmd`). It runs every hour and does nothing outside
the window.

Each run downloads the newest installer and checks its signature against the Sovrel release
workflow before handing over to it. The update is the same one as by hand, with its backup,
health check and rollback. It doesn't run when a person has to decide something: a manual step
in the release notes, a new required setting, a new PostgreSQL major version, or
`SOVREL_IMAGE` in `.env`. Then it says so once on Discord and waits for you. Automatic updates
start only after one update has finished by hand on the install.

A release that failed on this install, or that you rolled back, isn't tried again automatically.
The next release is, or run the update by hand.

Once they are set up, **Admin → IT** can turn them off and on again
([how](Server-Health.md#automatic-updates)). To remove them: `update policy off`, and remove the
schedule with the command it prints.

### By hand

The steps the update runs, without its checks and rollback:

1. Take a backup:

    ```bash
    docker compose exec backup backup.sh now
    ```

2. Run the new release's installer with `upgrade`. It writes the new `docker-compose.yml`, lists
   every new setting, and asks for the ones that need a value:

    ```bash
    docker run --rm -it -v "${PWD}:/work" ghcr.io/thrainkrilleve/sovrel-installer:<release> upgrade
    ```

3. Pull and start:

    ```bash
    docker compose pull
    docker compose up -d
    ```

    `up` runs the `migrate` service first, which applies any new migrations as the schema
    owner and exits, then recreates Sovrel.

### An install that is a git checkout

Before the installer, installs were a clone of the repository. Either keep updating it with git:

```bash
git pull            # or: git fetch --tags && git checkout <release>
docker compose up -d --build
```

or move it to the installer. `upgrade` refuses to run in a checkout, because overwriting the
tracked `docker-compose.yml` would make the next `git pull` fail. To move:

1. Take a backup (step 1 above).
2. Make a new, empty folder and copy `.env` into it. If the checkout has a
   `docker-compose.override.yml`, copy that too.
3. In the new `.env`, add `BACKUP_DIR=` with the full path of the checkout's `backups` folder,
   so the old backups stay in use.
4. In the new folder, run steps 2 and 3 above. Then stop using the checkout folder for
   `docker compose` commands.

A `docker-compose.override.yml` that builds Sovrel needs its own `image:` line, for `sovrel` and
for `migrate` ([Installation](Installation.md#building-sovrel-yourself)).

> **Never edit files in `migrations/`.** Sovrel checks each one byte-for-byte against what it has
> already applied. The release image carries its own copy, so this only comes up with an image
> built from a modified checkout. See
> [Troubleshooting → migration was modified](Troubleshooting.md#migration--was-previously-applied-but-has-been-modified).

### Upgrading to 0.7.0

From 0.6.x, run the update as above. Nothing has to be done by hand, unless one of these is yours:

- **You build Sovrel yourself.** Give `migrate` the same image as `sovrel` in your
  `docker-compose.override.yml` ([Installation](Installation.md#building-sovrel-yourself)).
- **You use the built-in Caddy.** Its domain now comes from `PUBLIC_URL`; `SOVREL_DOMAIN` is no
  longer used.
- **Your `.env` sets `CONSENT_POLICY_VERSION`.** You can remove the line. An older number no longer
  counts.

What a pilot shares now stays shared until they turn it off: connected apps and installed add-ons
can use the categories you approved for every member who shares them. What a pilot had revoked or
stopped stays off.

From 0.5.x, do the steps below as well.

### Upgrading to 0.6.0, 0.6.1, 0.6.5, 0.6.6, 0.6.7 and 0.6.8

From 0.5.x (0.5.1 or 0.5.0). There is no PostgreSQL upgrade step. These steps apply to 0.6.0, 0.6.1, 0.6.5, 0.6.6, 0.6.7 and 0.6.8. Do the steps above, and these as well.

1. **Backup key, before `docker compose up`.** Set `BACKUP_AGE_RECIPIENT` as in
   [Backups](Backups.md#a-new-backup-key). Until it is set, every backup
   attempt fails on purpose. There is no plaintext fallback. Keep the secret key in a password
   manager, off the server, and not in the backup service's environment. It is not `VAULT_MASTER_KEYS`.
2. **Rebuild the backup image.** `docker compose pull` does not update it. The image is built
   on the server, outside the signed Sovrel image. After the recipient is in `.env`:

    ```bash
    docker compose up -d --build backup
    ```

    Use `docker compose up -d --build` instead when you are recreating the whole stack in the
    same step. Then `docker compose exec backup sh /usr/local/bin/backup.sh now` and confirm a
    `sovrel-….dump.age` file. Admin → IT should show the backup as encrypted.
3. **What changed.**
    - Backups are encrypted with age. An optional S3-compatible copy, including Cloudflare R2,
      uploads only the encrypted file.
    - Admin → IT adds the build line (version, commit, and whether the image is the signed
      release), the tunnel connector's connection count, **Recent IT actions**, free space on
      the backup disk, and whether the last backup is encrypted and copied off-site.
    - `docker-compose.yml` names `ghcr.io/thrainkrilleve/sovrel:v0.6.8`, and the locally built
      connector image is `ghcr.io/thrainkrilleve/sovrel-cloudflared:v0.6.8`.
    - The public build ships with no Background Checks rules enabled, so reports stay empty
      until an admin adds some. Build rules, or add the optional starter pack, under Admin →
      Background Checks → Rules. The starter pack stays off until you enable it. Packs import
      and export as JSON. Set the thresholds on that page.
    - The Alliance Auth import also brings blacklist entries, fleets and PAPs, fittings, SRP
      and buyback program settings.
