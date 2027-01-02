<!-- Übersetzung von Development.md (Entwurf, noch nicht von Muttersprachlern geprüft). Bei Änderungen an Development.md bitte hier nachziehen. -->

# Entwicklung

Für alle, die an Sovrel selbst arbeiten. Das Bauen aus dem Quellcode ist hier nur für die
Entwicklung gedacht: Wie du Sovrel installierst und betreibst, steht unter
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

Systembibliotheken braucht es keine: TLS und die Passkey-Kryptografie sind reines Rust (rustls,
RustCrypto), also muss weder unter Linux noch unter Windows OpenSSL installiert werden. Ein
C-Compiler genügt (`build-essential` unter Debian oder Ubuntu, die Visual Studio Build Tools unter
Windows).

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

### Berechtigungen auf Routen

`crates/core-api/src/routes/scan.rs` liest jedes `.route(` im Quellcode und ruft es als Mitglied
ohne jede Berechtigung auf. Jede Route muss eines davon sein, sonst schlägt `cargo test` fehl:

- hinter `rbac::require_perm` (oder `require_superadmin`) an ihrem Router, das mit 403 antwortet,
  bevor der Handler läuft. Ein 403 aus dem Handler zählt nicht.
- in `PUBLIC_ROUTES` (keine Sitzung nötig), `MEMBER_SELF_ROUTES` (die eigenen Dinge eines
  Mitglieds) oder `OWNED_ROUTES` (die Dinge von jemandem, geprüft im Handler) in `routes.rs`, mit
  dem Grund. Bei `OWNED_ROUTES` fragt der Scan auch nach echten Daten eines anderen Piloten, und
  die Antwort muss 403 oder 404 sein, ohne dass sich etwas ändert.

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

    Mit `SOVREL_DEV_SINGLE_ROLE=true` darf eine Rolle sowohl migrieren als auch ausliefern, und
    Sovrel migriert beim Start. Nutze das nur auf einer Entwicklungsdatenbank. Sonst führe die
    Migrationen zuerst aus (`cargo run -p core-api -- migrate` mit gesetzter
    `DATABASE_MIGRATE_URL`); auf einem Schema, das nicht zum Build passt, startet Sovrel nicht
    und sagt, in welche Richtung es abweicht.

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
- **Spielerstrukturen:** Zuerst ein Name aus dem Strukturen-Lauf der Corporation, sonst
  `GET /universe/structures/{id}/`. Die erste Anmeldung fragt `esi-universe.read_structures.v1`
  nicht an (nur Identität). Der Scope kommt dazu, wenn Skills & Clones, Standort & Schiff,
  Assets, Verträge, Marktorders oder „Stationen und Strukturen suchen“ erteilt werden. Ein
  älteres Token öffnet die Seite weiter. Namen erscheinen nach einer weiteren Anmeldung mit
  diesem Charakter. Zuerst das Token des Besitzers, dann bis zu drei andere Mitglieder. Ein
  Name gilt 7 Tage für alle. Ein 403 gilt einen Tag nur für diesen Charakter. Sonst steht dort
  „Unbekannte Struktur in &lt;System&gt;“, mit der ID im Tooltip.
- **Für die Web-App:** angemeldete Clients können `GET /api/v1/universe/names?ids=…` und
  `GET /api/v1/universe/types?ids=…` aufrufen, mit bis zu 1000 IDs auf einmal.

## Prüfungen der Hintergrundkontrolle

Der öffentliche Build hat keine Regeln eingeschaltet, Berichte bleiben also leer, bis ein Admin
welche hinzufügt. Baue Regeln, oder füge das optionale Startpaket hinzu, unter Admin →
Hintergrundprüfungen → Regeln. Das Startpaket bleibt aus, bis du es einschaltest. Pakete werden
als JSON importiert und exportiert. Reporter ist der interne Name dieses Codes
(`crates/core-api/src/reporter/checks.rs`).

Eine Regel hat einen Namen, eine Beschreibung, einen Schweregrad (low, medium oder high),
einen Bereich (applicant, member oder both) und ein Flag, ob sie an ist. Sie trifft zu, wenn
ihre Bedingungen zutreffen. Bedingungen verbindest du mit UND oder ODER. Eine Gruppe ist
möglich. Wähle den Bedingungstyp und fülle die Felder aus. Ein Betrag oder ein Fenster ist
eine Zahl mit Einheit oder eine der Schwellen auf derselben Seite.

Die Bedingungstypen sind: eine ISK-Überweisung, Mail, Corporationsprünge, Zeit in einer
gelisteten Corporation oder Allianz, ein Kontakt-Standing, Charaktere in einer fremden
Corporation, Mitgliedschaft in einer geblacklisteten oder feindlichen Gruppe, ein Vertrag,
Vermögenswert wenn Vermögenszeilen da sind, Charakteralter wenn ein Geburtstag gespeichert
ist, Skillpunkte wenn Skills gespeichert sind, ein beobachteter Kontakt und ein Killmail.

Speichern legt die Regel ab. Der Schalter schaltet sie ein. Testen prüft sie an einem
Charakter und schreibt keinen Befund. Export lädt ein versioniertes JSON-Paket. Import prüft
die ganze Datei zuerst. Ein unbekannter Bedingungstyp oder ein Wert außerhalb des Bereichs
lehnt die Datei ab, und nichts daraus wird gespeichert.

Die Seite kann ein Startpaket hinzufügen. Die Regeln sind allgemein, nicht für eine Allianz
geschrieben, und bleiben aus, bis du sie einschaltest.

Regeln liegen als Daten in deiner Datenbank. Sie werden nicht ins Binary kompiliert, und du
musst sie nicht veröffentlichen. Ein Export ist eine Datei, die du behältst. Sie auf einer
anderen Installation zu importieren ist freiwillig.

`SOVREL_REPORTER_CHECKS` wird nicht mehr einkompiliert. Ist die Variable noch gesetzt, warnt
der Build und Sovrel schreibt beim Start einen Fehler ins Log und läuft weiter. Nimm sie weg,
wenn du kannst. Die Schwellen setzt du auf derselben Seite:
[Konfiguration](Configuration.md#background-check-thresholds).

Ein Lauf liest Daten, die Sovrel schon gespeichert hat. Er ruft ESI nicht auf und verbraucht
daher das ESI-Fehlerbudget nicht. Die separate Abfrage der öffentlichen Corporationsgeschichte
stoppt weiterhin, wenn das Budget niedrig ist. Die API verlangt `reporter.manage`. Ohne Sitzung
antwortet sie 401. Ohne die Berechtigung antwortet sie 403.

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
