<!-- SPDX-FileCopyrightText: 2026 Thrainkrilleve -->
<!-- SPDX-License-Identifier: AGPL-3.0-only -->

# Backups

What has to exist off the server before a backup is worth taking, and how to encrypt, copy, and restore one.

**Without Docker?** This page shows the Docker commands. [What to run without it](Operations.md#without-docker).

## What a backup is

Three things, stored apart:

| What | Where it lives | What it is for |
|---|---|---|
| The database dump | On the server, and optionally in an object store. Encrypted. | The database |
| The age secret key | Password manager, not on the server | Decrypts the dump file |
| `VAULT_MASTER_KEYS` | Password manager, not on the server | Decrypts ESI tokens inside the restored database |

The age key and `VAULT_MASTER_KEYS` are different keys. A restore needs both. The age key reads the file. The vault key reads the tokens. Losing either one is a different failure: without the age key the file cannot be opened, and without the vault key every pilot has to sign in again.

New dumps are encrypted with [age](https://github.com/FiloSottile/age) 1.4. `age-keygen` writes a post-quantum hybrid recipient (ML-KEM-768 and X25519). The file key is sealed with HPKE and ChaCha20-Poly1305, so a truncated or altered file fails to decrypt instead of restoring garbage. The backup service is given only the public recipient (`age1pq1…`, about 2,000 characters). It cannot decrypt what it writes. The job refuses a legacy X25519 recipient (`age1…` with no second `1`).

An encrypted file, on its own, cannot be read. An **unencrypted** dump can. A daily dump from before encryption is plaintext. It contains wallets, contacts, and mail headers in the clear. Token ciphertext in it still needs `VAULT_MASTER_KEYS`, which is not the same as the file being safe. Delete those plaintext files, or encrypt them on a machine that has the age recipient and then delete the plaintext. A plaintext opt-out is not uploaded. Daily names are pruned; a file whose name is not a daily backup is left until you delete it.

`BACKUP_ALLOW_PLAINTEXT=1` writes a plaintext `.dump` and never uploads it. It is for a development database. Do not set it on a server pilots use.

## A new backup key

The installer makes the key pair: `init` for a new install, and `upgrade` for an install that has
none ([Installation](Installation.md#2-run-the-installer)). Until `BACKUP_AGE_RECIPIENT` is set,
every attempt fails on purpose, with no plaintext fallback. The IT page and a banner on every
page show the failure, `docker compose ps` shows the `backup` service as `unhealthy`, and Discord
is pinged if `OPS_DISCORD_WEBHOOK` is set.

To make a new pair by hand (a lost key, or an install without the installer), run `age-keygen`
from the backup image. It prints the secret and writes nothing:

```bash
docker run --rm --entrypoint age-keygen ghcr.io/thrainkrilleve/sovrel-backup:<release>
```

1. The output is the secret (`AGE-SECRET-KEY-PQ-1…`, with two comment lines). Put all of it in
   the password manager. Don't leave it on the server or in the backup service's environment.
   It is not `VAULT_MASTER_KEYS`.
2. The line `# public key: age1pq1…` is the recipient. Put the whole value in `.env`:

    ```ini
    BACKUP_AGE_RECIPIENT=age1pq1...
    ```

    A mounted file works instead: set `BACKUP_AGE_RECIPIENT_FILE` to a path inside the container
    that contains only the `age1pq1…` line. The file must not contain `AGE-SECRET-KEY-`. Mount it
    in a Compose override. If both are set, the file is the one that is used.

3. Recreate the service, then take one backup:

    ```bash
    docker compose up -d backup
    docker compose exec backup backup.sh now
    ```

    The new file is `sovrel-<UTC time>.dump.age`. Admin → IT shows the backup as encrypted.
    `docker compose logs backup` doesn't contain the secret key, the object-store secret, or
    the Discord webhook URL.

A new key only applies to new backups. Keep the old secret as long as you keep backups made
with it.

## Health

The `backup` service has a Compose healthcheck (`backup.sh health`). It is `unhealthy` when
encryption is not set up, the last run failed, or the newest daily backup is more than 36 hours
old. A new install with a key and no backup yet counts as healthy. `docker compose ps` shows it,
and `docker compose exec backup backup.sh health` prints the reason.

## Schedule, retention, and names that are kept forever

The service backs up every day at `BACKUP_HOUR` UTC (default 03:00) into `BACKUP_DIR` (default `./backups`), and once at start when no daily backup is newer than a day. Each dump is read back with `pg_restore --list` before it is encrypted. A failed attempt is retried after 30 seconds, then every hour.

`BACKUP_KEEP_DAYS` (default 14) deletes daily backups older than that, after a good run. The newest three daily backups always stay, so a run of failures cannot remove the last good copies.

Only these names are eligible for deletion:

```text
sovrel-YYYY-MM-DDTHHMMSSZ.dump.age
sovrel-YYYY-MM-DDTHHMMSSZ.dump
```

The second form is a daily backup from before encryption, or from `BACKUP_ALLOW_PLAINTEXT=1`. Anything else in the folder is kept until you delete it. That includes:

- A hand copy you renamed so it would not match the daily pattern.
- A partial file newer than a day (`.sovrel-*.partial`). Older partials, left by a killed run, are removed.

To keep a manual copy indefinitely, copy the `.dump.age` to a name that does not match the pattern above. `backup.sh now` itself uses the daily name, so it is pruned with the rest.

## Off-site copy

Optional. When `BACKUP_S3_ENDPOINT`, `BACKUP_S3_BUCKET`, `BACKUP_S3_ACCESS_KEY_ID`, and `BACKUP_S3_SECRET_ACCESS_KEY` are all empty, nothing is uploaded. When some of them are set and some are not, the local backup is still kept and the off-site step is reported as failed.

Only the encrypted file is uploaded. A plaintext opt-out is never uploaded.

The backup program talks to any S3-compatible store itself (no AWS CLI): path-style addressing, SigV4-signed requests, and no extra checksum headers, which is what Cloudflare R2 accepts. One upload holds at most 5 GiB; a larger backup stays in the local folder, and the status says the off-site copy failed. The backup container can open outbound connections; it is not published on a host port.

**Cloudflare R2.** In the R2 dashboard, create a bucket and an API token that can read and write objects in that bucket only. Retention also needs permission to delete, unless you expire objects with a lifecycle rule (below).

```ini
BACKUP_S3_ENDPOINT=https://<account-id>.r2.cloudflarestorage.com
BACKUP_S3_BUCKET=<bucket>
BACKUP_S3_REGION=auto
BACKUP_S3_ACCESS_KEY_ID=<access-key-id>
BACKUP_S3_SECRET_ACCESS_KEY=<secret-access-key>
# BACKUP_S3_PREFIX=sovrel
```

`BACKUP_S3_REGION` defaults to `auto`, which is what R2 expects. Set a real region for a store that requires one. The endpoint must be `https`. `BACKUP_S3_ALLOW_HTTP=1` exists for a local stand-in and must not be set on a server.

**Remote retention.** `BACKUP_S3_KEEP_DAYS` defaults to `BACKUP_KEEP_DAYS`. `0` turns the day limit off. `BACKUP_S3_KEEP_COUNT`, if set, keeps at most that many daily objects and must be at least 3. The newest three daily objects always stay. Objects whose names are not daily backups are not deleted, so a file you uploaded under another name is left alone.

If the token cannot delete, leave `BACKUP_S3_KEEP_DAYS=0` and do not set `BACKUP_S3_KEEP_COUNT`, and expire objects with the bucket's lifecycle rule. A delete that fails after a successful upload is logged, pinged, and shown on the IT page. The local file is not removed because the upload failed, and a failed upload does not delete older local backups.

Download one object back without decrypting it:

```bash
docker compose exec backup sh /usr/local/bin/backup.sh fetch sovrel-2026-12-13T030000Z.dump.age
```

## Discord

`OPS_DISCORD_WEBHOOK` is the operations webhook from the IT design: set in `.env` on the host, passed only to the backup container, never stored in the database and never shown on a page. It must be `https://discord.com/api/webhooks/…` (or `discordapp.com`, `canary.discord.com`, `ptb.discord.com`). Anything else is ignored. Mentions are off. The URL is not written to the log.

The service pings when a backup fails, when one is written, when the off-site copy fails, and when the copy succeeded but remote retention failed. A missing webhook does not fail the backup. There is no ping for "no backup in 36 hours" while the backup container is stopped; Admin → IT still warns in that case.

## Restore

### With the installer

Choose **Restore a backup** in the installer's menus or on its page, or run the command:

```bash
docker run --rm -it -v "${PWD}:/work" -v /var/run/docker.sock:/var/run/docker.sock \
  ghcr.io/thrainkrilleve/sovrel-installer:latest restore
```

With no name it lists the backups in the backup folder, newest first. With a name
(`restore sovrel-2026-12-13T030000Z.dump.age`) it:

1. asks for the backup secret key, without showing it (or reads it from `-e BACKUP_KEY`);
2. backs up the database as it is now, so a restore of the wrong file can be undone by
   restoring that backup;
3. stops Sovrel, restores, and starts Sovrel again.

The key reaches the backup container on its input and lives in that container's memory only.
It is not written to the install folder or to the server's disk. A restore that fails leaves
the database as it was: it runs in one transaction. Each restore is written to `restores.log`
in the install folder and, when `OPS_DISCORD_WEBHOOK` is set, sent to Discord.

### Copying a backup somewhere else

**Copy a backup somewhere else** in the installer's menus, or the command:

```bash
docker run --rm -it -v "${PWD}:/work" -v /var/run/docker.sock:/var/run/docker.sock \
  ghcr.io/thrainkrilleve/sovrel-installer:latest backup export sovrel-2026-12-13T030000Z.dump.age /mnt/usb
```

`backup list` shows the names. Without a folder, the copy goes to `exports/` in the install
folder. A full path (`/mnt/usb`, `D:\Backups`) can be any folder Docker can mount; on Docker
Desktop it must be shared in its settings. The file is copied as it is, still encrypted, so the
backup secret key isn't needed, and it is readable only by the owner of the target folder. An
existing file of the same name is never overwritten, and the copy is compared byte for byte
with the original. There is no download over the web.

### Without the installer

Stop Sovrel first. The script refuses while another client is connected to the database, unless you set `RESTORE_FORCE=1`.

The age secret is mounted for this command only. It is not part of the running service.

```bash
docker compose stop sovrel
docker compose run --rm --no-deps \
  -v /path/to/backup-key.txt:/run/secrets/backup.key:ro \
  --entrypoint /usr/local/bin/restore.sh \
  backup /backups/sovrel-2026-12-13T030000Z.dump.age
docker compose start sovrel
```

`restore.sh` decrypts to a temporary file on the backup volume (mode 600), creates `sovrel_app` if that role does not exist, grants it `CONNECT`, and runs `pg_restore --clean --if-exists`. A new role gets `POSTGRES_APP_PASSWORD` when that variable is set, which Compose passes into the backup service. An existing role's password is left unchanged. On a database created by this Compose file the role already exists; on a fresh server created without `docker/postgres/init-app-role.sh` it does not, and `pg_restore` alone fails on the grants until the role exists.

The same command restores a plaintext `.dump` (a daily file from before encryption). It says so, because that file was readable to anyone who had it.

After a restore, start Sovrel with the `VAULT_MASTER_KEYS` that was in use when the dump was taken. The age key does not decrypt ESI tokens.

A file you downloaded from R2 is restored the same way. `backup.sh fetch` writes it into the backup folder, or copy it in yourself and pass that path. The path has to be visible inside the container (`/backups/…`, or another mount).

The commands are the same in PowerShell. There is no shell redirect of the dump, so the binary file is not rewritten as text.

Test a restore on a spare database before you need one. `scripts/test-backup-roundtrip.sh` does that against a throwaway Postgres 18 in CI: refuse plaintext, encrypt, upload, prune, fetch, and restore, including the missing-role case.

## By hand

Prefer `backup.sh now`. A raw `pg_dump` is plaintext, is not uploaded, and is not pruned if the name does not match the daily pattern:

```bash
docker compose exec backup sh /usr/local/bin/backup.sh now
```
