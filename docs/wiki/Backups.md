<!-- SPDX-FileCopyrightText: 2026 Thrainkrilleve -->
<!-- SPDX-License-Identifier: AGPL-3.0-only -->

# Backups

What has to exist off the server before a backup is worth taking, and how to encrypt, copy, and restore one.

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

## Before you update an existing install

A release that includes this job will not write a plaintext dump, and it will not keep the old schedule quietly. Until `BACKUP_AGE_RECIPIENT` is set, every attempt fails, the IT page shows the failure, and Discord is pinged if `OPS_DISCORD_WEBHOOK` is set. Do this **before** `docker compose up -d` on that release.

1. Build the backup image once (it is not the stock Postgres image; it adds `age` and the AWS CLI):

    ```bash
    docker compose build backup
    ```

2. Generate a key. This can be on the server for the length of this step, or on another machine that has `age` 1.4:

    ```bash
    mkdir -p backup-identity
    docker compose run --rm --no-deps \
      -v "$PWD/backup-identity:/out" \
      --entrypoint age-keygen backup -o /out/key.txt
    ```

    On Windows (PowerShell), use `New-Item -ItemType Directory -Force backup-identity` and `-v "${PWD}/backup-identity:/out"`.

    The file on the host, `backup-identity/key.txt`, is the secret (`AGE-SECRET-KEY-PQ-1…`). `-o backup-key.txt` without a mount writes that file inside the container, and `--rm` deletes it. Standard error also prints `Public key: age1pq1…`. The line in the file that starts `# public key: ` is the same recipient. Put the whole file in the password manager. Do not commit it, do not leave it on the server, and do not put it in the environment of the running backup service. Delete `backup-identity/` after the secret is stored.

3. In `.env`, one line, the entire recipient:

    ```ini
    BACKUP_AGE_RECIPIENT=age1pq1...
    ```

    A mounted file works instead: set `BACKUP_AGE_RECIPIENT_FILE` to a path inside the container that contains only the `age1pq1…` line (or the `# public key:` line from the identity file). The file must not contain `AGE-SECRET-KEY-`. Mount it in a Compose override. If both are set, the file is the one that is used.

4. Recreate the service so it sees the new environment and the new image:

    ```bash
    docker compose up -d --build backup
    ```

    Later changes to `docker/backup/backup.sh` are mounted from the checkout and do not need a rebuild. A change to the Dockerfile does.

5. Take one backup and read the result:

    ```bash
    docker compose exec backup sh /usr/local/bin/backup.sh now
    ```

    The new file is `sovrel-<UTC time>.dump.age`. Admin → IT should show the backup as encrypted. `docker compose logs backup` has the same fact and does not contain the secret key, the object-store secret, or the Discord webhook URL.

`docker compose up -d` on a checkout that already has the image built will not rebuild it. The first time, `--build` is what installs `age`. A script mounted into the old Postgres image fails closed with "age is not installed" rather than writing a plaintext dump.

## Schedule, retention, and names that are kept forever

The service backs up every day at `BACKUP_HOUR` UTC (default 03:00) into `BACKUP_DIR` (default `./backups`), and once at start when no daily backup is newer than a day. Each dump is read back with `pg_restore --list` before it is encrypted. A failed attempt is retried every hour.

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

The client is AWS CLI v2, talking to any S3-compatible store. Requests use path-style addressing and SigV4. Checksums are sent only when the operation requires them, which is what Cloudflare R2 accepts. The backup container can open outbound connections; it is not published on a host port.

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
