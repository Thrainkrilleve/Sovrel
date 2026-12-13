<!-- Übersetzung von Development.md (Entwurf, noch nicht von Muttersprachlern geprüft). Bei Änderungen an Development.md bitte hier nachziehen. -->

# Entwicklung

Für alle, die an Sovrel selbst arbeiten. Das Bauen aus dem Quellcode ist hier nur für die
Entwicklung gedacht: Zum Installieren und Betreiben von Sovrel nutze Docker Compose wie unter
[Installation](Installation.md).

## Aufbau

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

## Bauen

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

Passkeys nutzen `webauthn-rs`, das OpenSSL einbindet. Unter Debian oder Ubuntu installiere
`pkg-config` und `libssl-dev`. Unter Windows installiere OpenSSL für Windows (das volle
Win64-Paket, nicht „Light“), richte den Build darauf aus und lege seine DLLs für die Tests in den
`PATH`:

```powershell
$env:OPENSSL_DIR = "C:\Program Files\OpenSSL-Win64"
$env:PATH = "C:\Program Files\OpenSSL-Win64;C:\Program Files\OpenSSL-Win64\bin;$env:PATH"
```

Das Release-Binary liefert die Web-App selbst aus. Es liest seine Einstellungen aus der Umgebung
oder aus einer Datei `.env` im Ordner, in dem es startet (oder in einem übergeordneten Ordner).

## Ein lokales Image

Um eine Änderung so auszuprobieren, wie Betreiber Sovrel laufen lassen, baue das Image und lass
Compose darauf zeigen:

```bash
docker build -t sovrel:dev .
```

Setze dann `SOVREL_IMAGE=sovrel:dev` in `.env` und führe `docker compose up -d` aus. Releases
machen das nie: `.github/workflows/release.yml` baut, signiert und veröffentlicht das Image aus
einem `v*`-Tag.

## Tests

```powershell
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Tests, die PostgreSQL brauchen, werden übersprungen, solange `DATABASE_URL` nicht gesetzt ist.
Die MFA-Datenbanktests sind in CI die Ausnahme: bei `CI=true` schlagen sie fehl, wenn
`DATABASE_URL` nicht gesetzt ist, statt übersprungen zu werden. Lass sie auf eine
**Wegwerf**-Datenbank zeigen: Die Tests wenden die Migrationen selbst an, und
der Queue-Test leert `background_jobs`. `SDE_LIVE=1` führt zusätzlich einen Live-Import des
aktuellen SDE von CCP aus.

Linux:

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

## Lokal ausführen

- **Server:** `cargo run -p core-api` mit einer `.env` im Repository-Ordner. Er lauscht auf
  `:8080`. Eine minimale Datei, mit der Testdatenbank von oben und einer EVE-Anwendung, deren
  Callback `http://localhost:8080/sso/callback` ist:

    ```ini
    DATABASE_URL=postgres://sovrel_owner:devpass@127.0.0.1:55432/sovrel
    SOVREL_DEV_SINGLE_ROLE=true
    VAULT_MASTER_KEYS=1:<64 hex characters, from: openssl rand -hex 32>
    EVE_CLIENT_ID=<your EVE application's client id>
    EVE_CLIENT_SECRET=<its secret key>
    PUBLIC_URL=http://localhost:8080
    ```

    Sovrel startet ohne `DATABASE_MIGRATE_URL` nicht, außer `SOVREL_DEV_SINGLE_ROLE=true` sagt,
    dass eine Rolle sowohl migrieren als auch ausliefern darf. Nutze das nur auf einer
    Entwicklungsdatenbank.

- **Web-App mit Hot Reload:** führe `npm run dev` in `web/` aus (Port 5173). Es leitet `/api`,
  `/sso`, `/discord`, `/.well-known` und die OIDC-Endpunkte (`/oauth/authorize`, `/token`,
  `/revoke`, `/jwks`, `/userinfo`, `/end_session`) an `:8080` weiter. `/oauth/consent` und
  `/oauth/logout` sind Seiten der Web-App, also liefert Vite sie aus.
  - Setze dabei `PUBLIC_URL=http://localhost:5173`.
  - Sonst landet der SSO-Callback auf 8080, und die Same-Origin-Prüfung lehnt Änderungen ab,
    die von 5173 kommen.
- Öffne `localhost` im Browser, nicht `127.0.0.1`: Browser behandeln das als verschiedene Sites.

## EVE-Namen

IDs werden auf dem Server in Namen umgewandelt.

- **Aus dem SDE von CCP:** Typen, Gruppen, Kategorien, Systeme, Konstellationen, Regionen und
  Fraktionen. Er wird beim Start importiert und alle 6 Stunden erneut geprüft. Eine frische
  Installation zeigt rohe IDs, bis der erste Import fertig ist, was etwa 10 Sekunden dauert.
- **Aus ESI `/universe/names`:** Charaktere, Corporations, Allianzen. Sie werden 7 Tage lang in
  `eve_entity_names` zwischengespeichert.
- **Stationen:** `GET /universe/stations/{id}/` (öffentlich). Genauso zwischengespeichert.
- **Spielerstrukturen:** `GET /universe/structures/{id}/` mit dem Token dieses Charakters. Die
  Anmeldung fragt `esi-universe.read_structures.v1` zusammen mit Skills & Clones an. Ein Name
  wird 7 Tage zwischengespeichert. Ein 403 (der Charakter darf nicht andocken) wird für diesen
  Charakter einen Tag lang gespeichert und als Name des Sonnensystems plus „structure“ angezeigt,
  wenn das System bekannt ist. Hat das Token den Scope nicht, bittet die Seite den Piloten, ihn
  zu erteilen, und ruft ESI nicht auf.
- **Für die Web-App:** angemeldete Clients können `GET /api/v1/universe/names?ids=…` und
  `GET /api/v1/universe/types?ids=…` aufrufen, mit bis zu 1000 IDs auf einmal.

## Prüfungen der Hintergrundkontrolle

Die Reporter-Prüfungen des öffentlichen Builds liefern keine Befunde
(`crates/core-api/src/reporter/checks.rs`). Listen, Berichte, Alarme und die Blacklist laufen
weiter. Um eigene Prüfungen einzukompilieren, zeige mit `SOVREL_REPORTER_CHECKS` auf eine
Rust-Datei, die **nicht** in diesem Repository liegt, und baue neu:

```bash
SOVREL_REPORTER_CHECKS=/path/outside/this/repo/reporter_checks.rs cargo build -p core-api
```

Die Datei wird in das Modul `checks` eingefügt. Sie muss `private_checks` definieren und einen
`CheckProvider` zurückgeben. Sie kann `Ctx`, `Finding`, `Checkpoint`, `CheckFuture` und die
Helfer in dieser Datei benutzen. Fenster und Beträge liest du mit `Config::threshold` (ein auf
Admin → Hintergrundprüfungen gespeicherter Wert, dann eine Umgebungsvariable, dann eine
JSON-Datei, dann der Startwert). Ein Befund braucht einen stabilen
`dedup_key` und eine passende Zeile in `reporter_patterns`, damit er im Bericht erscheint. Das
ist vertrauenswürdiger Server-Code, in das Binary kompiliert, kein abgeschottetes Add-on.

Prüfungen, die eigene Zahlen brauchen, deklarieren sie in `CheckProvider::thresholds` als
`(key, default, description)`. Diese Schlüssel stehen unter Admin → Background Checks und lassen
sich dort wie die öffentlichen setzen. `REPORTER_THRESHOLDS_FILE` oder
`REPORTER_THRESHOLD_<KEY>` können sie zusätzlich setzen; ihre Standardwerte bleiben in deiner
Datei. Um das Docker-Image mit
deinen Prüfungen zu bauen, kopiere die Datei nach `crates/core-api/private/` (von git ignoriert)
und übergib das Build-Argument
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

Für den öffentlichen Build bleibt die Variable ungesetzt. Die Schwellen setzt du unter
Admin → Hintergrundprüfungen: [Konfiguration](Configuration.md#background-check-thresholds).

## Konventionen

- **Seiten:** Neue Module nutzen die Design-Tokens in `web/src/index.css` (`bg-surface`,
  `border-line`, `text-accent` …), nie Hex-Farben. Listen werden mit 50 Einträgen pro Seite
  geblättert, und eine Seite darf nie Beispieldaten zeigen.
- **Server:** Jede Änderung, die ein Admin oder Leiter macht, wird in `audit_logs` geschrieben,
  und jeder Schreibzugriff prüft die Herkunft der Anfrage.
- **Commits:** Das Wiki ändert sich im selben Commit wie jede Änderung an Einrichtung oder
  Verhalten.
- **CI:** Was bei jedem Pull Request läuft und wie ein privater Fork einen Self-hosted Runner
  nutzen kann, steht unter
  [CI und Branch-Schutz](https://github.com/Thrainkrilleve/Sovrel/blob/main/docs/security/ci.md).
