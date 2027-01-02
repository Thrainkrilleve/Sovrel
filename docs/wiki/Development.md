# Development

For people working on Sovrel itself. Building from source here is for development only: to
install and run Sovrel, see [Installation](Installation.md).

## Layout

```
crates/
  core-api/       Axum server: SSO, sessions, state engine, vault, admin and leader APIs,
                  account overview, Discord, Cloudflare tunnel setup (Admin → Tunnel),
                  add-on host, embedded web app
  esi-engine/     ESI client (ETag cache, rate limits, error budget), job queue, SDE importer,
                  name resolution
  shared-models/  Shared SQLx / serde types
  addon-kit/      The sovrel-addon kit: templates, build, pack, sign, dev
  installer/      The installer (the sovrel-installer image): setup, update, backups, doctor
  setup/          The setup questions and generated secrets, shared by both kinds of install
  backup/         Encrypted backups and restores: the backup image's program, and `sovrel backup`
  winsvc/         Sovrel's Windows services
  release-verify/ Checks that a file was signed by the release workflow (Sigstore, offline)
migrations/       SQLx migrations, applied by `core-api migrate`
web/              React 19 + Vite + Tailwind 4 (built into core-api)
addons/           Add-ons that come with Sovrel: R3V-Coin, Fleet Activity, Structure Fuel
examples/addons/  Example add-ons (starter, hello, zkill-feed)
integrations/     The Alliance Auth exporter (MIT)
docs/             The docs site (wiki/), plus design notes, decisions and threat
                  model, which are kept on GitHub and not published on the site
```

## Build

Linux:

```bash
(cd web && npm install && npm run build)   # first: core-api embeds web/dist
cargo build --release -p core-api
```

Windows:

```powershell
cd web; npm install; npm run build; cd ..   # first: core-api embeds web/dist
cargo build --release -p core-api
```

No system libraries are needed: TLS and the passkey crypto are pure Rust (rustls,
RustCrypto), so there is no OpenSSL to install on Linux or Windows. A C compiler is enough
(`build-essential` on Debian or Ubuntu; the Visual Studio Build Tools on Windows).

The release binary serves the web app itself. It reads its settings from the environment, or
from a `.env` file in the folder it starts in (or any parent folder).

## A local image

To try a change the way operators run Sovrel, build the image and point Compose at it:

```bash
docker build -t sovrel:dev .
```

Then set `SOVREL_IMAGE=sovrel:dev` in `.env` and run `docker compose up -d`. Releases never do
this: `.github/workflows/release.yml` builds, signs and publishes the image from a `v*` tag.

## Tests

```text
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Tests that need PostgreSQL are skipped unless `DATABASE_URL` is set. The MFA database
tests are the exception in CI: when `CI=true` they fail if `DATABASE_URL` is unset, instead
of skipping. So is the route scan's test of other pilots' data. Point it at a
**disposable** database: the tests apply migrations themselves and the queue test clears
`background_jobs`. `SDE_LIVE=1` also runs a live import of CCP's current SDE.

Linux. The URL is user `sovrel_owner`, password `devpass`, host `127.0.0.1`, port `55432`,
database `sovrel`. `at` holds `@` so the line is not rewritten as an email address:

```bash
docker run -d --name sovrel-pg -e POSTGRES_USER=sovrel_owner -e POSTGRES_PASSWORD=devpass -e POSTGRES_DB=sovrel -p 127.0.0.1:55432:5432 postgres:18-alpine
at='@'
export DATABASE_URL="postgres://sovrel_owner:devpass${at}127.0.0.1:55432/sovrel"
cargo test --workspace
```

Windows:

```powershell
docker run -d --name sovrel-pg -e POSTGRES_USER=sovrel_owner -e POSTGRES_PASSWORD=devpass -e POSTGRES_DB=sovrel -p 127.0.0.1:55432:5432 postgres:18-alpine
$at = '@'
$env:DATABASE_URL = "postgres://sovrel_owner:devpass$($at)127.0.0.1:55432/sovrel"
cargo test --workspace
```

### Permissions on routes

`crates/core-api/src/routes/scan.rs` reads every `.route(` in the source and calls it as a member
who holds no permission. Each route must be one of these, or `cargo test` fails:

- behind `rbac::require_perm` (or `require_superadmin`) on its router, which answers 403 before the
  handler runs. A 403 from the handler doesn't count.
- in `PUBLIC_ROUTES` (no session needed), `MEMBER_SELF_ROUTES` (a member's own things) or
  `OWNED_ROUTES` (someone's things, checked in the handler) in `routes.rs`, with the reason. For
  `OWNED_ROUTES` the scan also asks for another pilot's real data, and the answer must be 403 or 404
  with nothing changed.

## Running locally

- **Server:** `cargo run -p core-api` with a `.env` in the repository folder. It listens on
  `:8080`. A minimal one, using the test database above and an EVE application whose callback
  is `http://localhost:8080/sso/callback`:

    ```ini
    DATABASE_URL=postgres://sovrel_owner:devpass@127.0.0.1:55432/sovrel
    SOVREL_DEV_SINGLE_ROLE=true
    VAULT_MASTER_KEYS=1:<64 hex characters, from: openssl rand -hex 32>
    EVE_CLIENT_ID=<your EVE application's client id>
    EVE_CLIENT_SECRET=<its secret key>
    PUBLIC_URL=http://localhost:8080
    ```

    With `SOVREL_DEV_SINGLE_ROLE=true`, one role may both migrate and serve, and Sovrel migrates
    at start. Use that only on a development database. Otherwise run the migrations first
    (`cargo run -p core-api -- migrate` with `DATABASE_MIGRATE_URL` set); Sovrel refuses to
    start on a schema that doesn't match its build and says which way it's off.

- **Web app with hot reload:** run `npm run dev` in `web/` (port 5173). It proxies `/api`,
  `/sso`, `/discord`, `/.well-known` and the OIDC endpoints (`/oauth/authorize`, `/token`,
  `/revoke`, `/jwks`, `/userinfo`, `/end_session`) to `:8080`. `/oauth/consent` and
  `/oauth/logout` are web app pages, so Vite serves them.
  - Set `PUBLIC_URL=http://localhost:5173` while you do this.
  - Otherwise the SSO callback lands on 8080, and the same-origin check rejects changes made
    from 5173.
- Browse to `localhost`, not `127.0.0.1`: browsers treat them as different sites.

## EVE names

IDs are turned into names on the server.

- **From CCP's SDE:** types, groups, categories, systems, constellations, regions and factions.
  It is imported at startup and re-checked every 6 hours. A fresh install shows raw IDs until
  the first import finishes, which takes about 10 seconds.
- **From ESI `/universe/names`:** characters, corporations, alliances. These are cached in
  `eve_entity_names` for 7 days.
- **Stations:** `GET /universe/stations/{id}/` (public). Cached the same way.
- **Player structures:** a name already stored by the corporation structures sweep is used
  first. Otherwise `GET /universe/structures/{id}/`. The first sign-in does not ask for
  `esi-universe.read_structures.v1` (it asks only for identity). The scope is requested when
  a pilot grants Skills & clones, Location & ship, Assets, Contracts, Market orders, or Find
  stations and structures. It is not required for that category to count as granted, so an
  older token still opens the page. Names appear after the pilot signs in once more with that
  character, so CCP adds the scope. Sovrel tries the character who owns the asset first, then
  up to three other members of this install who granted the scope and might be allowed to
  dock. A name is cached for 7 days and reused for everyone. A 403 (that character cannot
  dock) is cached for that character for a day and is not asked again until then. When nobody
  can name it, the page shows "Unknown structure in &lt;system&gt;" when the system is known,
  with the structure ID in a tooltip.
- **For the web app:** signed-in clients can call `GET /api/v1/universe/names?ids=…` and
  `GET /api/v1/universe/types?ids=…`, up to 1000 IDs at a time.

## Background-check checks

The public build ships with no rules enabled, so reports stay empty until an admin adds some.
Build rules, or add the optional starter pack, under Admin → Background Checks → Rules. The
starter pack stays off until you enable it. Packs import and export as JSON. Reporter is the
internal name of this code (`crates/core-api/src/reporter/checks.rs`).

A rule has a name, a description, a severity (low, medium or high), a scope (applicant, member
or both) and an enabled flag. It matches when its conditions match. Combine conditions with
AND or OR. You can group them once. Pick a condition type and fill in the fields. An amount
or a window can be a number, with its unit, or one of the thresholds on the same page.

The condition types are: an ISK transfer, mail, corporation hops, time in a listed corporation
or alliance, a contact standing, characters clustered in one outside corporation, membership
of a blacklisted or hostile group, a contract, asset value when asset rows exist, character
age when a birthday is stored, skill points when skills are stored, a watched contact, and a
killmail.

Save stores the rule. The enabled toggle turns it on. Test runs it against one character and
does not write a finding. Export downloads a versioned JSON pack. Import checks the whole
file first. An unknown condition type or a value out of range rejects the file, and nothing
from that file is saved.

The page can add a starter pack. The rules are generic, not written for one alliance, and they
stay off until you enable them.

Rules are stored as data in your database. They are not compiled into the binary, and you
never need to publish them. An export is a file you keep. Importing it on another install is
optional.

`SOVREL_REPORTER_CHECKS` is no longer compiled in. If that variable is still set, the build
prints a warning and Sovrel logs an error at startup, then continues. Remove it when you can.
Set the threshold numbers on the same page:
[Configuration](Configuration.md#background-check-thresholds).

A run reads data Sovrel has already stored. It does not call ESI, so it does not spend the
ESI error budget. The separate lookup of public corporation history still stops when that
budget is low. The API requires `reporter.manage`. Without a session it answers 401. Without
the permission it answers 403.

## Conventions

- **Pages:** new modules use the design tokens in `web/src/index.css` (`bg-surface`,
  `border-line`, `text-accent`…), never hex colours. Lists are paged at 50, and a page may
  never show sample data.
- **Server:** every change an admin or leader makes is written to `audit_logs`, and every write
  checks the request's origin.
- **Commits:** the docs change in the same commit as any setup or behaviour change.
- **CI:** what runs on every pull request, and how a private fork can use a self-hosted
  runner, is in
  [CI and branch protection](https://github.com/Thrainkrilleve/Sovrel/blob/main/docs/security/ci.md).
