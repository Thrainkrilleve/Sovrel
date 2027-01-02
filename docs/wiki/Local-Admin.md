<!-- SPDX-FileCopyrightText: 2026 Thrainkrilleve -->
<!-- SPDX-License-Identifier: AGPL-3.0-only -->

# Local admin account

A superadmin that signs in without EVE, for when EVE sign-in is down or nobody can sign in.

**Without Docker?** This page shows the Docker commands. [What to run without it](Operations.md#without-docker).

## Local admin account

An optional superadmin that signs in without EVE, for when EVE sign-in is down or no EVE
superadmin can sign in. There is none until you make one. It has no characters, can't link
Discord, can't sign in to outside apps, and doesn't show in Users. It can open every admin
page and every add-on page, and every action it takes is in the audit log under its username.

Make it on the server (one per install):

```bash
docker compose exec sovrel core-api admin init
```

It asks for a username and a password (at least 15 characters), shows a QR code for an
authenticator app, checks one code from the app, then prints ten recovery codes. Store the
recovery codes offline, away from the password: they are shown once. `PUBLIC_URL` must be
`https` (or a loopback address on a test install).

Sign in at `/admin-login` with the username, password and a code from the app. A recovery code
works in place of the app code, once each; that session can only add a new passkey or
authenticator under **Security** until it does. Sessions last at most 8 hours and end after
15 idle minutes. Every admin action that asks for a second factor asks the local account too,
with no grace period.

Actions that move secrets or grant power need a passkey; a code from the app isn't enough for
them. Examples are installing an add-on, changing an app's secret, changing the tunnel and making
a superadmin. Add a passkey under **Security** before you need one. **Security** also makes new recovery codes (the old ones stop working).

Five failed sign-ins for a username, or twenty from one address, in 15 minutes lock sign-in for
15 minutes. The page shows the same message either way.

On the server:

| Command | What it does |
|---|---|
| `core-api admin status` | Shows the account, its factors and unused recovery codes |
| `core-api admin disable` | Stops sign-in and ends its sessions |
| `core-api admin enable` | Turns it back on; asks for a code from its authenticator app |
| `core-api admin password` | Sets a new password and ends its sessions |
| `core-api admin reset-mfa` | Removes its passkeys and authenticator, makes a new authenticator and new recovery codes |
| `core-api admin recovery-codes` | Prints new recovery codes; the old ones stop working |

Run them with `docker compose exec sovrel …`. Anyone who can run these can take over the
install, the same as anyone with database access. Audit log entries: `local_admin.created`,
`.enabled`, `.disabled`, `.login`, `.recovery_used`, `.locked`, `.password_changed`,
`.mfa_reset` and `.recovery_codes`. Rows from the server command show "the server command line"
as who did it.
