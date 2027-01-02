<!-- SPDX-FileCopyrightText: 2026 Thrainkrilleve -->
<!-- SPDX-License-Identifier: AGPL-3.0-only -->

# Access control

Guests, groups, States, who may sign in to other apps, the user directory and the audit log.

## Guests

A pilot in the default State (Guest, or no State yet) sees only their own pages and
recruitment: **Overview, Characters, Services, Security and Recruitment**. Every other page is
hidden, and the server refuses the rest of the API with "Not available to guests" (403). This
is for opsec: someone outside the organisation can't see groups, timers, fleets, doctrines,
SRP, buyback or the news feed, and can't ask to join groups.

- Guests hold **no permissions**, even from a group they're in.
- Superadmins are never treated as Guests.
- Sign in with Sovrel (OIDC apps) is unchanged: each app's State rules decide.
- The moment a pilot's State changes to a member State, the next request sees everything their
  State and groups allow.

## Smart groups

A group can follow rules (**Access Control → Groups → Rules**): a character in a corporation,
alliance or faction, every character fully shared, in or not in another group, in a State, a
number of PAPs in the last days, or Discord linked. Choose *all of* or *any of*, and *must not*
for any condition. **Preview** shows who'd be added, removed or given grace before you save.

- **Automatic** groups ("How pilots join" → Automatic): Sovrel adds every pilot who passes and
  whose State is eligible, and removes those who stop passing. Nobody can join or ask.
- **Open, requestable and hidden** groups with rules: pilots must pass to join or be approved,
  and are removed when they stop passing.
- **Grace** (0 to 30 days): a member who stops passing sees a notice on the Groups page and
  leaves when it runs out.
- Members a manager **added by hand** stay whatever the rules say; the member list flags them.

Rules are checked when you save them, when a pilot's State is re-checked (sign-in, affiliation
or scope changes), and about hourly for every group. Changes are audited as
`group.member_added`, `group.member_removed` and `group.rules_grace_started` with reason
`rules`, and rule edits as `group.rules_updated`.

## OIDC clients (Sign in with Sovrel)

Another app (a wiki, a forum, a mapper) can send pilots here instead of running its own EVE
application. You need `admin.oidc.manage` (superadmins have it). Open **Admin → OIDC Clients**.

**Adding an app that has a manifest (the easy way).** Click **Add an app** and enter the app's
address. Sovrel reads `/.well-known/sovrel-app.json` from it and fills in the name, return
URLs, scopes, refresh tokens and the EVE categories it borrows. Choose who may sign in, then
save. If the manifest names a setup page, you get a **Finish setup in …** button: it opens the
app once and hands it its client id and secret, so nothing is copied by hand (the link works
once, for 15 minutes). **Update from app** on the client reads the manifest again and shows what
changed before you save. Only public `https` addresses are read.

App authors: how to write a manifest and a setup page is in
[Connecting apps](Connecting-Apps.md#let-admins-add-your-app-in-one-step).

**The Apps menu.** Every app that's enabled appears in an **Apps** section of members' menu,
for the pilots its access rules let sign in (superadmins see every app). It opens in a new tab,
at the app's own address or, if none is set, at the site behind its first redirect URI
(`https://map.example.com/`). Guests see no apps. Untick **Show in members' Apps menu** for an
app members shouldn't open directly, such as a bot or a background service; it can still sign
in.

**Arranging the menu.** On Admin → Organisation, **Default menu** sets the menu every pilot
starts with: the order of sections and pages, which section a page or app is in, hidden pages,
and Favourites pinned at the top. Each pilot can change their own with **Customize menu** at the
bottom of the menu, and go back to yours with **Use the default menu**. A layout never changes
access: a page a pilot may not open doesn't show, wherever it's placed.

**Adding an app by hand:**

1. **New client by hand.** Name it, pick confidential (it has a secret) or public (PKCE only).
2. Paste the app's redirect URL, one per line. It must match exactly. `https` only, except
   `http://localhost` and `http://127.0.0.1` for a dev machine. No wildcards.
3. Tick the scopes the app may ask for. `openid` is always on. Refresh tokens stay off unless
   you turn them on and include `offline_access`.
4. Pick which States or groups may sign in. With none selected, only superadmins can. That is
   the default so a new client is not open to everyone.
5. Save. Copy the client id and, for a confidential client, the secret. The secret is shown
   once. Rotating it replaces the old one immediately and signs pilots out of that app,
   unless you tick **Keep current sign-ins**.
6. Pilots go straight to the app: your access rule decides who gets in, and nobody is asked again
   when the app wants more. A pilot can turn an app off on **Connected Services**. It then stays
   off until they open the app and allow it on the screen Sovrel shows.
7. Optional, confidential clients only: tick **ESI token loan** categories. The app can then
   borrow short-lived EVE access for pilots' characters (`POST /ext/v1/esi-token` with its
   client id and secret), limited to those categories and to what each character
   shares, for pilots who signed in to the app and haven't turned it off. Pilots see which apps borrowed what on
   **Connected Services**. See [Borrow EVE access](Connecting-Apps.md#borrow-eve-access).

8. Optional, apps with the `groups` scope: press **Set up** next to **Live updates** on the app's
   card and enter its webhook address. Sovrel then tells the app when a pilot's State or groups
   change, or when they lose access. It asks for your passkey and shows a signing secret once, for
   the app. Pilots aren't asked again. **Send a test** checks the address, and the card shows the last delivery or what went wrong. See
   [Get told when something changes](Connecting-Apps.md#get-told-when-something-changes).

**Example, Wormies** (the wormhole mapper, at `https://map.example.com`): a confidential
client with redirect `https://map.example.com/auth/allianceauth/callback`, scopes
`openid profile groups characters offline_access`, refresh tokens on, the groups that may use
the mapper, and the **Location** loan category. Wormies reads `character_id`,
`character_name`, `characters`, `groups` and `state` from userinfo; set its permission claim to
`app_access`.

The issuer other apps use is your `PUBLIC_URL`. How an app signs pilots in, reads the read API
and borrows ESI, with code, is in [Connecting apps](Connecting-Apps.md).

## Access control

States, their rules and permissions, and Groups are managed on
**Admin → Access Control** (needs `admin.states.manage`). Which ESI categories pilots are asked
for is set on **Admin → Organisation** (each category's level), not on a State. Rule targets are found by their exact
in-game name (for example `Example Alliance.`, with the dot). Every change is written to the audit log
with who made it and from which IP, and pilots move to their new State within seconds.

Pilots join groups on **Groups & SIGs**:

| Kind | How pilots get in |
|---|---|
| Open | Join directly, if their State is eligible |
| On request | Ask; a group manager approves or rejects in **Manage** |
| Invite only | Hidden from non-members; managers add pilots by character name |

Only admins (`admin.states.manage`) make or unmake group managers. `groups.members.manage`
can add and remove members of any group; a group manager can do that for their own group.
Neither can grant a group that carries a permission they do not hold. Only a superadmin can
change the membership of a superadmin, or of a group that grants `admin.states.manage`.

A **member State** has a corporation or alliance rule. Guest (the default) and Blue (a State
whose rules are only standings or a faction) are non-member States.

Membership follows three rules:

- A **manual add** (from Manage, or from the account panel, including "add anyway" when the
  pilot's State is not eligible) stays when the pilot moves from one member State to another,
  and when someone edits the group's allowed States. It is removed when the pilot falls from a
  member State to a non-member State. Each of those removals is audit-logged with the reason
  `left organization`, and Discord role sync is queued in that same change.
- An **automatic** membership (an open join, an approved request, or a row from before manual
  membership existed) is removed when the pilot's State is no longer eligible. That removal is
  audit-logged with the reason `state_not_eligible`.
- A **manual remove** blocks the pilot from joining again, or from having a request approved,
  until a manager adds them back. Leaving the organisation does not write that block.

`states.members.manage` (and `admin.states.manage`) can force a pilot's State, with an optional
reason and an optional expiry. The affiliation re-check keeps that State. If affiliation itself
falls to a non-member State, a non-member override is cleared early and audited with the reason
`left organization`. An override that forces a member State is kept, and one audit row flags
that it is holding the pilot after they left. Clearing the override, or letting it expire, puts
the pilot back on automatic evaluation.
The same grant rule applies: you cannot force a State that carries a permission you do not hold,
and only a superadmin can force a State that grants `admin.states.manage` or change a
superadmin's State. The forced State is shown on the State page and on the account panel.

- **Superadmin** bypasses everything. Keep it to two or three trusted people. A superadmin makes
  or unmakes others on **Admin → Users**; nobody can remove their own superadmin there.
- The very first superadmin comes from the installer's one-time setup link
  ([Installation, step 5](Installation.md#5-become-superadmin-with-the-setup-link)), or on the
  server, after that character has signed in:
  `docker compose exec sovrel core-api superadmin grant "Main Name"`
  (without Docker: `sudo sovrel superadmin grant "Main Name"`, without `sudo` on Windows).
  `revoke` with the same name removes it. An apostrophe in the name is safe: the name is not
  pasted into SQL.
- Every state change is written to the `audit_logs` table. A database trigger blocks edits and
  deletes of existing rows, so the log can only grow. Read it on **Admin → Audit Log**.

## Users

**Admin → Users** lists every account, searchable by any of its characters (alts too), with
filters for State, group, token problems, default State, no Discord and superadmins. 50 accounts
a page.

| Permission | Gives |
|---|---|
| `admin.users.view` | The directory and every account panel, read-only |
| `admin.users.manage` | The actions below (and the view) |
| `admin.audit.view` | **Admin → Audit Log** |
| `groups.members.manage` | Add and remove members of any group |
| `states.members.manage` | Force or clear a pilot's State |

An account panel shows:
- its characters, with token status, organisation scopes EVE has not granted, and switched-off categories
- its State and the rule that gave it
- its groups and pending requests
- its Discord link and the last sync error
- active sessions and the last sign-in
- its history from the audit log

**Actions,** each written to the audit log with who did it:
- change the main (the State, groups and home pages follow)
- add to or remove from a group (only groups its State may join; a manual add is kept if the State later changes)
- force a State, or clear that override, when the account also holds `states.members.manage` or `admin.states.manage`
- re-check the State now
- re-sync Discord
- sign out everywhere
- remove a character (not the main): CCP is told to end its ESI access and what Sovrel stored
  for it is deleted. Background-check findings stay for their retention period. The pilot can
  add it again by signing in with it; to keep it out, blacklist it.
- move a character to another account (it keeps its token and data)
- merge the account into another one, when one person ended up with two: its characters,
  groups, applications and the rest move over, and this account is deleted. The audit log
  keeps its entries under the old account's ID; the merge entry links the two.
- suspend the account, with a reason and an optional end date: it is signed out, can't sign
  in and loses its Discord roles. Nothing is deleted; lifting it, or the end date, restores
  everything.
- delete the account, as the pilot's own Erase would

The last five ask for a fresh MFA confirmation. Only a superadmin uses them on a superadmin's
account. Nobody merges, suspends or deletes their own account here, or moves a character
into it. A superadmin can also **reset someone's two-step sign-in** (every passkey and
authenticator app) from the panel, confirming with a passkey.

Pilots can also change their own main on **Characters → Make main**, and remove an alt there
with **Remove**.

Blacklisting is on **Admin → Blacklist**: blacklisted characters can't sign in.

## Audit log

**Admin → Audit Log** shows every entry, newest first, 50 a page. Filter by action (or every
action of a kind, such as all group actions), by date, by text in the IDs and details, or by
account. From an account panel, **Full history** opens the log filtered to that account. That
filter covers what was done to it, what it did, its characters, and group changes about it.
Entries whose actor shows as "Sovrel" were made by Sovrel itself, or by an account that has since
been deleted.
