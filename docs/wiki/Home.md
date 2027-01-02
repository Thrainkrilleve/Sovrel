# Running Sovrel

For the people who install and run Sovrel for an alliance or corporation. Pilots don't need
any of this; they just sign in with EVE Online.

## Start here

| I want to… | Read |
|---|---|
| Check whether my server can run Sovrel | [Requirements](Requirements.md) |
| Choose how to install Sovrel, or install it with Docker | [Installation](Installation.md) |
| Install it on Linux without Docker (preview) | [Linux without Docker](Linux.md) |
| Install it on Windows without Docker (preview) | [Windows without Docker](Windows.md) |
| Move an Alliance Auth install | [Moving from Alliance Auth](Alliance-Auth.md) |
| Look up a setting | [Configuration](Configuration.md) |
| Upgrade, back up, rotate keys, read logs | [Operations](Operations.md) |
| Fix something that's broken | [Troubleshooting](Troubleshooting.md) |
| Ask for help on Discord or GitHub | [Getting Help](Getting-Help.md) |
| See what pilots, leaders and admins do | [Using Sovrel](Using-Sovrel.md) |
| Respond to a leak or a stolen login | [Incident runbook](../security/incident-runbook.md) |
| See how the pieces fit together | [Architecture](Architecture.md) |
| Build Sovrel or work on its code | [Development](Development.md) |
| Connect another app (sign-in, read API, ESI) | [Connecting apps](Connecting-Apps.md) |
| Write an add-on | [Writing add-ons](Writing-Add-ons.md) |
| See what the optional usage report sends | [Telemetry](Telemetry.md) |

## What Sovrel is, in one paragraph

Sovrel is one server program (`core-api`) plus a PostgreSQL database. Docker Compose runs them
together, or they run as services of Linux or Windows itself. Pilots sign in through EVE Online's SSO. Sovrel stores their characters and encrypted
ESI tokens, works out what each account may access, and serves the web interface from the same
program, so there's no separate web server or worker process. Either way there is a daily backup
too, and optionally Caddy or a Cloudflare Tunnel connector for HTTPS. Sovrel talks to four
CCP services: EVE SSO, ESI, the static data export (SDE) and the image server. Discord and the
Cloudflare Tunnel are optional.

```text
 Pilots' browsers ──HTTPS──> [ Caddy / Cloudflare Tunnel / your proxy ] ──HTTP──> sovrel :8080 ──> postgres
                                                                                     │
                                            login.eveonline.com, esi.evetech.net, sde.evetech.net
```

## Which version

These pages describe the `main` branch, which can be ahead of the latest release. Anything that is
only on `main` is marked in the section itself. `<release>` in a command means a release's tag from
the [releases page](https://github.com/Thrainkrilleve/Sovrel/releases), such as `v0.7.0`. What each release changed is in the
[changelog](https://docs.thrainkrill.space/changelog/).

## Conventions on these pages

- Commands are shown for **Linux** (bash) and **Windows** (PowerShell) where they differ.
- Most commands are for an install with Docker. [Operations](Operations.md#without-docker) lists
  what to run without it.
- `<like-this>` means "replace with your value".
- Anything marked **Secret** must never be pasted into Discord, a ticket, or a screenshot.
