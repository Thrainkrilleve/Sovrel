<!-- SPDX-FileCopyrightText: 2026 Thrainkrilleve -->
<!-- SPDX-License-Identifier: AGPL-3.0-only -->

# Fleet Activity

A Sovrel add-on: a leaderboard of who flies, by pilot and by corporation, with an optional
weekly summary on Discord.

## How it works

- **Boards.** Every corporation, alliance and coalition page has one. A page's board counts the
  fleets posted for it and for every page under it, and ranks that page's members.
- **Periods.** This month, last month, or the last 30 or 90 days, in EVE time.
- **Counting.** A fleet counts once for each pilot, however many of their characters were there.
  Pilots with as many fleets share a place. All three ways Sovrel records a PAP count: EVE
  tracking, the PAP link and adding by hand. Characters not registered in Sovrel don't count.
- **Corrections.** Every 15 minutes the add-on reads the last 31 days again, so a PAP added or
  removed in that time shows. Older days are final, and are forgotten after 100.
- **Weekly summary.** Off until a manager turns it on, on the page itself: which page, day and
  hour, and whether it names the 10 most active pilots. An admin picks the Discord channel on the
  add-on's card.

## Who sees what

| | Sees |
|---|---|
| A member of a page | the fleets, the corporations, and their own place |
| A leader of a page | also every pilot, as on Sovrel's own Fleets page |
| Everyone, if a manager allows it | every pilot on the boards of pages they belong to |

`addon.fleet-activity.manage` lets someone change those settings and post the summary. It doesn't
show them any pilots.

## What it asks for

Reading members, pages and fleets, posting to one Discord channel, and 100 MB of storage. It has
no network access. It keeps Sovrel account ids with the fleets they were in; names are read from
Sovrel each time and never stored.

## Install

Paste this on **Admin → Add-ons** (Sovrel v0.7.1 or newer). [Step by step](../README.md#install-one)

```
https://github.com/Thrainkrilleve/Sovrel/tree/main/addons/fleet-activity
```

## Build it yourself

With the [author kit](../../crates/addon-kit) (`cargo install --path crates/addon-kit` from the
Sovrel repository) and `rustup target add wasm32-wasip2`:

```
sovrel-addon pack --key ../fleet-activity.key
```

Then upload the `.sovrel-addon` file on **Admin → Add-ons**. `cargo test` runs the logic against
an in-memory Sovrel. Needs Sovrel 0.7.0 or newer.
