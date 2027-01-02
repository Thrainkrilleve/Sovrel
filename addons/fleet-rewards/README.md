<!-- SPDX-FileCopyrightText: 2026 Thrainkrilleve -->
<!-- SPDX-License-Identifier: AGPL-3.0-only -->

# R3V-Coin

A Sovrel add-on: pilots earn **R3V-Coin** for the fleets they fly, and spend it on ships and
items in a store their officers run.

## How it works

- **Programs.** Each corporation, each alliance and the coalition can run its own program. A
  program is off until that page's leadership starts it, and coins in one program are separate
  from coins in another. A program counts fleets posted for its page and the pages under it,
  never the pages above it, so a corporation's program doesn't count alliance fleets.
- **Earning.** Every 5 minutes the `earn` job pays each fleet once per account: one coin by
  default, however many of the pilot's characters were there. Managers set the coins for each
  fleet type (0 turns a type off; at most 100), and the change applies to fleets that end
  afterwards. Coins arrive 24 hours after a fleet ends (the hold can be changed). All three
  ways Sovrel records a PAP count: EVE tracking, the PAP link and adding by hand.
- **Backfill.** Starting a program pays for fleets that ended in the last 90 days.
- **Corrections.** If a PAP is removed, or a fleet drops below the program's minimum number of
  pilots, the coins are taken back while the fleet is under 30 days old. After that they're
  final, so Sovrel deleting fleets after a year never takes coins away.
- **Deleted fleets keep their coins.** A fleet that is deleted or vanishes (moved to another
  page, or out of the add-on's chosen pages) is never clawed back, at any age. Officers can
  adjust by hand.
- **Leaving.** A member who leaves the program's page keeps a frozen balance: they can see it
  but can't spend, send or earn. It unfreezes if they come back. Coins never expire.
- **Store.** Officers list items: an EVE type (with its picture and a Jita buy price guide) or
  free text, with a price, stock, a limit per pilot, a category and where to collect it.
  Ordering takes the coins and a unit at once and gives the pilot a code such as
  `R3V-7K2M9QXA`. An officer claims the order, hands the item over in game with the code in
  the contract's description, and marks it delivered. The pilot can cancel until it's claimed;
  an officer can reject it with a reason. Both give the coins and the unit back. Nobody
  fulfils their own order.
- **Transfers and gifts.** A member can send coins to another member of the same program,
  up to the program's cap per transfer (100 by default). The coins are held until an approver
  (not the sender or the receiver) approves or rejects it. A transfer nobody answers in 14
  days goes back to the sender.
- **Grants and adjustments.** Managers can grant coins (prizes, gifts from leadership) or
  adjust a balance, up to 10,000 an entry, with a reason the pilot sees. Nobody changes their
  own balance.

## Who can do what

| Right | Lets you | Who has it |
|---|---|---|
| `addon.fleet-rewards.manage` | settings, coins per fleet type, store items, grants, export | Directors and above, or anyone given it |
| `addon.fleet-rewards.fulfil` | the order queue | Directors and above, or anyone given it |
| `addon.fleet-rewards.transfers` | approving transfers | Directors and above, or anyone given it |

**Directors and above** get all three for their own program without being given anything:

- a corporation's program: its in-game CEO and Directors;
- an alliance's program: the CEO and Directors of its executor corporation;
- the coalition's program: its leadership group in Sovrel, and superadmins.

Sovrel reads the in-game roles every hour, so losing the role ends the rights. Anyone else
needs the permission (Access Control) **and** to be a member or leader of the program's page:
a permission doesn't reach into another corporation's program.

Every change is written to Sovrel's audit log as `addon.fleet-rewards.<action>`: programs,
items, grants and adjustments, orders and their steps, transfers and their outcome, exports.

## What it asks for

A page (R3V-Coin, under Operations), three permissions, the `earn` job every 5 minutes, 500 MB
of storage with the ledger and payout markers append-only, `esi.evetech.net` for item names
and Jita prices, reading members, pages and fleets (`[sovrel]`), and pictures from
`images.evetech.net`. It needs Sovrel with add-on interface 0.1.3 and the page bridge's `download` and `locale`
(Sovrel 0.6.7 or later).

## Where things are kept

All data is in the add-on's own storage; `src/model.rs` lists every key. The ledger
(`ledger/<page>/<account>/<seq>`) can only be added to, and every coin movement is one
conditional batch that checks the balance is still what was read, so two requests can't spend
the same coins. The balance always equals the sum of the pilot's ledger. Managers can download
the full ledger as a CSV file from Settings (or copy it, if the browser refuses the file). Its
column names stay in English so scripts and spreadsheets read it the same in every language.

## Languages

The pages follow the language the pilot chose in Sovrel: English, German (`de`), Russian (`ru`)
and Simplified Chinese (`zh-Hans`). The catalogues are `ui/lang/*.js`, keyed by the English
text; a text missing from one shows in English. Errors and ledger notes from the add-on's API
are translated on the page too: fixed ones by their text, ones with a number or a name by the
patterns in `SERVER_TEMPLATES` in `ui/app.js`. `cargo test` fails if a language is missing a
text the page or the API uses. Names, reasons and notes people typed are shown as typed.

## Install

Paste this on **Admin → Add-ons** (Sovrel v0.7.1 or newer). [Step by step](../README.md#install-one)

```
https://github.com/Thrainkrilleve/Sovrel/tree/main/addons/fleet-rewards
```

## Build it yourself

With the [author kit](../../crates/addon-kit) (`cargo install --path crates/addon-kit` from the
Sovrel repository) and `rustup target add wasm32-wasip2`:

```
sovrel-addon pack --key ../fleet-rewards.key
```

Then upload `fleet-rewards-0.1.0.sovrel-addon` on Admin → Add-ons.

`cargo test` runs the logic natively against an in-memory Sovrel (`src/fake.rs`): earning,
holds, backfill, corrections, the job's time limit, orders, stock, transfers, rights and
freezing.
