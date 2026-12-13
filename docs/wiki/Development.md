# Development

For people working on Sovrel itself. Building from source here is for development only: to
install and run Sovrel, use Docker Compose as in [Installation](Installation.md).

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
migrations/       SQLx migrations, applied automatically at startup
web/              React 19 + Vite + Tailwind 4 (built into core-api)
examples/addons/  Example add-ons (hello, zkill-feed)
integrations/     The Alliance Auth exporter (MIT)
docs/             The docs site (wiki/), plus the roadmap, design notes, decisions and threat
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

Passkeys use `webauthn-rs`, which links OpenSSL. On Debian or Ubuntu install `pkg-config` and
`libssl-dev`. On Windows install OpenSSL for Windows (the full Win64 package, not "Light"), then
point the build at it and put its DLLs on `PATH` for tests:

```powershell
$env:OPENSSL_DIR = "C:\Program Files\OpenSSL-Win64"
$env:PATH = "C:\Program Files\OpenSSL-Win64;C:\Program Files\OpenSSL-Win64\bin;$env:PATH"
```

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
of skipping. Point it at a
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

    Sovrel refuses to start without `DATABASE_MIGRATE_URL` unless `SOVREL_DEV_SINGLE_ROLE=true`
    says one role may both migrate and serve. Use that only on a development database.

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
- **Player structures:** `GET /universe/structures/{id}/` with that character's token. The
  sign-in asks for `esi-universe.read_structures.v1` together with Skills & clones. A name is
  cached for 7 days. A 403 (the character cannot dock) is cached for that character for a day
  and shown as the solar system name plus "structure" when the system is known. If the token
  does not have the scope, the page asks the pilot to grant it and does not call ESI.
- **For the web app:** signed-in clients can call `GET /api/v1/universe/names?ids=…` and
  `GET /api/v1/universe/types?ids=…`, up to 1000 IDs at a time.

## Background-check checks

The public build's Reporter checks return no findings (`crates/core-api/src/reporter/checks.rs`).
Lists, reports, alerts and the blacklist still run. To compile your own checks, point
`SOVREL_REPORTER_CHECKS` at a Rust file that is **not** in this repository and rebuild:

```bash
SOVREL_REPORTER_CHECKS=/path/outside/this/repo/reporter_checks.rs cargo build -p core-api
```

The file is included inside the `checks` module. It must define `private_checks`, returning
a `CheckProvider`. It can use `Ctx`, `Finding`, `Checkpoint`, `CheckFuture` and the helpers
in that file. Read windows and amounts with `Config::threshold` (a value saved on Admin →
Background Checks, then an environment variable, then a JSON file, then the starting value).
A finding needs a stable `dedup_key` and a matching
`reporter_patterns` row to show up on a report. This is trusted server code, compiled into
the binary, not a sandboxed add-on.

Checks that need numbers of their own declare them in `CheckProvider::thresholds` as
`(key, default, description)`. Those keys are listed on Admin → Background Checks and can be
set there like the public ones. `REPORTER_THRESHOLDS_FILE` or `REPORTER_THRESHOLD_<KEY>` can
set them too, and their defaults stay in your file. To build the Docker image with your
checks, copy the file into `crates/core-api/private/` (ignored by git) and pass the build argument
`SOVREL_REPORTER_CHECKS=/src/crates/core-api/private/reporter_checks.rs`.

```rust
struct PrivateChecks;

impl CheckProvider for PrivateChecks {
    fn character_checks<'a>(
        &'a self,
        _ctx: &'a mut Ctx<'_>,
        _cp: &'a Checkpoint,
    ) -> CheckFuture<'a> {
        Box::pin(async { Ok(Vec::new()) })
    }

    fn account_checks<'a>(&'a self, _ctx: &'a mut Ctx<'_>) -> CheckFuture<'a> {
        Box::pin(async { Ok(Vec::new()) })
    }
}

fn private_checks() -> Box<dyn CheckProvider> {
    Box::new(PrivateChecks)
}
```

Leave the variable unset for the public build. Set the threshold numbers on Admin → Background
Checks: [Configuration](Configuration.md#background-check-thresholds).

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
