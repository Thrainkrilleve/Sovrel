<!-- SPDX-FileCopyrightText: 2026 Thrainkrilleve -->
<!-- SPDX-License-Identifier: AGPL-3.0-only -->

# Upgrading

Move an install to a new Sovrel release.

## Upgrading

Before every upgrade:

1. Read the release notes on the [releases page](https://github.com/Thrainkrilleve/Sovrel/releases)
   for new settings.
2. Take a database backup: `docker compose exec backup sh /usr/local/bin/backup.sh now`.
   A release that encrypts backups will refuse this until `BACKUP_AGE_RECIPIENT` is set.
   Do that first ([Backups](Backups.md#before-you-update-an-existing-install)), or the nightly
   job fails until you do. It does not fall back to a plaintext dump.

Then check out the new release, so the compose file matches the image:

```bash
cd Sovrel
git fetch --tags
git checkout <release>       # the tag you're moving to, from the releases page
```

Verify the new tag with `cosign verify` as in
[Installation, step 2](Installation.md#2-get-sovrel-and-check-the-image), put the new digest in
`SOVREL_IMAGE` in `.env`, then:

```bash
docker compose pull
docker compose up -d --build
```

Add `--profile caddy` to both if you use the built-in Caddy. `--build` rebuilds the backup
image on this machine. `docker compose up -d` alone keeps an existing `sovrel-backup` image,
and a backup image from before `age` was added then fails every night. Rebuilding only that
service is `docker compose up -d --build backup`. The same `up` also rebuilds the small
`cloudflared` image when its version changes.

Database changes apply automatically when the new version starts ("migrations verified" in
`docker compose logs sovrel`).

To roll back, restore the backup taken before the upgrade and go back to the previous release
(its tag, and its digest in `SOVREL_IMAGE`). Newer database changes are not undone
automatically, so a backup is the only way back.

The release that runs `cloudflared` in its own container reuses `172.31.250.0/24` for the edge
network. An install that still has the old `<project>_sovrel` network on that subnet fails
`docker compose up` with `Pool overlaps with other one on this address space`. Run
`docker compose down`, then `docker network rm <project>_sovrel`, then `docker compose up -d`.
With the project name in this compose file, that network is `sovrel_sovrel`. The public
hostname's service must be `http://sovrel:8080`; see
[Installation, Option A](Installation.md#option-a-cloudflare-tunnel-no-open-ports).

> **Never edit files in `migrations/`.** Sovrel checks each one byte-for-byte against what it has
> already applied. The release image carries its own copy, so this only comes up with an image
> built from a modified checkout. See
> [Troubleshooting → migration was modified](Troubleshooting.md#migration--was-previously-applied-but-has-been-modified).

### Upgrading to 0.6.0 and 0.6.1

From 0.5.x (0.5.1 or 0.5.0). There is no PostgreSQL upgrade step. These steps apply to 0.6.0 and 0.6.1. Do the steps above, and these as well.

1. **Backup key, before `docker compose up`.** Set `BACKUP_AGE_RECIPIENT` as in
   [Backups](Backups.md#before-you-update-an-existing-install). Until it is set, every backup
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
    - `docker-compose.yml` names `ghcr.io/thrainkrilleve/sovrel:v0.6.1`, and the locally built
      connector image is `sovrel-cloudflared:0.6.1`.
    - The public build ships with no Background Checks rules enabled, so reports stay empty
      until an admin adds some. Build rules, or add the optional starter pack, under Admin →
      Background Checks → Rules. The starter pack stays off until you enable it. Packs import
      and export as JSON. Set the thresholds on that page.
    - The Alliance Auth import also brings blacklist entries, fleets and PAPs, fittings, SRP
      and buyback program settings.
