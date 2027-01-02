<!-- SPDX-FileCopyrightText: 2026 Thrainkrilleve -->
<!-- SPDX-License-Identifier: AGPL-3.0-only -->

# Keys and secrets

Rotate the vault key that encrypts ESI tokens, and the EVE application secret. The backup key is a different key.

**Without Docker?** This page shows the Docker commands. [What to run without it](Operations.md#without-docker).

## The backup key

Daily dumps are encrypted to an age public recipient (`BACKUP_AGE_RECIPIENT`). The secret key (`AGE-SECRET-KEY-PQ-1…` in the file from `age-keygen`) is what decrypts the file. It is not `VAULT_MASTER_KEYS`. Store it in the password manager, off the server. The running backup service must not have it. Mount it only for `restore.sh`. Both keys are required after a restore: the age key opens the file, and the vault key opens the ESI tokens. Generating and rotating it is in [Backups](Backups.md). A new recipient encrypts new files; keep every old secret key that still has a file.

## Rotating the vault key

Rotate when someone who had the key leaves, or on a schedule.

1. Generate a new key ([Installation → Install without the installer](Installation.md#install-without-the-installer)).
2. **Add** it with a higher version and keep the old one: `VAULT_MASTER_KEYS=1:<old>,2:<new>`.
3. Run `docker compose up -d` (Compose recreates `sovrel` with the new value). New and refreshed tokens are encrypted with key 2. Existing tokens still decrypt with key 1.
4. Keep key 1 listed while tokens move over. A token is re-encrypted with key 2 whenever it is
   refreshed, and the daily refresh sweep refreshes every usable token, so within a day or two
   every usable token is on key 2. Check with this command (bash or PowerShell):

    ```text
    docker compose exec postgres psql -U sovrel_owner -d sovrel -c "SELECT key_version, count(*) FROM esi_tokens WHERE status IN ('valid','missing_scopes') GROUP BY 1;"
    ```

   Once that shows only version 2, key 1 can go. The higher version number is the one that
   encrypts; `1:<old>,2:<new>` and `2:<new>,1:<old>` do the same job. Revoked tokens may stay on key 1; they are
   unusable anyway.

Also note:
- Sovrel's OIDC signing keys move to the new key when Sovrel starts.
- The stored Cloudflare API token (Admin → Tunnel) moves to the new key when Sovrel starts.
  The connector token is never stored, so the tunnel keeps running.
- Anyone in the middle of signing in when you restart has to start again (their sign-in cookie
  was protected by the old key). Existing sessions are not affected.
- **Lost the key entirely?** Set a new `1:<new>` key. Every stored token becomes unusable, so
  pilots must sign in and re-link alts. Their accounts and characters are kept.

## Rotating the EVE secret

1. On developers.eveonline.com, open your application and regenerate the Secret Key.
2. Update `EVE_CLIENT_SECRET` in `.env` and run `docker compose up -d`. Sign-ins started before
   the restart may fail once.
