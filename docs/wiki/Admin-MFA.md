<!-- SPDX-FileCopyrightText: 2026 Thrainkrilleve -->
<!-- SPDX-License-Identifier: AGPL-3.0-only -->

# Admin MFA

Passkeys, authenticator apps, and which admin actions ask for a second factor.

## Admin MFA (passkeys and authenticator app)

**Security** (under Personal) lets anyone add a second factor to their account:

- **Passkeys and security keys:** a YubiKey or other key, Windows Hello, Touch ID, or a passkey
  in a phone or password manager. Needs Sovrel on https (`PUBLIC_URL`); plain `http://localhost`
  works for development.
- **Authenticator app:** a 6-digit code (Aegis, Google Authenticator, 1Password and so on). The
  secret is sealed with the vault key, like ESI tokens.

Before a dangerous change, Sovrel asks the person to confirm with a factor, and the confirmation
lasts 5 minutes for that browser session. The check is on the server: the API answers
`401 step_up_required:<level>:<action>` and the web app shows a "Confirm it's you" dialog.

| Needs a passkey or security key | Needs any factor |
|---|---|
| Granting or removing superadmin | Blacklisting and lifting (accounts and entries) |
| Tunnel setup and removal | The Discord webhook and the alliance sheet link |
| OIDC signing-key and client-secret rotation | Deleting an OIDC client |
| Emergency revoke of every ESI grant | The organisation's scope categories |
| Turning **Require MFA for admin actions** on or off | Adding or removing your own factors (once you have one; a passkey once you have a passkey) |
| Installing an add-on | Enabling, disabling or uninstalling an add-on |
| | Turning a module on or off (Admin → Organisation) |
| | Applying an Alliance Auth import |
| | Turning the usage report on or off |

**The first factor** needs a recent EVE sign-in: if the last one was more than 10 minutes ago,
sign out, sign in again, and add it straight away. This stops someone with a copied session from
adding their own factor.

**Rolling it out.** At first, someone with no factor isn't stopped; superadmins see a reminder
banner. Keep this short: until the switch is on, the step-up actions are open to a copied
session of anyone without a factor. Once every admin has added a factor (superadmins a passkey),
a superadmin turns on **Security → Require MFA for admin actions** (stored as `admin_mfa_required`).
From then on, anyone without the right factor is refused those actions, including blacklist
managers and OIDC admins, and a superadmin can't remove their last factor.

**Five wrong codes or keys in 15 minutes** lock that account's confirmations for 15 minutes
(`mfa.locked` in the audit log). It unlocks by itself.

**Lost every key?** On the server, remove that account's factors by its main character's name:

```bash
docker compose exec sovrel core-api mfa-reset "Main Character Name"
```

Without Docker, it's `sudo sovrel mfa-reset "Main Character Name"`, or the same without `sudo` on
Windows.

It writes `mfa.reset` to the audit log. The person then signs in with EVE again and adds a new
factor. Check who is asking before you run it: it is the way around MFA for that account.

A superadmin can do the same from **Admin → Users**, on the account's panel: **Reset two-step
sign-in**, confirmed with a passkey. The audit entry then names the superadmin.

Audit log entries: `mfa.enrolled`, `mfa.removed`, `mfa.step_up` (with the action it was for),
`mfa.locked`, `mfa.counter_regressed` (a security key's counter went backwards: possibly a
cloned key; remove that key), `mfa.required_changed` and `mfa.reset`.
