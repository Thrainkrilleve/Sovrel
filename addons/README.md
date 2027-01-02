<!-- SPDX-FileCopyrightText: 2026 Thrainkrilleve -->
<!-- SPDX-License-Identifier: AGPL-3.0-only -->

# Sovrel's own add-ons

Extra features you can add to your Sovrel. You don't need to build anything: copy a link, paste it
into Sovrel, and check what the add-on asks for before you install it.

## Install one

You need Sovrel **v0.7.1 or newer**, and the permission to manage add-ons (superadmins have it).

1. Copy the add-on's link from the list below.
2. In Sovrel, open **Admin → Add-ons**, paste the link and click **Read from link**. Nothing is
   installed yet.
3. Read what it asks for. The page should say **Signed by**
   `f694:6f4d:f27f:bdcd:5ada:b369:3434:7552`, the key for every add-on in this folder.
4. Click **Install** and confirm with your passkey.
5. Open **Access Control** and give its permissions to the States or groups that should use it.

To update one later, do the same again. Sovrel keeps its data and shows what changed.

### Structure Fuel

Every structure's fuel and timers on one page, and Discord alerts at the hours you choose.
[More about it](structure-fuel/README.md)

```
https://github.com/Thrainkrilleve/Sovrel/tree/main/addons/structure-fuel
```

### Fleet Activity

Who flies with your fleets: a leaderboard, and a weekly summary in Discord.
[More about it](fleet-activity/README.md)

```
https://github.com/Thrainkrilleve/Sovrel/tree/main/addons/fleet-activity
```

### R3V-Coin

Coins for flying in fleets, to spend in your own store. [More about it](fleet-rewards/README.md)

```
https://github.com/Thrainkrilleve/Sovrel/tree/main/addons/fleet-rewards
```

## If it doesn't work

| Sovrel says | What to do |
|---|---|
| "has no add-on package" | The project's latest release has no `.sovrel-addon` file. Sovrel's own releases have them from v0.7.1 |
| "That address is a web page" | Paste the add-on's GitHub link, or the address of its `.sovrel-addon` file |
| "This isn't an add-on package" | On v0.7.0, a link to a GitHub page doesn't work yet. Update Sovrel, or use the file below |
| It "is signed by a different key than the installed one" | Stop, unless the add-on's author told you they changed their key |
| "Couldn't find" or "Couldn't reach" `api.github.com` | Your server can't reach GitHub. Use the file below |

**With a file instead:** open the [latest release](https://github.com/Thrainkrilleve/Sovrel/releases/latest),
download the add-on's `.sovrel-addon` file under Assets, and use **Upload package** on
Admin → Add-ons.

## Add-ons by other people

The same box takes any add-on's GitHub link, if its latest release has a `.sovrel-addon` file.
Anyone can write one, and Sovrel doesn't check them for you: read what it asks for, and install
only what you trust.

Want to write your own? Start with
[Writing add-ons](https://docs.thrainkrill.space/wiki/Writing-Add-ons/).

## For maintainers

- Every Sovrel release packs each folder here with
  [`scripts/pack-addons.sh`](../scripts/pack-addons.sh) and signs it with the repository secret
  `ADDON_SIGNING_KEY`. The release stops if that key's fingerprint isn't the one above.
- A folder is named after its `slug`, so that pasting its link finds its package.
- Raise `version` in `addon.toml` with every change, or Sovrel tells admins it isn't newer.
