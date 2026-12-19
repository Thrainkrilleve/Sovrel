<!-- SPDX-FileCopyrightText: 2026 Thrainkrilleve -->
<!-- SPDX-License-Identifier: AGPL-3.0-only -->

# Upgrading

Move an install to a new Sovrel release.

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

**Rolling back later,** after an update that finished, means restoring the backup from step 3
and running the previous release's installer with `upgrade`. Newer database changes are not
undone automatically, so the backup is the only way back.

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

A `docker-compose.override.yml` that builds Sovrel needs its own `image:` line
([Installation](Installation.md#building-sovrel-yourself)).

> **Never edit files in `migrations/`.** Sovrel checks each one byte-for-byte against what it has
> already applied. The release image carries its own copy, so this only comes up with an image
> built from a modified checkout. See
> [Troubleshooting → migration was modified](Troubleshooting.md#migration--was-previously-applied-but-has-been-modified).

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
