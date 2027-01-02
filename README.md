# Sovrel

[![CI](https://img.shields.io/github/actions/workflow/status/Thrainkrilleve/Sovrel/ci.yml?branch=main&label=CI&logo=github)](https://github.com/Thrainkrilleve/Sovrel/actions/workflows/ci.yml)
[![Images](https://img.shields.io/github/actions/workflow/status/Thrainkrilleve/Sovrel/release.yml?label=images&logo=github)](https://github.com/Thrainkrilleve/Sovrel/actions/workflows/release.yml)
[![Release](https://img.shields.io/github/v/release/Thrainkrilleve/Sovrel?label=release&color=0a7bbb)](https://github.com/Thrainkrilleve/Sovrel/releases/latest)
[![Docs](https://img.shields.io/github/actions/workflow/status/Thrainkrilleve/Sovrel/docs.yml?branch=main&label=docs&logo=cloudflarepages&logoColor=white)](https://docs.thrainkrill.space/)
[![License](https://img.shields.io/github/license/Thrainkrilleve/Sovrel?color=green)](LICENSE)
[![OpenSSF Best Practices](https://www.bestpractices.dev/projects/17597/badge)](https://www.bestpractices.dev/projects/17597)
[![Discord](https://img.shields.io/badge/discord-join-5865F2?logo=discord&logoColor=white)](https://discord.gg/SpJGhxCha2)
[![Translation status](https://weblate.thrainkrill.space/widget/sovrel/svg-badge.svg?capitalize=1)](https://weblate.thrainkrill.space/engage/sovrel/)

**One place to run your EVE Online corporation, alliance or coalition.**

**Status:** beta, maintained by one person. It is free software you run yourself, and it is still changing. See [Governance](GOVERNANCE.md).

Pilots sign in with their EVE account, link their alts and choose what they share. Leaders see
who's in their corp, who isn't set up properly and what their members can fly. Admins decide
who gets in and what each person can do, and the Discord roles follow along by themselves.

![An alliance's home page in Sovrel, with news and a welcome post](docs/screenshots/home-page.png)

## What it does

- **Sign-in and access:** EVE sign-in, alts, States and groups, Discord roles and nicknames,
  and access that follows pilots when they leave.
- **Leadership:** member lists and compliance, the account overview, background checks,
  recruitment and corporation wallets.
- **Operations:** structures, timer board, fleets and PAPs, doctrines with a fit simulator, SRP
  and buyback.
- **Your other tools:** let them sign in with Sovrel, read what pilots share and borrow EVE
  access. Or install add-ons that run walled off inside Sovrel.
- **Moving from Alliance Auth:** import its accounts, characters, States, groups and Discord
  links, plus blacklist, fleets and PAPs, fittings, SRP and buyback settings.

## What it looks like

| Who's set up, and who isn't | One pilot, all their characters |
|---|---|
| [![The member list, with each pilot's corporation, skill points and what needs attention](docs/screenshots/members.png)](docs/screenshots/members.png) | [![A pilot's overview, with skill points, wallet, assets and location for each character](docs/screenshots/account-overview.png)](docs/screenshots/account-overview.png) |
| **Groups pilots can join** | **Corporation wallets** |
| [![Groups and SIGs a pilot can join or ask to join](docs/screenshots/groups.png)](docs/screenshots/groups.png) | [![Corporation wallet balances and where the ISK went](docs/screenshots/corp-wallets.png)](docs/screenshots/corp-wallets.png) |

The pilots, corporations and numbers in these pictures are made up. More are in
[Using Sovrel](https://docs.thrainkrill.space/wiki/Using-Sovrel/).

## Compared with Alliance Auth and SeAT

[Alliance Auth](https://gitlab.com/allianceauth/allianceauth), [SeAT](https://github.com/eveseat/seat) and Sovrel are all self-hosted tools for EVE Online corporations and alliances. They do different jobs.

| | Sovrel | Alliance Auth | SeAT |
|---|---|---|---|
| Stack | A Rust server and a React web UI, with PostgreSQL | Python and Django | PHP and Laravel |
| How you run it | Docker Compose with a signed image, or straight on Debian, Ubuntu or Windows Server (preview) | A Python application on a Linux server | Docker Compose |

Sovrel is one program for sign-in, who can do what, member pages, and operations (structures, timers, fleets, doctrines, ship replacement and buyback). Alliance Auth handles sign-in and groups, connects Discord, Mumble and more, ships its own fleet, SRP, timer and recruitment apps, and has many community apps. SeAT reads corporation and alliance data from ESI.

## Not yet

- Mumble registration or Mumble groups
- Importing a SeAT database
- Hosting more than one coalition on a single install. Each runs its own, and they can [share tools](https://docs.thrainkrill.space/wiki/Organisation/#one-sovrel-per-alliance-or-coalition)

## Install it

You need an [EVE application](https://developers.eveonline.com/) (free) and a computer with
Docker. One line starts the installer:

```bash
mkdir sovrel && cd sovrel
docker run --rm -it --pull always -p 127.0.0.1:9000:9000 -v "${PWD}:/work" -v /var/run/docker.sock:/var/run/docker.sock ghcr.io/thrainkrilleve/sovrel-installer:latest
```

It asks a few questions, makes the keys and passwords, and starts Sovrel. To only try it on your
own computer, give `http://localhost:8080` as the address. The
[Installation guide](https://docs.thrainkrill.space/wiki/Installation/) goes through every step.

Don't want Docker? Sovrel also runs straight on
[Debian and Ubuntu](https://docs.thrainkrill.space/wiki/Linux/) or on
[Windows Server 2022 and 2025](https://docs.thrainkrill.space/wiki/Windows/). Both are new in v0.7.0
and still a preview. [What we have tested](https://docs.thrainkrill.space/wiki/Requirements/#what-we-have-tested)
lists every system, and what hasn't been tried yet.

## Documentation

Everything is on the [documentation site](https://docs.thrainkrill.space/), in English, German,
Russian and Chinese.

| I want to… | Read |
|---|---|
| See what pilots, leaders and admins can do | [Using Sovrel](https://docs.thrainkrill.space/wiki/Using-Sovrel/) |
| Check what my server needs | [Requirements](https://docs.thrainkrill.space/wiki/Requirements/) |
| Move from Alliance Auth | [Moving from Alliance Auth](https://docs.thrainkrill.space/wiki/Alliance-Auth/) |
| Update it or back it up | [Operations](https://docs.thrainkrill.space/wiki/Operations/) |
| Connect another app | [Connecting apps](https://docs.thrainkrill.space/wiki/Connecting-Apps/) |
| Install an add-on | [Sovrel's own add-ons, and how to add one](addons/README.md) |
| Write an add-on | [Writing add-ons](https://docs.thrainkrill.space/wiki/Writing-Add-ons/) |
| Build it from source | [Development](https://docs.thrainkrill.space/wiki/Development/) |
| Get help | [Sovrel Discord](https://discord.gg/SpJGhxCha2) |

## Contributing

[Contributing](CONTRIBUTING.md), [security policy](SECURITY.md),
[governance](GOVERNANCE.md) and the
[changelog](CHANGELOG.md). Translations are done on
[Weblate](https://weblate.thrainkrill.space/engage/sovrel/).

## License

Sovrel is free software under the GNU Affero General Public License version 3 only.
See [LICENSE](LICENSE). Copyright (C) 2026 Thrainkrilleve.
The Alliance Auth exporter in [integrations/allianceauth](integrations/allianceauth) is MIT
instead, because it runs inside Alliance Auth.

If you change Sovrel and run it for others, the AGPL asks you to offer them your source. The web
app links to it; set that link with `SOURCE_URL`.

EVE Online and the EVE logo are registered trademarks of CCP hf. All rights reserved.
Material from EVE Online is used with limited permission and is not endorsed by CCP.
The full notice is in [NOTICE](NOTICE).
