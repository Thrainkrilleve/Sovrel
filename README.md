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

![The Sovrel sign-in page](docs/screenshots/sign-in.png)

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

## Compared with Alliance Auth and SeAT

[Alliance Auth](https://gitlab.com/allianceauth/allianceauth), [SeAT](https://github.com/eveseat/seat) and Sovrel are all self-hosted tools for EVE Online corporations and alliances. They do different jobs.

| | Sovrel | Alliance Auth | SeAT |
|---|---|---|---|
| Stack | A Rust server and a React web UI, with PostgreSQL | Python and Django | PHP and Laravel |
| How you run it | Docker Compose with a signed image, or straight on Linux or Windows (preview) | A Python application on a Linux server | Docker Compose |

Sovrel is one program for sign-in, who can do what, member pages, and operations (structures, timers, fleets, doctrines, ship replacement and buyback). Alliance Auth handles sign-in and groups, connects Discord, Mumble and more, ships its own fleet, SRP, timer and recruitment apps, and has many community apps. SeAT reads corporation and alliance data from ESI.

## Not yet

- Mumble registration or Mumble groups
- Importing a SeAT database
- Hosting more than one coalition on a single install. Each runs its own, and they can [share tools](https://docs.thrainkrill.space/wiki/Organisation/#one-sovrel-per-alliance-or-coalition)

## Documentation

Everything is on the [documentation site](https://docs.thrainkrill.space/).

| I want to… | Read |
|---|---|
| See what pilots, leaders and admins can do | [Using Sovrel](https://docs.thrainkrill.space/wiki/Using-Sovrel/) |
| Install it | [Installation](https://docs.thrainkrill.space/wiki/Installation/), or without Docker on [Linux](https://docs.thrainkrill.space/wiki/Linux/) or [Windows](https://docs.thrainkrill.space/wiki/Windows/) (preview) |
| Move from Alliance Auth | [Moving from Alliance Auth](https://docs.thrainkrill.space/wiki/Alliance-Auth/) |
| Run, upgrade or back it up | [Operations](https://docs.thrainkrill.space/wiki/Operations/) |
| Connect another app | [Connecting apps](https://docs.thrainkrill.space/wiki/Connecting-Apps/) |
| Write an add-on | [Writing add-ons](https://docs.thrainkrill.space/wiki/Writing-Add-ons/) |
| Get help | [Sovrel Discord](https://discord.gg/SpJGhxCha2) |
| Build from source | [Development](docs/wiki/Development.md) |

The public build ships with no Background Checks rules enabled, so reports stay empty until an admin adds some. Build rules, or add the optional starter pack, under Admin → Background Checks → Rules. The starter pack stays off until you enable it. Packs import and export as JSON. See [Configuration](docs/wiki/Configuration.md#background-check-thresholds).

## Quick start

A look on your own computer. A server for real pilots follows the
[Installation guide](https://docs.thrainkrill.space/wiki/Installation/): checking the signed image, HTTPS, and making yourself superadmin.

You need Docker Compose v2.24 or newer, and an [EVE application](https://developers.eveonline.com/) whose callback URL is `http://localhost:8080/sso/callback`.

```bash
git clone https://github.com/Thrainkrilleve/Sovrel.git
cd Sovrel
cp .env.example .env
```

In `.env`, set `POSTGRES_PASSWORD` and `POSTGRES_APP_PASSWORD` to two different passwords, letters and digits only. Set `EVE_CLIENT_ID` and `EVE_CLIENT_SECRET`. Leave `PUBLIC_URL=http://localhost:8080`. Generate the vault key and paste it as `VAULT_MASTER_KEYS`:

```bash
python3 -c "import secrets;print('1:'+secrets.token_hex(32))"
```

Put that value in a password manager. The nightly backup writes nothing until it has an age public recipient. Compose builds the backup image on this machine (it is not the signed Sovrel image). Generate a key, then put only the public recipient in `.env`:

```bash
docker compose build backup
mkdir -p backup-identity
docker compose run --rm --no-deps \
  -v "$PWD/backup-identity:/out" \
  --entrypoint age-keygen backup -o /out/key.txt
```

`backup-identity/key.txt` holds the secret key (`AGE-SECRET-KEY-PQ-1…`). Put that file in the password manager. It is not `VAULT_MASTER_KEYS`, and the running backup service must not have it. The line `# public key: age1pq1…` is the recipient. Paste the whole value after `# public key: ` into `.env`:

```ini
BACKUP_AGE_RECIPIENT=age1pq1...
```

Delete `backup-identity/` after the secret is in the password manager. Then start Sovrel:

```bash
docker compose up -d
```

Open <http://localhost:8080> and sign in with EVE. The first start also writes `backups/sovrel-….dump.age`. Windows, the signed image, and HTTPS are in the [Installation guide](https://docs.thrainkrill.space/wiki/Installation/). `docker-compose.yml` runs `ghcr.io/thrainkrilleve/sovrel:v0.6.8` unless `SOVREL_IMAGE` is set.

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

The web app links to the source, so people using a hosted copy can get it (AGPL section 13).
An operator points that link at their own repository with `SOURCE_URL`.

EVE Online and the EVE logo are registered trademarks of CCP hf. All rights reserved.
Material from EVE Online is used with limited permission and is not endorsed by CCP.
The full notice is in [NOTICE](NOTICE).
