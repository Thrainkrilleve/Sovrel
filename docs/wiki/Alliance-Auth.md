<!-- SPDX-FileCopyrightText: 2026 Thrainkrilleve -->
<!-- SPDX-License-Identifier: AGPL-3.0-only -->

# Moving from Alliance Auth

For an alliance or corporation that already runs [Alliance Auth](https://gitlab.com/allianceauth/allianceauth)
and wants Sovrel to take over sign-in, groups and Discord roles. The import is one file, uploaded
on **Admin → Import**. It does not copy ESI tokens.

## Who it is for

You already have pilots, States, groups and Discord links in Alliance Auth, and you want those
accounts in Sovrel without asking everyone to register from nothing. A fresh alliance with no
Alliance Auth install skips this page and follows [Installation](Installation.md).

## What comes across

Accounts, characters, States, groups, memberships, pending group requests, Discord links and
smart groups (Alliance Auth's Secure Groups, where Sovrel has a matching rule).

From these Alliance Auth apps, when they are installed:

| Alliance Auth app | In Sovrel |
|---|---|
| Blacklist (`aa-blacklist`) | **Admin → Blacklist**: blacklisted characters, corporations and alliances, with the reason, who added them and when, and the restricted or ultra restricted level. |
| Fleet Activity Tracking (AFAT) | **Fleets & PAPs**: each fleet with its name, type, doctrine, FC and time, and every PAP with ship and system. |
| Fittings | **Doctrines**: each doctrine with its fits. Fits that were in no doctrine go to a doctrine called *Fittings from Alliance Auth*. |
| Ship Replacement (`aasrp`) | **SRP Payouts**: each request with its status and payout. |
| Buyback Program | **Buyback Programs**: the program's name, contract character and rate (100 % minus the tax), turned off until you check it. |

Fleets, doctrines, SRP and buyback belong to a corporation or alliance in Sovrel. The preview
asks which one.

## What does not come across

There are no ESI tokens in the export, and none are created. Also left out, and listed in the
preview or the result:

- characters blacklisted in Alliance Auth that are on a Sovrel account: blacklist the account
  from its page instead
- buyback item rules (taxes per item, refused items) and past buyback contracts
- SRP requests whose killmail can't be read, or whose pilot wasn't imported
- data from Alliance Auth's other apps, which the export header lists as skipped. Set those up
  in Sovrel by hand.

States that list single characters (often a *Blacklist* State) have no Sovrel equivalent: add
those characters on **Admin → Blacklist** yourself.

## Pilots sign in again

Pilots sign in with EVE and land on the imported account. They share each category again,
because Sovrel has no token yet. Tell them that before you switch. Their EVE password is never
in the export or in Sovrel.

## Run both, then switch

1. **Back up** Sovrel ([Backups](Backups.md)) and Alliance Auth.
2. **Export and preview** (below). Apply nothing yet.
3. **Keep Alliance Auth up**, read-only if you can: pilots still use it while you check the preview.
4. **Announce** the day, the new address, and that everyone signs in with EVE again and re-shares.
5. **Apply** the import. Applying asks for a second factor when you have one.
6. **Point the Discord bot at Sovrel** and stop Alliance Auth's bot, so roles are not written by both.
7. Leave Alliance Auth running read-only for a few days in case you need to look something up, then turn it off.

## Read the preview

**Admin → Import** shows the file before anything changes:

- new accounts and characters
- characters that are already on another Sovrel account, or that changed hands (those are skipped)
- Alliance Auth's States, and which Sovrel States they replace
- groups and pending requests
- Alliance Auth permissions in use. Tick the Sovrel permission that stands in for each one. Nothing is granted unless you tick it.
- Secure Group filters Sovrel has no rule for. Those are listed and left out.
- blacklist entries, fleets and PAPs, doctrines and fits, SRP requests and buyback programs, and
  the corporation or alliance the last four go to

SRP needs each loss's killmail. When you apply, Sovrel reads the ones it doesn't have yet from
EVE, asking zKillboard for the killmail's key when Alliance Auth only kept a zKillboard link.

Check the skipped characters and the permission ticks before you apply. Applying runs in one
transaction. A later export adds what is new and leaves the rest: nothing already in Sovrel is
changed. The result lists everything that was left out, to do by hand.

## Back out

Before you apply, **Discard** drops the upload and changes nothing. After you apply, the way
back is the Sovrel backup you took in step 1: restore it
([Backups](Backups.md#what-a-backup-is)) and point Discord back at Alliance Auth. Importing does not
modify the Alliance Auth database.

Audit log: `import.uploaded`, `import.applied`, `import.discarded`.

## Export the Alliance Auth data

On the Alliance Auth server, either install the `aa-sovrel-export` app (**Export to Sovrel** in
Alliance Auth's menu, or `python manage.py sovrel_export export.json.gz`) or run the exporter
without installing it. Both are in
[integrations/allianceauth/README.md](https://github.com/Thrainkrilleve/Sovrel/blob/main/integrations/allianceauth/README.md).

The export only reads. It has no ESI tokens, passwords or secrets. It does have character names,
owner hashes and Discord IDs: keep the file private, upload it on **Admin → Import**, and delete
it when you are done. On a large install the download button can run past the web server's
timeout; use the command instead.
