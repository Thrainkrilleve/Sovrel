<!-- SPDX-FileCopyrightText: 2026 Thrainkrilleve -->
<!-- SPDX-License-Identifier: AGPL-3.0-only -->

# Structure Fuel

A Sovrel add-on: every structure's fuel and timers on one page, and Discord alerts at the hours
you choose.

## Do you need it?

Sovrel itself already posts to each corporation's own Discord channel when fuel is down to 7, 3 and
1 days, and when a structure is attacked. This add-on is for a logistics team that looks after
several corporations: one list, one channel, and your own hours. With both on, you get both alerts.

## How it works

- **The page** lists structures, those that run out first at the top, with fuel left, state and
  timers. It shows the corporations you lead, or every one with the add-on's `view` permission.
- **Alerts** are off until a manager turns them on, on the page itself. They post once when the
  fuel left falls to each step (168, 72 and 24 hours unless changed), once when it runs out, and,
  if wanted, when a structure is reinforced or can be shot. Refuelling starts the steps again.
- **Everyone in the Discord channel sees the alerts**, whoever leads the corporation. Pick the
  corporations and the channel with that in mind.
- **Timing.** The add-on checks every 10 minutes, but Sovrel reads structures from EVE about once
  an hour. Don't rely on it for a timer that ends within the hour.
- **A post that fails** is tried again at the next check, and the page shows the reason.

A corporation shows up once it has connected on Sovrel's **Structures** page. Holding corporations
are left out.

| Permission | Lets you |
|---|---|
| `addon.structure-fuel.view` | see every corporation's structures here |
| `addon.structure-fuel.manage` | change the alerts and send a test. It doesn't show any structures |

## What it asks for

Reading structures and pages, posting to one Discord channel, and 10 MB of storage. It has no
network access and can't change anything in EVE.

## Install

Paste this on **Admin → Add-ons** (Sovrel v0.7.1 or newer). [Step by step](../README.md#install-one)

```
https://github.com/Thrainkrilleve/Sovrel/tree/main/addons/structure-fuel
```

## Build it yourself

With the [author kit](../../crates/addon-kit) (`cargo install --path crates/addon-kit` from the
Sovrel repository) and `rustup target add wasm32-wasip2`:

```
sovrel-addon pack --key ../structure-fuel.key
```

Then upload the `.sovrel-addon` file on **Admin → Add-ons**. `cargo test` runs the logic against
an in-memory Sovrel. Needs Sovrel 0.7.0 or newer.
