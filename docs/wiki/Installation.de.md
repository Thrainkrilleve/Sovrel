<!-- Übersetzung von Installation.md (Entwurf, noch nicht von Muttersprachlern geprüft). Bei Änderungen an Installation.md bitte hier nachziehen. -->

# Installation

Es gibt drei Wege, Sovrel zu betreiben. Du bekommst jedes Mal dasselbe Sovrel, mit PostgreSQL 18,
täglichen verschlüsselten Backups und, wenn du willst, HTTPS über Caddy oder einen Cloudflare Tunnel.

| | Nimm das, wenn | Anleitung |
|---|---|---|
| **Docker** | du Docker hast oder dir nicht sicher bist. Es ist der Standard und am besten getestet. | Diese Seite |
| **Linux ohne Docker** (Vorschau) | du einen Debian- oder Ubuntu-Server hast und darauf kein Docker willst, zum Beispiel einen kleinen VPS. | [Linux ohne Docker](Linux.md) |
| **Windows ohne Docker** (Vorschau) | dein Server unter Windows Server 2022 oder 2025 läuft und du darauf kein Docker willst. | [Windows ohne Docker](Windows.md) |

*Vorschau* heißt: Es ist neu in v0.7.0 und wurde weniger benutzt als Docker. Die Windows-Programme
sind noch nicht signiert. Welche Systeme wir getestet haben, steht in den
[Voraussetzungen](Requirements.md#what-we-have-tested).

**Der Rest dieser Seite gilt für Docker.** Der Installer schreibt die beiden Dateien, die Compose
braucht. Du klonst nichts und erzeugst keine Schlüssel von Hand. Plane etwa 20 Minuten ein und prüfe
vorher die [Voraussetzungen](Requirements.md): Docker mit Compose 2.24 oder neuer.

1. [Eine EVE-Anwendung registrieren](#1-register-an-eve-application)
2. [Den Installer ausführen](#2-run-the-installer)
3. [Erster Start](#3-first-start)
4. [Hinter HTTPS stellen](#4-put-it-behind-https)
5. [Mit dem Setup-Link Superadmin werden](#5-become-superadmin-with-the-setup-link)
6. [Abschließende Prüfungen](#6-final-checks)

Leg vor dem Start fest, wie Piloten Sovrel erreichen. EVE schickt sie zurück zu `PUBLIC_URL`,
also klappt die Anmeldung mit EVE erst, wenn diese Adresse den Server erreicht.

| Weg | Du brauchst | `PUBLIC_URL` |
|---|---|---|
| Auf dem eigenen PC ausprobieren | Nichts | `http://localhost:8080` |
| [Cloudflare Tunnel](#option-a-cloudflare-tunnel-no-open-ports) | Eine Domain bei Cloudflare. Keine offenen Ports. | `https://auth.example.com` |
| [Eingebautes Caddy](#option-b-caddy-built-in-automatic-certificates) | Ports 80 und 443 und DNS, das hierher zeigt | `https://auth.example.com` |
| [Ein Proxy, den du schon betreibst](#option-c-a-reverse-proxy-you-already-run) | Diesen Proxy, der an `127.0.0.1:8080` weiterleitet | `https://auth.example.com` |

## 1. Eine EVE-Anwendung registrieren

1. Geh auf <https://developers.eveonline.com>, melde dich an, öffne **Applications** und wähle **Create new application**.
2. **Connection type:** *Authentication & API Access*.
3. **Permissions (scopes):** Füge jeden Scope hinzu, den Sovrel anfragen könnte. Die Anmeldung
   fragt Identität und Corporation-Rollen an; die anderen Kategorien teilen Piloten später, und
   EVE lehnt jede Anfrage ab, die die Anwendung nicht erlaubt. Kategorien, die du unter
   **Admin → Organisation → What Sovrel asks pilots for** ausschaltest, werden nie angefragt.
   Die volle Liste (diese Seite zeigt die genaue Auswahl, die gerade genutzt wird):

    ```text
    publicData esi-characters.read_corporation_roles.v1 esi-skills.read_skills.v1 esi-skills.read_skillqueue.v1 esi-clones.read_clones.v1 esi-clones.read_implants.v1 esi-universe.read_structures.v1 esi-location.read_location.v1 esi-location.read_ship_type.v1 esi-location.read_online.v1 esi-characters.read_contacts.v1 esi-characters.read_standings.v1 esi-killmails.read_killmails.v1 esi-corporations.read_contacts.v1 esi-alliances.read_contacts.v1 esi-wallet.read_character_wallet.v1 esi-assets.read_assets.v1 esi-contracts.read_character_contracts.v1 esi-search.search_structures.v1 esi-mail.read_mail.v1 esi-markets.read_character_orders.v1 esi-characters.read_notifications.v1 esi-fleets.read_fleet.v1 esi-fittings.read_fittings.v1 esi-fittings.write_fittings.v1
    ```

    Füge außerdem `esi-wallet.read_corporation_wallets.v1` hinzu, wenn Leiter Wallets von
    Corporations verbinden werden (Verwaltung → Corp-Wallets), und
    `esi-corporations.read_structures.v1`, wenn sie Strukturen verbinden werden
    (Operationen → Strukturen). Nur diese Verbindungs-Anmeldungen fragen sie an.

    Du kannst später weitere hinzufügen; Piloten bekommen neue Scopes bei ihrer nächsten
    Anmeldung.

4. **Callback URL:** deine öffentliche Adresse, gefolgt von `/sso/callback`. Sie muss genau zu
   `PUBLIC_URL` passen, mit `https://` und ohne abschließenden Schrägstrich:
    - Produktion: `https://auth.example.com/sso/callback`
    - Lokaler Test: `http://localhost:8080/sso/callback`
5. Speichere. Kopiere die **Client ID** und den **Secret Key**.

Der **Secret Key** ist ein **Geheimnis**. Bewahre ihn in einem Passwortmanager auf. Wenn er
bekannt wird, erzeuge ihn auf derselben Seite neu und aktualisiere `EVE_CLIENT_SECRET`.

## 2. Den Installer ausführen

Lege einen leeren Ordner für Sovrel an und starte den Installer darin. Es ist eine Zeile, gleich
in bash und PowerShell:

```bash
mkdir sovrel && cd sovrel
docker run --rm -it --pull always -p 127.0.0.1:9000:9000 -v "${PWD}:/work" -v /var/run/docker.sock:/var/run/docker.sock ghcr.io/thrainkrilleve/sovrel-installer:latest
```

Unter Linux setze `sudo` davor, wenn dein Konto nicht in der Gruppe `docker` ist.

Er öffnet ein Menü im Terminal (Pfeiltasten und Enter). Wähle, was dir lieber ist:

- **Stattdessen die Browserseite nutzen.** Der Installer gibt einen Link aus. Öffne ihn in einem
  Browser auf diesem Computer, unter Windows oder auf einem Linux-Desktop. Auf einem Server ohne
  Bildschirm führe zuerst auf deinem PC `ssh -L 9000:localhost:9000 du@server` aus und öffne den
  Link dort. Die Seite funktioniert nur auf dem Computer, auf dem der Installer läuft, und nur mit diesem Link. Belegt
  schon etwas anderes Port 9000, ändere die erste Zahl in `-p 127.0.0.1:9000:9000` (etwa
  `9009:9000`); der angezeigte Link passt sich an.
- **Sovrel in diesem Ordner installieren,** direkt im Terminal.

So oder so fragt er nach:

- **Client ID** und **Secret Key** der EVE-Anwendung (Schritt 1),
- der Adresse, die Piloten nutzen (`PUBLIC_URL`),
- wie HTTPS bereitgestellt wird: Cloudflare Tunnel, das eingebaute Caddy, ein eigener Proxy oder
  keins für einen Test auf dem eigenen PC,
- beim Tunnel nach dem Connector-Token, falls du schon einen hast (leer lassen, um den Tunnel
  später aus Sovrel heraus anzulegen),
- optional, wer die Seite betreibt und wie Piloten sie zu ihren Daten erreichen, für die
  Datenschutzerklärung (`SITE_OPERATOR`, `SITE_CONTACT`; später in `.env` ergänzbar).

Er schreibt drei Dinge in den Ordner: `docker-compose.yml`, `.env` und ein leeres `backups/`.
`.env` bekommt zufällige Datenbankpasswörter, den Vault-Schlüssel, die öffentliche Hälfte eines
neuen Backup-Schlüssels und ein einmaliges Setup-Token. Mit Caddy setzt er außerdem
`COMPOSE_PROFILES=caddy`. Mit dem Tunnel setzt er
`TRUST_CLOUDFLARE_IPS=true`. Die Dateien gehören dir, nicht root, und `.env` kannst nur du
lesen.

Dann zeigt er zwei Geheimnisse **einmal**:

- den **geheimen Backup-Schlüssel** (`AGE-SECRET-KEY-PQ-1…`), das Einzige, was deine Backups
  entschlüsseln kann. Er wird in keine Datei geschrieben.
- den **Vault-Schlüssel** (`VAULT_MASTER_KEYS`, auch in `.env`). Geht er verloren, muss sich
  jeder Pilot neu anmelden.

Lege beide in einem Passwortmanager ab, nicht auf dem Server selbst, und bestätige. Es sind
verschiedene Schlüssel, und eine Wiederherstellung braucht beide ([Backups](Backups.md)).

**Eine zweite Testinstallation auf demselben Computer** („Testinstallation neben einer anderen“
auf der Seite, oder `-e INSTALL_NAME=test` mit `init`) bekommt eigene
Container, eine eigene Datenbank, einen eigenen Port und einen eigenen Netzbereich, sodass sie
die erste nicht berührt. Nimm dafür einen eigenen Ordner. Der Installer wählt einen freien Port
ab 8091, wenn du keinen angibst (`-e INSTALL_PORT=8093`), lehnt einen Port ab, den schon ein
anderer Container nutzt, und setzt eine `http://localhost`-Adresse auf diesen Port. Läuft auf
diesem Docker schon eine andere Installation, wird eine Installation ohne Namen abgelehnt; das
Terminalmenü fragt dann nach Name und Port.

**Ohne Menüs oder Seite** nimmt dasselbe Image Befehle an. Mit `-e`-Antworten läuft es ohne
Fragen:

| Befehl | Was er tut |
|---|---|
| `init` | Neue Installation in diesem Ordner (fragt, oder liest `-e EVE_CLIENT_ID=… -e EVE_CLIENT_SECRET=… -e PUBLIC_URL=… -e HTTPS=…`) |
| `start` | Lädt die Images, startet Sovrel und wartet, bis es gesund ist |
| `status` | Was läuft, und das neueste Backup |
| `update [--check] [--yes]` | Auf die Version dieses Installers aktualisieren ([Upgrading](Upgrading.md)) |
| `backup` | Jetzt ein Backup, mit Offsite-Kopie |
| `backup-key` | Ein Backup-Schlüsselpaar für eine Installation ohne. Braucht `-it`: Der geheime Schlüssel wird einmal angezeigt, nur im Terminal |
| `restore [<name>] [--yes]` | Ohne Namen die Backups im Backup-Ordner. Mit Namen: sichert erst die Datenbank, wie sie jetzt ist, und ersetzt sie dann durch dieses Backup ([Backups](Backups.md#restore)) |
| `logs [--tail N]` | Das Log von Sovrel |
| `ui` | Die Browserseite |
| `menu` | Die Menüs |

Zum Beispiel: `docker run --rm -v "${PWD}:/work" -v /var/run/docker.sock:/var/run/docker.sock ghcr.io/thrainkrilleve/sovrel-installer:latest status`.

`.env` ist der Ort für jede spätere Änderung. [Configuration](Configuration.md) erklärt jede
Einstellung.

## 3. Erster Start

Der Installer bietet an, Sovrel zu starten, sobald die Installation geschrieben ist
(**Sovrel starten** auf der Seite, oder die Frage im Menü). Er lädt die signierten Images,
startet sie und wartet, bis jeder Dienst gesund ist. Von Hand geht das so:

```bash
docker compose up -d
docker compose logs -f sovrel
```

Der Dienst `migrate` legt die Tabellen als Besitzer des Schemas an und beendet sich; danach startet Sovrel. Ein gesunder erster
Start schreibt der Reihe nach:

```text
EVE SSO configured client_id=…
PostgreSQL connected; the schema is current migration=…
No superadmin yet. Open this setup link and sign in with EVE to become superadmin: …
Sovrel core-api listening bind=0.0.0.0:8080 public_url=https://auth.example.com
New CCP SDE release detected; importing …
SDE import committed release=… types=… systems=…
```

Der Import der statischen Daten dauert 10–60 Sekunden. Bis er fertig ist, erscheinen Gegenstände
und Systeme als Zahlen. Sovrel läuft jetzt auf `http://localhost:8080`, nur auf dem Server selbst.
Der Backup-Dienst macht sofort sein erstes Backup. `docker compose ps` zeigt ihn als `healthy`,
sobald er läuft.

Bricht er stattdessen mit einem Fehler ab, zeigt der Installer den Fehler. Schlag ihn unter
[Troubleshooting](Troubleshooting.md#server-wont-start) nach. Am häufigsten ist ein Port, der
schon belegt ist: Setze `SOVREL_PORT` in `.env` und starte erneut.

## 4. Hinter HTTPS stellen

Sovrel spricht einfaches HTTP, und Compose veröffentlicht es nur auf `127.0.0.1`. Davor muss
etwas HTTPS bereitstellen. Für einen Test auf dem eigenen PC überspringst du diesen Schritt.

### Option A: Cloudflare Tunnel (keine offenen Ports)

`cloudflared` läuft als eigener Compose-Dienst und hat nur das Connector-Token: keinen
Vault-Schlüssel, kein Datenbankpasswort und keinen Weg zu PostgreSQL. Du brauchst eine Domain,
deren DNS bei Cloudflare liegt. Du öffnest keinen Port am Router; der Connector baut die
Verbindung zu Cloudflare von innen auf.

**Mit einem Connector-Token aus dem Cloudflare-Dashboard** (Zero Trust → Networks → Tunnels →
Create a tunnel, Cloudflared): Gib dem Tunnel einen öffentlichen Hostnamen (`auth.example.com`),
dessen Service `http://sovrel:8080` ist. Das Token ist die lange `eyJ…`-Zeichenkette im
Installationsbefehl des Dashboards, nicht die Tunnel-ID. Hast du es dem Installer gegeben, bist
du fertig. Sonst trag es als `CLOUDFLARE_TUNNEL_TOKEN` in `.env` ein und führe
`docker compose up -d` aus.

**Oder lass Sovrel den Tunnel anlegen.** Sovrel kann den Tunnel, seinen öffentlichen Hostnamen
und den DNS-Eintrag anlegen. Solange der Tunnel nicht existiert, kann EVE dich nicht zu
`https://auth.example.com` zurückschicken. Melde dich deshalb auf dem Server mit dem
[lokalen Admin-Konto](Local-Admin.md) an, nicht mit EVE.

1. Leg unter <https://dash.cloudflare.com/profile/api-tokens> ein Cloudflare-API-Token an
   (**Create Token → Create Custom Token**) mit diesen drei Berechtigungen, und beschränke
   **Zone Resources** auf die Domain, die Sovrel benutzt:
    - Account › **Cloudflare Tunnel** › Edit (heißt auch **Cloudflare One Connector: cloudflared** › Write)
    - Zone › **DNS** › Edit
    - Zone › **Zone** › Read
2. Leg das lokale Admin-Konto an: `docker compose exec sovrel core-api admin init`.
3. Öffne auf dem Server `http://localhost:8080/admin-login`, melde dich an und öffne
   **Admin → Tunnel**. Gib den Hostnamen (`auth.example.com`) ein, füge das API-Token ein und
   wähle **Create the tunnel**. Hat dieser Name schon einen DNS-Eintrag, hält Sovrel an und sagt
   es. Wähle **Replace the record** nur, wenn der alte Eintrag weg darf.
4. Die Seite zeigt das Connector-Token **ein einziges Mal**. Trag es als
   `CLOUDFLARE_TUNNEL_TOKEN` in `.env` ein und führe `docker compose up -d` aus.

Sovrel speichert das API-Token mit dem Vault-Schlüssel verschlüsselt. Hostnamen ändern oder den
Tunnel entfernen braucht es also nicht noch einmal. **Remove** löscht den Tunnel und seinen
DNS-Eintrag bei Cloudflare. Solange `PUBLIC_URL` auf den Tunnel zeigt, funktioniert
`http://localhost:8080` auf dem Server selbst weiter, ein kaputter Tunnel sperrt dich also nicht
aus. Mehr auf der Seite [Tunnel](Tunnel.md).

### Option B: Caddy (eingebaut, automatische Zertifikate)

Lass das DNS der Domain auf den Server zeigen und öffne die Ports 80 und 443 dorthin. Hast du
im Installer `caddy` gewählt, enthält `.env` schon `COMPOSE_PROFILES=caddy`, und
`docker compose up -d` hat Caddy gestartet. Es holt das Zertifikat für die Adresse in
`PUBLIC_URL` selbst. Sonst setz `COMPOSE_PROFILES=caddy` in `.env` und führe `docker compose up -d` aus.

### Option C: ein Reverse Proxy, den du schon betreibst

Ein Proxy auf demselben Server (nginx, dein eigenes Caddy, Traefik) kann an
`http://127.0.0.1:8080` weiterleiten (`SOVREL_PORT` in `.env` ändert den Port). Er muss
`X-Forwarded-For` und `X-Forwarded-Proto` senden, zum Beispiel in nginx:

```nginx
location / {
    proxy_pass http://127.0.0.1:8080;
    proxy_set_header Host $host;
    proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
    proxy_set_header X-Forwarded-Proto $scheme;
}
```

Verbindungen zum veröffentlichten Port erreichen Sovrel vom Gateway des Docker-Netzwerks, dem
Compose standardmäßig nicht vertraut, also ignoriert Sovrel diese Header, bis du es einträgst.
Melde dich an und öffne **Admin → IT**: Dort steht diese Adresse als „Connecting
peer“. Trag sie in `.env` ein und führe `docker compose up -d` aus:

```ini
TRUSTED_PROXIES_EXTRA=<connecting peer>
```

Caddy (Option B) erspart dir diesen Schritt.

**Egal, was du wählst:** `PUBLIC_URL` muss genau die Adresse sein, die Piloten eintippen, und
der Callback der EVE-Anwendung muss `PUBLIC_URL/sso/callback` sein. Sobald du angemeldet bist
(nächster Schritt), öffne **Admin → IT**. Es sollte `Detected protocol: https` und keine Warnungen melden.

## 5. Mit dem Setup-Link Superadmin werden

Öffne den Setup-Link, den der Installer gezeigt hat: `PUBLIC_URL/sso/setup?token=…`. Er steht
auch in `docker compose logs sovrel`, bis er benutzt wurde. Wähle dann **Sign in with EVE Online**
und melde dich mit deinem Main an. Dieses Konto wird Superadmin, und Sovrel schickt dich zu
**Security**, um einen Passkey oder Sicherheitsschlüssel hinzuzufügen. Admin-Aktionen fragen
danach ([Admin-MFA](Admin-MFA.md)).

Der Link funktioniert **ein einziges Mal**. Danach, oder solange irgendein Konto Superadmin ist,
tut er nichts, und `SOVREL_SETUP_TOKEN` kann aus `.env` raus. Öffne ihn in dem Browser, mit dem
du dich anmeldest. Er funktioniert nur über `PUBLIC_URL`, schließ also zuerst Schritt 4 ab.

Ein Superadmin umgeht jede Berechtigungsprüfung. Andere bekommen das Recht unter
**Admin → Users**, das nach diesem Passkey fragt. Ohne den Link (eine Installation von vor dem
Installer) meldest du dich zuerst mit EVE an und führst dann auf dem Server aus, mit dem genauen
Namen deines Mains:

```bash
docker compose exec sovrel core-api superadmin grant "Your Main Name"
```

## 6. Abschließende Prüfungen

- [ ] `https://auth.example.com` lädt, und **Sign in with EVE Online** funktioniert von einem Handy im Mobilfunknetz (außerhalb deines Netzwerks).
- [ ] **Admin → IT** zeigt Status `ok`, Database `connected`, ein SDE-Release, Protokoll `https` und keine Warnungen.
- [ ] Einen Twink verknüpfen funktioniert: **Characters & Tokens → + Link Alt Character**.
- [ ] Der geheime Backup-Schlüssel, der Vault-Schlüssel und das EVE-Secret liegen in deinem Passwortmanager.
- [ ] `docker compose ps` zeigt den Dienst `backup` als `healthy`, und `backups/` enthält eine Datei `sovrel-….dump.age`. Eine Kopie außer Haus ist eingerichtet, oder du hast eine andere Kopie dieser verschlüsselten Datei außerhalb des Servers ([Backups](Backups.md#off-site-copy)).
- [ ] Sovrel kommt nach einem Neustart wieder. Jeder Dienst hat `restart: unless-stopped`; dafür muss nur Docker selbst beim Booten starten (in Docker Desktop: beim Anmelden starten einschalten).

Fertig. Piloten können sich jetzt unter deiner öffentlichen Adresse anmelden. Für Updates
nimmst du dieselbe eine Zeile wie für den Installer ([Aktualisieren](Upgrading.md)).

## Fortgeschritten

### Die Images prüfen

Jedes Release-Image wird vom Release-Workflow des Repositorys gebaut und mit
[cosign](https://docs.sigstore.dev/) signiert. cosign fragt ein öffentliches Log, ob dieser
Workflow das Image aus einem `v*`-Tag oder über den Release-Button auf `main` gebaut hat. Nötig ist cosign 3 oder neuer: cosign 2
findet diese Signaturen nicht („no signatures found“). Es gibt keinen Schlüssel zum Herunterladen. Die
Prüfung des Installers deckt die Compose-Datei darin ab, die die Images von Sovrel, Backup und
Connector per Digest festlegt:

```bash
cosign verify ghcr.io/thrainkrilleve/sovrel-installer:<release> \
  --certificate-oidc-issuer https://token.actions.githubusercontent.com \
  --certificate-identity-regexp '^https://github.com/Thrainkrilleve/Sovrel/\.github/workflows/release\.yml@refs/(heads/main|tags/v[0-9][^/]*)$'
```

Derselbe Befehl prüft `sovrel`, `sovrel-backup` und `sovrel-cloudflared`. Ein gutes Ergebnis
listet die Signatur und sagt, dass die Claims validiert wurden. Jeder Fehler heißt, dass das
Image nicht vom Release-Workflow gebaut wurde: Starte es nicht. Jedes Image trägt außerdem eine
SBOM und eine Build-Provenance-Attestation
(`docker buildx imagetools inspect <image> --format '{{ json .Provenance }}'`).

### Ohne den Installer installieren

Jedes Release hängt `docker-compose.yml`, sein cosign-Bundle `docker-compose.yml.sigstore.json`
und `env.example` an. Prüf die Compose-Datei, bevor du sie benutzt:

```bash
cosign verify-blob docker-compose.yml --bundle docker-compose.yml.sigstore.json \
  --certificate-oidc-issuer https://token.actions.githubusercontent.com \
  --certificate-identity-regexp '^https://github.com/Thrainkrilleve/Sovrel/\.github/workflows/release\.yml@refs/(heads/main|tags/v[0-9][^/]*)$'
```

Speicher `env.example` als `.env` und füll aus, was dort als erforderlich markiert ist. Die
Datenbankpasswörter bestehen nur aus Buchstaben und Ziffern. Der Vault-Schlüssel ist `1:` gefolgt
von 64 zufälligen Hex-Zeichen:

```bash
python3 -c "import secrets;print('1:'+secrets.token_hex(32))"
```

Unter Windows ohne Python, in PowerShell:

```powershell
$b = New-Object byte[] 32; [Security.Cryptography.RandomNumberGenerator]::Create().GetBytes($b); '1:' + -join ($b | % { $_.ToString('x2') })
```

Sichere den Vault-Schlüssel außerhalb des Servers. Erzeuge den Backup-Schlüssel wie unter
[Backups](Backups.md#a-new-backup-key). Lass `SOVREL_SETUP_TOKEN` leer und nimm für Schritt 5
`core-api superadmin grant`, oder setz es auf 32 oder mehr zufällige Buchstaben und Ziffern.

### Aus einem Git-Checkout

Die `docker-compose.yml` des Repositorys ist für einen Checkout gedacht: Sie baut die Images für
Backup und Connector aus dem Checkout, statt sie zu laden, damit `main` auch zwischen Releases
funktioniert. Kopier `.env.example` nach `.env`, füll sie wie oben aus und führe
`docker compose up -d --build` aus. Aktualisiert wird mit `git pull` und demselben Befehl. Führ
`upgrade` des Installers nicht in einem Checkout aus: Er verweigert das, weil das Überschreiben
der versionierten Compose-Datei das nächste `git pull` kaputt machen würde.

### Sovrel selbst bauen

Eine `docker-compose.override.yml` neben der Compose-Datei kann Sovrel aus deinem eigenen
Quellcode bauen. Gib dem Build einen eigenen `image:`-Namen. Die Compose-Datei des Releases legt
Sovrel per Digest fest, und Compose kann einen lokalen Build nicht mit einem Digest taggen:

```yaml
services:
  sovrel:
    build: /path/to/your/Sovrel
    image: sovrel-local:latest
  migrate:
    image: sovrel-local:latest
    pull_policy: never
```

`migrate` führt die Datenbankmigrationen aus demselben Image aus, bevor Sovrel startet, und muss
daher denselben Build nennen; sonst laufen die Migrationen des Releases, und Sovrel lehnt ein
Schema ab, das nicht zu ihm passt.

Siehe [Entwicklung](Development.md).
