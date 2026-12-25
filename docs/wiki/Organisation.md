<!-- SPDX-FileCopyrightText: 2026 Thrainkrilleve -->
<!-- SPDX-License-Identifier: AGPL-3.0-only -->

# Organisation

The org tree and the leader tools: members, reports, recruitment, wallets, structures, timers, fleets, doctrines, SRP, buyback and home pages.

## Organisation (coalition, alliances, corporations)

**Admin → Organisation** (needs `admin.org.manage`) sets the shape of the site once: a
coalition, one alliance, or one corporation. A coalition then gets member alliances, added by
exact name. Corporation pages are created by themselves as soon as a pilot whose **main** is in
a member alliance signs in or is re-checked, and move if the corp changes alliance.

| Who | Sees | Leads |
|---|---|---|
| A pilot | Their main's corporation, its alliance and the coalition home | Nothing |
| Corp CEO and directors | As above | Their corporation page and its members |
| Executor corp's CEO and directors | As above | Their alliance and every corp in it |
| Members of a page's leadership group | As above | That page and everything below it |
| Superadmins | Everything | Everything |

Pilots never see another alliance's or corporation's pages; the server answers 404 for them.
CEOs and executors are read from EVE's public data hourly (or with **Refresh from EVE**).
Directors are recognised only for pilots who granted
`esi-characters.read_corporation_roles.v1`; a director whose roles haven't been re-read for 26
hours stops counting. Every change on the page is written to the audit log (`org.*`).

**Modules.** The same page has an on/off switch for Structures and timers, Fleets and PAPs,
Doctrines, SRP and Buyback. Off hides the module's pages and its API answers 404; its data stays
and comes back when you turn it on. Every module starts on.

**What Sovrel asks pilots for.** Each EVE scope category is **Automatic** unless you pick a
level by hand. Automatic means *Requested* while a module that's on, or an enabled app that
borrows it, needs the category, and *Optional* otherwise; the page says what needs it. A level
you choose by hand (Off, Optional or Requested) stays until you set it back to Automatic.

### One Sovrel per alliance or coalition

One Sovrel serves one organisation: one database, one vault key, one set of admins. That can be a
single corporation, an alliance, or a coalition with its member alliances, their corporations and
[holding corporations](#holding-corporations). Blues don't need a page: give them a State of their
own with [state rules](Access-Control.md).

There is no way to host two separate organisations on one Sovrel, and none is planned. Superadmins
see everything, backups hold everything, and a mistake in one would reach the other. Two
organisations that don't share leadership should each run their own.

| You are | Do this |
|---|---|
| A coalition with shared leadership and one set of admins | One Sovrel, set up as a coalition |
| Alliances that work together but keep their own pilots' data | One Sovrel each, and share the tools (below) |
| A corporation in an alliance that already runs Sovrel | Use the alliance's |

**Sharing a wiki, forum or mapper between separate Sovrels.** Each Sovrel is an OpenID Connect
provider. Register the tool on each one, and add each one to the tool as a sign-in choice
("Sign in with Alliance A", "Sign in with Alliance B"). Each alliance decides who of its own pilots
may use the tool, and a pilot who leaves loses it there. No tokens, characters or background
checks pass between the Sovrels: the tool sees only what each pilot's sign-in sends it.

- The tool has to support more than one OpenID Connect provider. Wiki.js 3 does; Discourse takes
  only one. For a tool with one, run it with one alliance's Sovrel and make the others' pilots a
  State there.
- Group names come from each Sovrel separately, and the same slug can exist in both. Give shared
  groups names that say whose they are, such as `alliance-a-fc`.
- One Sovrel can't sign in to another. Groups and States don't sync between them.

How to register a tool is in [Connecting apps](Connecting-Apps.md#set-up-common-tools).

### Account overview

Every account has an overview (`/account/<account id>`). Links to a character
(`/pilot/<character id>`, from **Characters & Tokens**, member lists or **Admin → Users**) open it with
that character picked. Across the top: the main, and totals for the whole account (skill
points, wallets, estimated asset value, ships). Below that, a character switcher ("All
characters" or one) and these tabs:

| Tab | Shows |
|---|---|
| Overview | All characters in one table (SP, wallet, assets, ship, location, last login), or one character's page (below) |
| Skills | Total and unallocated SP, an SP graph (one point a day), the training queue, and a chart of where the SP is (trained, or still in the queue) with each skill group as a bar you can open. Picking a skill shows what it needs, which skills it leads to and which ships need it, marked by whether this pilot can already train or fly them |
| Clones | Home station, last clone jump, active implants, jump clones with their implants |
| Assets | Value by location; open a location, then any ship or container inside it. Search by item, name or group; **Ships only** lists every ship |
| Wallet | Balance and 30-day in/out per character; a **Breakdown** (the default) of ISK in and out per day and by entry type, for 7, 30 or 90 days or everything kept, with each type's biggest counterparties; the journal (search, filter by entry type); market transactions; **Who ISK moved to and from**, with the account's own characters marked |
| Market | Open buy and sell orders (with what sell orders are worth and what's held in buy escrow), and finished orders from the last 90 days |
| Contracts | Contracts issued or received (EVE lists about the last 30 days): type, title, who to whom, price or reward, status. Filter outstanding or finished, search by title |
| Mail | Mail headers (sender, subject, recipients). Opening a mail reads its text from EVE at that moment; the text is never stored. **Every mail a leader or superadmin opens is written to the audit log** (`account.mail_read`) |
| Notifications | In-game notifications (structure alerts, war declarations, corp applications and so on), filtered by type, with the details EVE sends |
| Contacts | The contact list with standings, watched and blocked marks, and NPC standings (factions, NPC corporations, agents) |
| Kills | Kills and losses with ship, victim, system and an estimated value (CCP's average prices), with totals |
| History | Employment history of every character, character age and security status (public data, read daily) |

Lists are 50 a page. Asset values use CCP's average market prices, refreshed daily: an
estimate, not what the items would sell for. Blueprint copies count as zero.

**What is collected, and how long it is kept.** The character sweep reads each shared
category on its own interval and keeps:

- skills, the queue, jump clones and assets: replaced on every read (assets every 6 hours);
- the wallet journal, market transactions and the daily SP points: added to, and deleted
  after **180 days**. EVE itself only returns the last 30 days of journal, so history builds
  up from the day a pilot shares their wallet.
- mail headers and notifications: added to, deleted after **180 days**. Mail text is never
  stored;
- contracts and market orders: updated on every read; finished ones are deleted after
  **180 days**;
- contacts and NPC standings: replaced on every read;
- killmails: which ones each character was on (deleted with the category), and the killmails
  themselves, which are public and kept. Up to 25 new killmails are read per character per run.

When a pilot switches a category off, new collection stops and its rows are deleted at once. Findings already made from them are kept for the report retention (7 to 365 days, 180 by default), then deleted. When a token is lost or
stops granting the scopes, they go at the next sweep (within about 5 minutes).

**Who sees it:** the owner; leaders of the unit the owner's main belongs to, or any unit above
it; superadmins. Anyone else gets 404. Each tab a leader or superadmin opens is written to the
audit log as `account.viewed` (with the tab), at most once per tab every 10 minutes. Every mail
they open is logged separately as `account.mail_read`, every time:

```sql
SELECT created_at, actor_account_id, target_id, metadata->>'tab', metadata->>'as_leader_of'
FROM audit_logs WHERE action = 'account.viewed' ORDER BY id DESC LIMIT 20;
```

### Character pages

Each character also has a page, shown on the account overview's Overview tab when that
character is picked: portrait, corporation and alliance, age, security status, corporation
history, and one card per category with what it is and who sees it. A card whose category is switched off says so and shows nothing, even if data was
collected before. Pilots can press **Refresh now** (at most once a minute).

Leaders of the unit a pilot's **main** belongs to, or of any unit above it, can open the same
page read-only for any of that pilot's characters: this is the background check. Each view is
written to the audit log as `character.profile_viewed` with the unit the leader acted for.
Anyone else gets 404.

```sql
SELECT created_at, actor_account_id, target_id, metadata->>'as_leader_of'
FROM audit_logs WHERE action = 'character.profile_viewed' ORDER BY id DESC LIMIT 20;
```

### Members and compliance

**Members** (under Management) appears for anyone who leads a page. Pick a page you lead to see
every pilot whose main is in it or below it, one row per pilot with their characters folded
underneath. Each row lists its checks:

| Check | Kind | Means |
|---|---|---|
| No working token | Problem | A character's token was revoked, changed owner, or never existed |
| Missing scopes | — | Not raised from a State. Scopes are the categories on Admin → Organisation. A token stays valid unless EVE revokes it or the character changes owner. Characters lists organisation scopes EVE has not granted. |
| Not a member State | Problem | The pilot has no State, or only the default one |
| Characters outside | Note | An alt is in a corporation / alliance outside the organisation |
| Switched off data | Note | The pilot switched off categories (which ones) |
| Inactive 30+ days | Note | No character has logged in for 30 days (needs the location category) |
| Discord | Note | Discord isn't linked, or the pilot left the server (only with Discord set up) |

**Registration by corporation** compares the characters registered in Sovrel with the
corporation's in-game member count (EVE's public data, read hourly).

**Export CSV** downloads the list; each export is written to the audit log as
`leadership.members_exported`. Up to 5,000 pilots are listed per page; pick a lower page for
bigger groups. Leaders of a sibling alliance or corporation can't open each other's lists (404).

**Filters.** Chips above the list narrow it to pilots with problems, notes, open report items
or a blacklist mark. A red shield on a row means its background-check report has High or
Medium items; it opens the report.

### Ascended

**Ascended** (under Members) is visible to every signed-in member. A holder of
`members.memorial` marks a pilot who has died: the main and every alt, or one character who
never registered. The mark dialog searches by name: a registered pilot matches any part of the
name, and a pilot who never registered is found by their full name at EVE (a character ID
works too). The record stores the public character id, name,
corporation and portrait, the date of passing, and an optional short note. It does not store
mail, wallet, location or any other private EVE data.

The pilot is left out of Members & compliance: character totals, missing tokens, needs action,
no working token, the Discord check, and the registration gap for their corporation. Background
jobs stop collecting their private EVE data, refreshing their token, running background checks
on the account, and changing their groups. Sovrel does not add or remove their Discord roles.
An admin who wants those roles changed does that in Discord.

Marking, editing and undoing are written to the audit log as `memorial.marked`,
`memorial.edited` and `memorial.undone`. Undo puts the pilot back into compliance. The memorial
itself is not deleted by data retention.

### Background checks, reports and HR

Sovrel writes a **report** per account in plain sentences, for example that a pilot is likely an
unregistered alt, or dealt with a hostile corporation. Each item says what to ask the pilot and
what would clear it. The report is on the account page's **Report** tab.

- **Who can see a report:** superadmins, holders of `hr.audit.view`, and leaders of a page
  the pilot is in, unless the pilot holds a higher post than they do. A non-superadmin cannot open a superadmin's
  report. Never the pilot themself (the same 404 as a missing account). Each view is written
  to the audit log. Another account named in a report is hidden unless the viewer could open
  that report.
- **Severity:** High items are "likely" or "very likely", Medium "possibly". Weaker signals stay
  in **Raw findings** at the bottom. HR or a superadmin can mark an item **Expected** (a known
  alt, an agreed deal) or **Dismiss** it; that status is global, and the previous status and
  note are in the audit log. Restore it from Raw findings. Applicants are checked on everything;
  members on a recent window, from 1 to 365 days.
- **Retention:** a finding from data the pilot still shares is kept for the days set under
  Thresholds (7 to 365 days, 180 by default) after it was last seen, then deleted, along with
  lookups and alert rows that nothing still cites. Switching a category off, or losing the
  token, stops new checks on that data, but findings already made are kept as a record and
  expire the same way, counted from when each was last seen.

The public build ships with no rules enabled, so reports stay empty until an admin adds some.
Build detection rules, or add the optional starter pack, under Admin → Background Checks →
Rules. The starter pack stays off until you enable it. Packs import and export as JSON. Rules
are stored as data in your database. Set the thresholds on this page. No files needed. The page
starts with values a typical corporation can run with. See
[Development](Development.md#background-check-checks) and
[Configuration](Configuration.md#background-check-thresholds).

**Admin → Background Checks** (`reporter.manage`): run now; test; alerts for Medium items and
new registrations; daily or weekly digest; the manual hostile and friendly lists (standings,
our own units and both blacklists are added automatically); thresholds; Rules (build, test,
import and export detection rules); and the report rules
(turn a rule off or change its score). A friendly entry that overrides a blacklist hit is
called out on the lists page. The Discord webhook and the alliance sheet link are
superadmin-only. Alerts post the pilot's name and a link, not the finding: evidence, blacklist
reasons, mail and conclusions stay in Sovrel. Findings are kept 7 to 365 days after they were
last seen (180 by default).

**Blacklist** (`blacklist.manage`): blacklisting an account, or adding a character to the Sovrel
blacklist, blocks that character from signing in, ends the account's sessions, revokes its ESI
tokens and drops the account to the default State. Corporation entries, alliance entries and
the alliance sheet do not block sign-in; they show up in reports. You cannot blacklist a
leader you do not outrank. Blacklist a member from their Report tab, or add any character,
corporation or alliance by name on **Admin → Blacklist**. Reasons can be restricted to
`blacklist.view_restricted` or `blacklist.view_ultra_restricted`, and you cannot change or
remove an entry above your level. Entries from the alliance sheet are read-only in Sovrel.

**HR → HR Audit Queue** (`hr.applications.act`): everyone signed in who isn't in a member
State yet. The report columns need `hr.audit.view` as well. Claim an applicant; only the
person who claimed them can approve, reject or release, and a second claim is rejected.
Notes are kept as a history, not overwritten. This records the decision; membership itself
still follows the State rules. Every action, and each look at the queue, is audit-logged.

### Recruitment and applications

Each corporation can have a public **recruiting page**. Its leaders open **Management →
Applications**, pick the corporation under *Recruiting pages*, and write a headline, an
*About us*, requirements and up to 30 questions (short text, long text or a choice). Tick
*Open* to list it at `/join` and on the sign-in page; the page link is shown next to the box.
Holding corporations and alliance pages can't recruit.

- **Recruiters:** pick a group as the corporation's recruiter group. Its members, the
  corporation's leaders (by the usual rank rule), holders of `hr.audit.view` or
  `hr.applications.act`, and superadmins see the corporation's applications. HR with only
  `hr.audit.view` reads but can't decide.
- **Applying:** the pilot signs in through the page (which asks for every category the
  organisation uses), picks a character and answers the questions. One open application per
  corporation. Categories not shared are listed on the application.
- **Reviewing:** claim, release, approve or reject, with a note the pilot never sees. While an
  application is open its reviewers may open the applicant's account, report and HR snapshot,
  even though the pilot isn't in the corporation yet; the audit log says *Application to …*.
  Approving records the decision only: invite the pilot in game, and membership follows the
  State rules once they join.
- **HR snapshot:** if an applicant switches a category off, the data Sovrel held is copied to a
  read-only snapshot (at most 5,000 rows per table) before it is deleted, shown on the
  account's **HR snapshot** tab to anyone who may read the account, never to the pilot. It is
  deleted when the category is shared again, or after the report retention under *Thresholds*.
- **Audit log:** `recruitment.page_saved`, `application.*` and `hr.snapshot_frozen`.

### Corporation wallets

**Corp Wallets** (under Management) appears for anyone who leads a page. A corporation page
shows its own wallet; an alliance or coalition page (alliances have no wallet in EVE) adds up
every connected corporation below it, and you can pick one corporation to see it on its own.
Views: a **Breakdown** of ISK in and out per day and by entry type, the **Journal** (by
division, search, entry type) and **Who ISK moved to and from**.

**Connecting a wallet.** A leader of the corporation (or of a page above it) clicks **Connect
wallet** and signs in with EVE once, as a character in that corporation with the
**Accountant**, **Junior Accountant** or **Director** role. That sign-in asks for one extra
scope, `esi-wallet.read_corporation_wallets.v1`; ordinary pilots are never asked for it. The
character is added to the leader's account if it isn't already, and later sign-ins on that
account keep asking for the scope so it isn't lost. **Your EVE application must allow this
scope** (see [Installation](Installation.md)), or EVE refuses the connect sign-in.

- Only leaders of the corporation and of the pages above it can see its wallet (404 for
  everyone else), as on Members.
- Connecting replaces any earlier character for that corporation. **Disconnect** stops the reads
  and deletes the stored balances and journal. Both are written to the audit log
  (`corp_wallet.connected`, `corp_wallet.disconnected`).
- If the character loses the role, leaves the corporation or its login stops working, the
  corporation card says so. Connect again with another character.

### Structures

**Structures** (under Operations) appears for anyone who leads a page, like Corp Wallets. It
lists the connected corporations' Upwell structures with their state, reinforcement timer
(EVE time), fuel left and services, and the last 90 days of structure notifications.

**Connecting.** A leader of the corporation (or of a page above it) clicks **Connect
structures** and signs in with EVE once, as a character in that corporation with the **Station
Manager** or **Director** role (or the CEO). That sign-in asks for
`esi-corporations.read_structures.v1` and `esi-characters.read_notifications.v1`. **Your EVE
application must allow both** (see [Installation](Installation.md)). Sovrel then reads:

- the structure list every hour (EVE caches it that long);
- that character's EVE notifications every 10 minutes, keeping only structure ones: attacks,
  shields and armor lost, destroyed, low power, fuel, services offline, anchoring and
  unanchoring, plus skyhook, sovereignty, customs office and control tower alerts.

Reading notifications is the same scope as the **Notifications** category, so the connecting
character also shares its notifications like any pilot who shares that category. The connect
screen says so. If the pilot switches that category off later, the card says attacks aren't
seen.

**Discord alerts.** On a connected corporation, **Add Discord alerts** takes a webhook link
(channel settings → Integrations → Webhooks); **Send a test** checks it. Sovrel posts new
structure notifications, and fuel under 7 days, 3 days and 1 day (once each until refuelled).
Anything older than 6 hours isn't sent, so connecting or adding a webhook doesn't replay old
alerts. The webhook is stored encrypted with the vault key. Attacker names in alerts are other
players' text and are escaped.

- Only leaders of the corporation and of the pages above it can see it (404 for everyone else).
- **Disconnect** stops the reads and deletes the stored structures, notifications and webhook.
  Audit log: `structures.connected`, `structures.disconnected`, `structures.webhook_set`,
  `structures.webhook_removed`.
- Skyhooks and sovereignty hubs aren't in EVE's structure list, so they only show up through
  their notifications.

### Timer board

**Timer Board** (under Operations) is open to every pilot. It lists the structure and
sovereignty timers posted for their corporation, alliance and coalition, with the time in EVE
time and a countdown, and keeps past timers for 48 hours.

**Reach.** Every timer is posted for one page. Members of that page and of the pages under it
see it, and so do leaders above it. A timer posted for a corporation stays inside it.

**Adding timers.** Give FCs the `ops.timers.manage` permission through a group or State (Admin →
Access control). They add timers for their own corporation, alliance or coalition; leaders add
them for the pages they lead. **Add timer** takes the page, whose structure it is (ours,
theirs, third party), the kind, the system, the structure, the owner, notes and when it comes
out: either the time left as EVE shows it (`1d 4h 30m`) or the EVE time (`2026.12.10 14:30`).
The same people edit and delete them.

**Our structures** connected under [Structures](#structures) add their own timers: when one is
armor or hull reinforced, anchoring or unanchoring, its timer appears on the board for the
corporation's alliance straight after the hourly structure read. A repair removes it.
Skyhooks, sovereignty hubs, customs offices and mercenary dens aren't in that list, so their
reinforcement notifications add timers instead. Leaders can move these game timers to another
page and add notes, but not delete them.

**Discord.** Leaders see **Discord reminders** at the bottom of the board: one webhook per page
they lead, with **Send a test**. Timers go to the webhook of the page they were posted for, and
only that one, so an alliance channel never gets a corporation-only timer. Once a webhook is
set, choose for it:

- **Post new timers as they're added** (on by default).
- **Reminders before the timer:** any of 24 h, 6 h, 3 h, 1 h, 30 min, 15 min and 5 min (1 h by
  default). Steps already behind a timer when you save aren't sent.
- **Ping:** none, `@here`, `@everyone` or a role. With [Discord](Configuration.md#discord) connected, pick the
  role from the server's list; otherwise type its ID (turn on Developer Mode in Discord,
  right-click the role and **Copy Role ID**). Pings go on reminders, and on new timers too if
  you tick that. Sovrel warns when the role isn't mentionable: turn on **Allow anyone to
  @mention this role** (Server Settings → Roles) so the ping notifies.

The webhook is stored encrypted with the vault key; notes and names are escaped and nothing
but the chosen ping can mention anyone.

- Audit log: `timers.created`, `timers.updated`, `timers.deleted`, `timers.webhook_set`,
  `timers.webhook_settings`, `timers.webhook_removed`.
- Control towers aren't read yet; add their timers by hand.

### Fleets and PAPs

**Operations → Fleets & PAPs** records who was in a fleet.

- **Who creates fleets:** pilots with `ops.fleets.manage` (give it to an FC group on **Admin →
  Access control**) for their own corporation, alliance or coalition; leaders for the pages
  they lead. A fleet is seen by members of its page and of every page under it. Its creator and
  the leaders of its page see who was there; only leaders delete it.
- **Tracking with EVE:** pick the FC character and tick **Track with EVE**. The character
  shares **Fleet command** (`esi-fleets.read_fleet.v1`) once, from the fleet page, and must be
  the fleet boss in game. Sovrel reads the fleet every 5 minutes for up to 12 hours; **Record
  now** reads at once. Add `esi-fleets.read_fleet.v1` to the EVE application's scopes.
- **PAP links:** open one for 15 minutes to 4 hours and paste it in fleet chat. Pilots who can
  see the fleet tick which of their characters were there. The FC can remove a wrong PAP.
- **My PAPs** lists a pilot's own PAPs. **Statistics** (leaders) shows 30, 90 or 365 days per
  pilot, corporation and fleet type, with a CSV export that is written to the audit log.
- Fleets and PAPs are kept a year. Creating, ending and deleting fleets, links, removed PAPs and
  exports are audit-logged.

### Doctrines and fittings

**Operations → Doctrines** lists the ships and fits your groups fly.

- **Who manages:** pilots with `ops.doctrines.manage` (*Create and edit doctrines*, give it to a
  fitting or FC group on **Admin → Access Control**) for their own corporation, alliance or
  coalition; leaders for the pages they lead. Members of a page and of every page under it see
  its doctrines.
- **Adding a fit:** paste it in EFT format (in EVE's fitting window, **Copy to clipboard**), or
  load one of your saved fittings in game. Every item must match EVE's data; misspelt lines
  are listed and nothing is saved.
- **Using a fit:** **Copy EFT** to paste into EVE, or **Save** it to one of your characters'
  fittings in game. Loading and saving fittings needs the **Fittings** category
  (`esi-fittings.read_fittings.v1`, `esi-fittings.write_fittings.v1`), shared from the page;
  add both scopes to the EVE application.
- **Can I fly it?** Each fit shows which of your characters can fly it and the skills each is
  short, from the *Skills & clones* category. Leaders of the page also see **Who can fly it**
  among their members.
- **Ship stats:** each fit shows DPS and volley, EHP and resistances, capacitor, speed and align
  time, targeting and lock times, and fitting use, worked out by EVEShip.fit's dogma engine. Pick *All skills V* or one of your characters to see
  the fit with their skills; anything they couldn't fit (CPU, powergrid, slots) shows in amber.
  Under *Modules, ammo and drones* you can turn each module off, on, running or overheated,
  pick the ammo or script in each module and choose how many drones or fighter squadrons are
  out, as in EVE's own simulation; the stats follow, and *Reset* goes back. Tank also shows
  shield boost, armour and hull repair and passive shield recharge in HP/s. Fits read from the
  game load the ammo in their cargo.
  No implants, boosts or fleet bonuses. The server fetches the engine's
  data from the npm registry with the SDE; until the first fetch finishes the section says so.
- Creating, changing and deleting doctrines and fits are audit-logged.

### Ship replacement (SRP)

**My SRP** and **Management → SRP Payouts**.

- **Claiming:** pilots claim a loss of their own characters from the last 30 days. Losses from
  characters that share *Kills* are listed; any other loss can be claimed by pasting its ESI
  killmail link (in game: *Copy External Kill Link*). Link the fleet it was lost in, or pick the
  corporation, alliance or coalition that should pay.
- **Approving:** leaders of the claim's page, and members of it with `ops.srp.approve` (give it
  to an SRP group on **Admin → Access Control**), approve with an amount (the killmail's value
  is suggested; type `50m` or `1.2b`) or reject with a reason the pilot sees. Nobody decides
  their own claim. The queue shows whether the character has a PAP in the linked fleet.
- **Paying:** pay in game, then tick the approved claims and **Mark paid**. **Export CSV** on
  the Approved tab is the payment list.
- Claims, decisions, payments and exports are audit-logged.
### Buyback

**Operations → Buyback** buys items from pilots at a share of the Jita price.
**Management → Buyback Programs** is where programs are run.

- **Who runs programs:** only people holding `ops.buyback.manage` (*Run buyback programs*),
  for the pages they belong to or lead. Leading a page alone isn't enough: grant the permission
  through a group (superadmins always have it).
- **Starting a program:** on **Buyback Programs**, pick a page under **Start a program** and set:
  - the **buyback character** pilots contract to (one of your own characters, sharing
    *Contracts*);
  - where to contract. Type the name, or search: with *Find stations and structures* shared
    for the buyback character, the search button lists the stations and the structures it can
    dock at;
  - the share of Jita buy paid;
  - how long quotes hold.
- **A program's page:** click a program for its numbers (ISK bought in the last 30 days and all
  time, open quotes, problems, ISK per day, top items and sellers), its quotes, and its
  settings.
- **Selling:** pilots paste items (EVE's inventory copy, or `Tritanium x 1000` lines) and get
  each priced at the program's share of the best Jita 4-4 buy order. A long paste may come
  back with some items still waiting for prices: press **Price it again**. Accepting gives a
  code. The pilot then makes an item exchange contract to the buyback character, asking exactly
  the total, with the code in the description.
- **Checking:** every 5 minutes Sovrel reads the buyback character's contracts and marks each
  quote **matched**, or **problem** with the reason (wrong price, missing or extra items, made
  late). **Check contracts now** on the program's page reads at once. Accept the contract in
  game as usual.
- Program changes, quotes, cancels and checks are audit-logged.

### Holding corporations

A corporation can keep holding corps outside the alliance for structures, assets or ISK. Its
CEO, directors or leadership group add them on the corporation's page in **Home Pages** under **Holding
corps**: find the corporation by name and pick it. No admin approval is needed; every change is
in the audit log (`org.holding_added`, `org.holding_removed`).

- Only that corporation's leaders (and the holding corp's own CEO and directors) see a holding
  corp. Alliance and coalition leaders don't, and alliance pages, member counts and roll-ups
  leave it out. Superadmins see everything.
- Its page works like any corporation's: connect its wallet under **Corp Wallets** and its
  structures under **Structures**. Timers from its structures go to the corporation's timer
  board, never the alliance's.
- Being in a holding corp gives no access: pilots belong where their main is. Alts in a holding
  corp don't count as "outside the organisation" on the Members page.
- A corporation in a member alliance, or one that already has a page, can't be a holding corp.
  Removing a holding corp deletes its page and its wallet and structure connections.

### Home pages

**Home Pages** shows each pilot their corporation, alliance and coalition as tabs. Each page has
an about text and an updates feed (pinned first, then newest). Leaders of a page, or of any page
above it, see **New update**, can edit, pin and delete updates and edit the about text; leaders
also see the pages below theirs and the member list. Updates use a small Markdown subset (bold,
italic, links, lists, headings, quotes, code); raw HTML is never rendered, and links only go to
`http(s)`, `mailto` or this site. Every change is audit-logged (`home.*`).
