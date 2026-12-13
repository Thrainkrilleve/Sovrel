<!-- SPDX-FileCopyrightText: 2026 Thrainkrilleve -->
<!-- SPDX-License-Identifier: AGPL-3.0-only -->

# Backups

What to copy off the server, and how to take and restore a database dump on Linux and Windows.

## Backups

Two things must be backed up, and **separately**:

| What | How often | Where |
|---|---|---|
| The PostgreSQL database | Daily, plus before upgrades | Off the server |
| `VAULT_MASTER_KEYS` (and the rest of `.env`) | Once, then whenever it changes | Password manager |

A database backup without the vault key can't decrypt stored tokens. Keeping them apart means a
stolen backup alone is useless to an attacker. A backup still holds what pilots share (wallets,
contacts, mail headers), so keep the copies private.

**Automatic backups (Docker Compose).** The `backup` service backs the database up every day
at 03:00 UTC into `./backups` on the server, and once at start when no backup is newer than a
day. Each backup is checked by reading it back before it counts. Backups older than 14 days
are deleted after a good run, but the newest three always stay, so a run of failures never
removes the last good copies. A failed backup is tried again every hour. Change the folder,
hour and days with `BACKUP_DIR`, `BACKUP_HOUR` and `BACKUP_KEEP_DAYS` in `.env`.

- The **IT** page shows the last good backup, and warns when the last run failed or there
  has been no good backup for 36 hours. The service's log has the details:
  `docker compose logs backup`.
- **The backups are on the same server as the database.** Copy the folder somewhere else as
  well, for example with a nightly `rsync` or `rclone` after 03:00. The files are readable by
  root only.
- **Before an upgrade,** take one by hand: `docker compose exec backup sh /usr/local/bin/backup.sh now`.

Upgrading an existing install: `docker compose up -d` starts the new service; the first
backup runs within a minute.

**Back up by hand:**

```bash
docker compose exec -T postgres pg_dump -U sovrel_owner -Fc sovrel > sovrel-$(date +%F).dump
```

**Restore** into an empty database, with Sovrel stopped (`docker compose stop sovrel`):

```bash
docker compose exec -T postgres pg_restore -U sovrel_owner -d sovrel --clean --if-exists < sovrel-2026-12-03.dump
```

The `>` and `<` redirects above are for bash. In PowerShell they corrupt a binary dump
(`>` rewrites it as text, and `<` is not a redirect). Write the file inside the container
and copy it out:

```powershell
$day = Get-Date -Format 'yyyy-MM-dd'
docker compose exec -T postgres pg_dump -U sovrel_owner -Fc -f "/tmp/sovrel-$day.dump" sovrel
docker compose cp "postgres:/tmp/sovrel-$day.dump" "sovrel-$day.dump"
docker compose exec -T postgres rm -f "/tmp/sovrel-$day.dump"
```

Restore, with Sovrel stopped:

```powershell
docker compose cp sovrel-2026-12-03.dump "postgres:/tmp/sovrel.dump"
docker compose exec -T postgres pg_restore -U sovrel_owner -d sovrel --clean --if-exists /tmp/sovrel.dump
docker compose exec -T postgres rm -f /tmp/sovrel.dump
```

`docker compose exec backup sh /usr/local/bin/backup.sh now` avoids the redirect and works in
both shells. Restoring one of the automatic backups works the same way:
`< backups/sovrel-2026-12-03T030000Z.dump` (as root, since the files are root's).

Test a restore at least once, on a spare database.
