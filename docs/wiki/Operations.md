# Operations

Day-to-day running of a Sovrel install. A healthy install is a signed release, PostgreSQL, a nightly encrypted backup, and Admin → IT with no warnings. Upgrades, key changes and restores are commands on the server. The web page reads; it does not apply them.

Each heading below says what that part is for. The steps are on the linked page. The headings stay, so older links still open. `<release>` in an upgrade command is the tag on the [releases page](https://github.com/Thrainkrilleve/Sovrel/releases). These pages describe `main`; a note marks anything that is not in the latest release yet.

## Without Docker

Many pages here show Docker commands. On an install without Docker, use these instead. On Windows,
run them in PowerShell opened as administrator. The files are in `/etc/sovrel/` on Linux and in
`C:\ProgramData\Sovrel\` on Windows.

| With Docker | On Linux | On Windows |
|---|---|---|
| Change a setting in `.env`, then `docker compose up -d` | Change it in `sovrel.env`, then `sudo systemctl restart sovrel` | Change it in `sovrel.env`, then `Restart-Service Sovrel` |
| Change a secret in `.env`, such as the vault key | Change its file in `credentials/`, then restart the same way | Change its file in `credentials\sovrel\`, then restart the same way |
| `BACKUP_S3_*` and `OPS_DISCORD_WEBHOOK` in `.env` | In `backup.env` | In `backup.env`, then `Restart-Service SovrelBackup` |
| `docker compose exec sovrel core-api …` | `sudo sovrel …` | `sovrel …` |
| `docker compose ps` | `sudo sovrel status` | `sovrel status` |
| `docker compose logs sovrel` | `sudo sovrel logs` | `sovrel logs` |
| `docker compose logs backup` or `cloudflared` | `sudo sovrel logs --backup` or `--tunnel` | `sovrel logs --backup` or `--tunnel` |
| `docker compose exec backup backup.sh now` | `sudo sovrel backup` | `sovrel backup` |
| `docker compose restart cloudflared` | `sudo systemctl restart sovrel-cloudflared` | `Restart-Service SovrelTunnel` |
| The installer's `update`, `rollback`, `restore` and `doctor` | `sudo sovrel update` and so on | `sovrel update` and so on |

Change the public address, HTTPS, the port or the EVE application with `sovrel setup` instead of in
a file, so everything that depends on them follows: [Linux](Linux.md#changing-a-setting),
[Windows](Windows.md#changing-a-setting).

## Upgrading

Move to a new release. The update checks the signatures and backs up first, and puts the old release back if the new one doesn't start. You can also undo an update, or let updates run by themselves. [Upgrading](Upgrading.md#upgrading).

## Backups

The database is dumped every night, encrypted to your age recipient, and kept on the server. Copy it somewhere else. The secret key stays in a password manager. [Backups](Backups.md#what-a-backup-is).

## Rotating the vault key

The vault key encrypts ESI tokens. Rotating it re-encrypts them. Losing it means every pilot signs in again. [Rotating the vault key](Keys.md#rotating-the-vault-key).

## Rotating the EVE secret

The EVE application's secret key. If it leaks, regenerate it on developers.eveonline.com and update `.env`. [Rotating the EVE secret](Keys.md#rotating-the-eve-secret).

## Logs

Where each service's log is, and how to read it. Turn debug logging on for a support request, then turn it off. [Logs](Server-Health.md#logs).

## Health checks

`GET /api/v1/health` is for an uptime monitor. It says whether the database answers, and nothing else. [Health checks](Server-Health.md#health-checks).

### The IT page

Admin → IT shows backups, jobs, the build and the proxy. It reads. Restores and upgrades stay commands on the server. [The IT page](Server-Health.md#the-it-page).

## Background behaviour

What Sovrel does on its own: static data, tokens, corporations, Discord and character data, and how often. [Background behaviour](Background.md#background-behaviour).

## Sign-in rate limit

Sign-in is limited per address. Behind a proxy this only works per pilot if trusted proxies are set. [Sign-in rate limit](Background.md#sign-in-rate-limit).

## Consent and pilot data

What sign-in asks for, how a pilot shares a category, and what is deleted or kept when they turn one off. [Consent and pilot data](Background.md#consent-and-pilot-data).

## Organisation (coalition, alliances, corporations)

The coalition, its alliances and corporations, what Sovrel asks pilots for, and which modules are on. [Organisation (coalition, alliances, corporations)](Organisation.md#organisation-coalition-alliances-corporations).

### Account overview

One page for a pilot's characters, skills, wallet, assets and the rest of what they share. [Account overview](Organisation.md#account-overview).

### Character pages

The same character, as the pilot sees it and as a leader's background-check view. [Character pages](Organisation.md#character-pages).

### Members and compliance

Who is registered, who needs attention, and a CSV export. [Members and compliance](Organisation.md#members-and-compliance).

### Ascended

See [Ascended](Organisation.md#ascended).

### Background checks, reports and HR

Reports for leaders and HR. The public build ships with no rules enabled, so reports stay empty until an admin builds rules or adds the optional starter pack under Admin → Background Checks → Rules. The starter pack stays off until you enable it. Packs import and export as JSON. [Background checks, reports and HR](Organisation.md#background-checks-reports-and-hr).

### Recruitment and applications

Corporations that are recruiting, and the applications pilots send. [Recruitment and applications](Organisation.md#recruitment-and-applications).

### Corporation wallets

Corporation wallet divisions, connected by a director or accountant. [Corporation wallets](Organisation.md#corporation-wallets).

### Structures

Structures a corporation has connected, and their state. [Structures](Organisation.md#structures).

### Timer board

Upcoming structure timers. [Timer board](Organisation.md#timer-board).

### Fleets and PAPs

Fleets, and which characters were on them. [Fleets and PAPs](Organisation.md#fleets-and-paps).

### Doctrines and fittings

Doctrine fits, what each character can fly, and saving a fit to the game. [Doctrines and fittings](Organisation.md#doctrines-and-fittings).

### Ship replacement (SRP)

Claims for ships lost on a fleet. [Ship replacement (SRP)](Organisation.md#ship-replacement-srp).

### Buyback

Quotes for pilots selling items to the corporation. [Buyback](Organisation.md#buyback).

### Holding corporations

Corporations that hold things for the alliance rather than taking members. [Holding corporations](Organisation.md#holding-corporations).

### Home pages

The page pilots see for their corporation, alliance or coalition. [Home pages](Organisation.md#home-pages).

## Importing from Alliance Auth

Bring accounts, characters, States, groups and Discord links across from Alliance Auth. [Importing from Alliance Auth](Alliance-Auth.md).

## Guests

People who can sign in and are not members. [Guests](Access-Control.md#guests).

## Smart groups

Groups pilots join and leave when they match a rule. [Smart groups](Access-Control.md#smart-groups).

## OIDC clients (Sign in with Sovrel)

Other tools sign in with Sovrel. [OIDC clients (Sign in with Sovrel)](Access-Control.md#oidc-clients-sign-in-with-sovrel).

## Add-ons

Programs that run inside Sovrel, walled off from the rest. [Add-ons](Add-ons.md#add-ons).

### Installing

Install a signed add-on package from Admin → Add-ons. [Installing](Add-ons.md#installing).

### Running

What an installed add-on can do, and how to pause it. [Running](Add-ons.md#running).

### Writing one

Build your own add-on. [Writing one](Add-ons.md#writing-one).

## Access control

States, groups, permissions and Discord roles. [Access control](Access-Control.md#access-control).

## Users

Accounts, who is a superadmin, and removing someone. [Users](Access-Control.md#users).

## Audit log

The record of admin actions. It is not edited. [Audit log](Access-Control.md#audit-log).

## Admin MFA (passkeys and authenticator app)

A second step for admin actions: a passkey or an authenticator app. [Admin MFA (passkeys and authenticator app)](Admin-MFA.md#admin-mfa-passkeys-and-authenticator-app).

## Local admin account

A password account on the server for when EVE sign-in is down. [Local admin account](Local-Admin.md#local-admin-account).

## Tunnel

Create the Cloudflare Tunnel from Admin → Tunnel. [Tunnel](Tunnel.md#tunnel).

## Emergency revoke

Lock sign-in and revoke ESI grants. [Emergency revoke](Emergency.md#emergency-revoke).
