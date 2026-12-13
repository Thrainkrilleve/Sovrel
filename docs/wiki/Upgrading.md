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
docker compose up -d
```

Add `--profile caddy` to both if you use the built-in Caddy. `docker compose up -d` also
rebuilds the small `cloudflared` image when its version changes.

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
