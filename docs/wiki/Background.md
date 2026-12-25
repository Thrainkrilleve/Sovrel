<!-- SPDX-FileCopyrightText: 2026 Thrainkrilleve -->
<!-- SPDX-License-Identifier: AGPL-3.0-only -->

# Background and consent

What Sovrel does on its own, the sign-in rate limits, and how pilot consent works.

## Background behaviour

What Sovrel does on its own, so it doesn't surprise you in the logs:

| Task | When |
|---|---|
| Import CCP's static data (SDE): names, groups, map, and the skills each item needs | At startup, then every 6 hours if CCP published a new release; 15 minutes after a failed import |
| Delete expired sessions | Hourly (sessions last 14 days) |
| Refresh Cloudflare IP ranges | Daily, only with `TRUST_CLOUDFLARE_IPS=true` |
| Look up character names, corps, alliances | When a page needs them, cached for 7 days |
| Re-check every character's corporation / alliance, and update account States | Each character every `AFFILIATION_INTERVAL_MINUTES` (default 60; sweep every 5 minutes, 1000 characters per ESI call). CCP caches this data for an hour, so a pilot who leaves the corporation loses access within the interval plus up to an hour, not instantly. The IT page shows the worst case. |
| Refresh ESI tokens | Each token daily, up to 100 per sweep, which also moves it onto the newest vault key. Access tokens are kept in memory until a minute before they expire, so jobs don't refresh a token on every ESI call. A token CCP rejects is marked **revoked**; a transferred character's is marked **owner changed** (both go to the audit log). The pilot signs in with that character again to fix it. |
| Read contact lists for standings-based States | Every 30 minutes per corp / alliance named in a `standing_min` rule |
| Retry a failed corporation lookup from sign-in | Within seconds, with backoff |
| Re-check every pilot's State | Seconds after an admin changes a State's rules or priority, or deletes a State |
| Sync Discord roles and nicknames | Seconds after a linked pilot's State or groups change, or an admin changes a role mapping; every linked account re-checked hourly (only with Discord set up) |
| Read each character's page data (skills, location, wallet, assets, contracts, mail, kills, contacts, public record) | Per section on its own interval: location every 15 minutes, skills / wallet / contracts / mail / kills hourly, assets and contacts every 6 hours, public record daily. Only for characters whose token grants that category; up to 25 characters per section per sweep (every 5 minutes). Sections whose category was switched off or whose token was lost are deleted at the next sweep. |
| Read connected corporation wallets (balances of the seven divisions and their journal) | Each connected corporation hourly, up to 20 per sweep (every 5 minutes). A corporation whose character left it, lost the in-game role or lost its login is skipped, and the reason is shown on the Corp Wallets page. Journal entries are kept 180 days |
| Background checks (see [Background checks](Organisation.md#background-checks-reports-and-hr)) | Every 30 minutes over every account, reading only rows stored since the last run; Admin → Background Checks → **Run now** starts one at once. Public data on outside characters (corporation, history) is looked up in small batches every 5 minutes. The alliance blacklist sheet is read daily (hourly retries after a failure). The Discord digest goes out daily or weekly, if set |
| Read CEOs, alliance executors and director roles for the org tree | Every unit hourly (sweep every 5 minutes); queued at once after an admin adds an alliance |
| Clean up the job queue | Every minute: release jobs whose worker crashed; delete failed jobs after 7 days |

All of these run as jobs in the `background_jobs` table. A job that keeps failing ends up with
`failed_at` set and the reason in `last_error`:

```sql
SELECT queue, attempts, failed_at, last_error FROM background_jobs ORDER BY id DESC LIMIT 20;
```

**Standings-based States need a contacts scope.** The contact list of a corporation is read with
the token of any member who granted `esi-corporations.read_contacts.v1` (for an alliance:
`esi-alliances.read_contacts.v1`). Turn on **Corp & alliance contacts** under Admin →
Organisation, or have one member grant it. Until then the rule can't match, and
`contact_sync_status.last_error` says why.

## Sign-in rate limit

Each client IP may make 30 requests a minute to `/sso/*` and `/discord/*` (a sign-in takes two).
The OIDC endpoints have their own limits, set in
[Configuration](Configuration.md): `/oauth/authorize` (30 per IP), `/oauth/token` and
`/oauth/revoke` (120 per client id and IP, and 60 per IP), and `/oauth/jwks` (60 per IP).
More than the allowance gets `429 Too Many Requests` for the rest of the minute. The log says
"Sign-in rate limit hit" for `/sso/*` and `/discord/*`. This is always on, whatever sits in front
of Sovrel. Behind a proxy, the limit only works per pilot if `TRUSTED_PROXIES` is right:
otherwise every pilot appears to come from the proxy's address and they share one allowance.

## Consent and pilot data

- **What sign-in asks for.** Signing in asks EVE only for *Identity & corporation roles*,
  and the sign-in page says so. Every other category is shared per character, from the
  section that needs it (or from Characters): a short screen for what is being shared, then
  EVE's page, where the pilot must pick that same character (any other is ignored). The request
  keeps what the character already shares.
- **Shared until turned off.** Nothing a character shares has to be shared again: not after an
  update, and not for an app or add-on you connect later. A pilot turns off a category on
  **Characters & Tokens**, or one app or add-on on **Connected Services** (`sharing_off`), and it
  stays off. When EVE ends Sovrel's access to a character, **Re-auth** asks EVE for everything it
  shared before.
- **Adding a character.** The screen lists the Requested categories and what the pilot's other
  characters share. **Add and share** does it all in one EVE sign-in; **Just add** shares nothing
  else.
- **Several at once.** On **Characters & Tokens** a pilot ticks every category they want for a character,
  then presses **Share N with one EVE sign-in**: one screen lists them all and one EVE sign-in
  asks for all of them (`POST /sso/start` with `grant=skills,wallet`). **Turn all on** does the
  same for everything the organisation hasn't turned off, and **Turn all off** switches every
  category off except identity. A character page with several unshared sections offers
  **Share all** too. If EVE grants only some of them, the ones it granted are kept and the page
  says which are missing. **I agree** records the agreement (scopes, policy version,
  time, IP in `scope_consents`). An HR application asks for every category at once.
- **Levels.** On Admin → Organisation → **What Sovrel asks pilots for**, each category is
  **Off** (never asked for, sections hidden), **Optional** (the default: pilots can share it) or
  **Requested** (pilots are also reminded). **Set every category to** Off, Optional or
  Requested changes them all at once (save to apply). Scopes are not set per State. A pilot can
  answer **Not now** on a section; leaders see "chose not to share".
- **Reminders for Requested categories.** Home and Characters show a card listing, per
  character, each Requested category it hasn't shared, with **Share** (one EVE sign-in for all
  of them) and **Not now**. A character with a lost token isn't listed; it needs a sign-in
  first. The card goes once every category is shared or declined. Nothing is taken away from a
  pilot who declines: there is no Required level.
- **What leaders see.** Members & Compliance has a column per Requested category: *Granted*
  (every character shares it), *No answer*, *Declined*, *Switched off* or *No token*, showing
  the one that most needs attention. Opening a pilot lists each character's answer, with the
  date of a decline. A **No answer** filter per category finds who hasn't answered, and the CSV
  export has the same columns.
- **A later sign-in keeps what was shared.** If a character's stored token still works and
  carries more than the new sign-in, Sovrel keeps it (it checks with EVE first).
- **Restricting afterwards.** On **Characters & Tokens**, each character has a switch per category
  (Identity & corporation roles is always on). Switching one off writes a `scope_restrictions`
  row (time, IP) and `consent.category_restricted` to the audit log; Sovrel stops using those
  scopes at once and deletes the stored rows. Background-check findings already built from that
  category are kept as a record until retention expires them (see below). Leaders no longer see
  the data itself. It stays off on later sign-ins, even
  though EVE's own grant still lists the scope (`esi_tokens.ccp_scopes`). Switching back on
  restores it straight away if EVE still grants it; otherwise the pilot signs in once more.
  Leaders see each member's switched-off categories in the member list of their home page.
  Switching a category off does not mark the token invalid. Characters lists sign-in scopes
  EVE has not granted, which need another sign-in. Pilots can
  remove Sovrel entirely on CCP's third-party applications page.
- **What is kept.** The character page stores summaries, not copies: totals, counts and the
  latest few items (for mail: the 5 newest subjects and senders, never bodies; for assets:
  counts and the 5 biggest places; for wallet: the balance only), one row per character and
  section in `character_snapshots`.
- **Retention.** A section is deleted the moment its category is switched off, and at the next
  sweep (within 5 minutes) after the token is lost or the scope disappears. Findings already
  built from that section are kept until retention expires them. Deleting the account
  or character deletes all of it. A pilot who leaves stays readable only by leaders of the units
  their main is now in, because visibility follows the main; there is no time limit yet for data
  of pilots who have left but keep their token.
- **Erasure requests.** Before the SQL delete, revoke that pilot's ESI grants
  (**Admin → Emergency**, or `POST /api/v1/admin/users/<account id>/revoke-esi` with the
  confirmation phrase). The delete destroys the ciphertext, and CCP cannot be told afterwards.
  Banning a pilot does the same revoke before the local token is wiped. Deleting an account
  removes its characters, tokens, sessions, consent
  records and group memberships (`DELETE FROM accounts WHERE id = '<account id>';`). The audit
  log is append-only and is not deleted: the link from its entries to the account is cleared,
  but entries keep the IDs they were about, and some keep a name in their details (for example a
  character added to a group). That is the policy: audit entries are kept and pseudonymised,
  not deleted, because they are the record of who had access to what. Tell the pilot so.
