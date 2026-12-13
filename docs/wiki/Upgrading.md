<!-- SPDX-FileCopyrightText: 2026 Thrainkrilleve -->
<!-- SPDX-License-Identifier: AGPL-3.0-only -->

# Upgrading

Move an install to a new Sovrel release. A new major version of PostgreSQL has its own steps.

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

### Upgrading PostgreSQL

Minor PostgreSQL releases (18.7 to 18.8) come with Sovrel releases and need nothing from you. A
new major (17 to 18) can't read the old major's data, so the release that moves to one says so
in its notes, and the database has to be moved with `scripts/upgrade-postgres.sh` before the
stack starts. The script dumps the database with the old major, sets the old data aside inside
the same volume, restores into the new major, checks that every table has the same number of
rows, starts Sovrel and takes a first backup. It works on Linux, and on Windows from a WSL
shell (Docker Desktop already uses WSL 2).

1. Check out the new release and set its `SOVREL_IMAGE`, as above. **Don't run
   `docker compose up` yet.**
2. See what the script will do. It changes nothing:

    ```bash
    scripts/upgrade-postgres.sh check
    ```

3. Run it. Sovrel is down for the whole run, a minute or two for most alliances. It needs free
   disk for twice the database's size, and refuses to start without it:

    ```bash
    scripts/upgrade-postgres.sh run
    ```

    If anything fails before Sovrel is up and healthy, the script puts the old data back and
    says so. Check out your previous release and `docker compose up -d` to carry on as before.

4. Start the rest of the stack: `docker compose up -d` (add `--profile caddy` if you use it).

Prefix the commands with `sudo` if your user can't run `docker` without it.

If you started the new release before running the script, the `postgres` container restarts
over and over with `Error: in 18+, these Docker images are configured to store database data in
a format which is compatible with "pg_ctlcluster"`. That's the image refusing to start on old
data, and nothing is lost. Run the script.

**Rolling back.** The old data stays in the volume until you delete it. To go back:

```bash
scripts/upgrade-postgres.sh rollback --yes
git checkout v0.4.0             # the release you came from, and its SOVREL_IMAGE
docker compose up -d
```

A rollback loses everything written since the upgrade. The script saves that database as a dump
in the backup folder first (`sovrel-pg18-before-rollback-….dump`), but a newer major's dump
can't be loaded into the older one as it is.

**Freeing the space.** Once Sovrel has run well on the new major for a while, delete the old
data with `scripts/upgrade-postgres.sh forget-old --yes`. After that, the only way back is a
restore from a dump.
