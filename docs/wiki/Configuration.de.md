<!-- Übersetzung von Configuration.md (Entwurf, noch nicht von Muttersprachlern geprüft). Bei Änderungen an Configuration.md bitte hier nachziehen. -->

# Konfiguration

Sovrel liest seine Einstellungen aus Umgebungsvariablen. Mit Docker Compose trägst du sie in die
Datei `.env` neben `docker-compose.yml` ein und führst nach jeder Änderung
`docker compose up -d` aus. Compose erstellt die Container neu, deren Einstellungen sich geändert
haben; `docker compose restart` übernimmt eine geänderte `.env` nicht.

Ohne Docker stehen sie unter Linux in `/etc/sovrel/sovrel.env` und unter Windows in
`C:\ProgramData\Sovrel\sovrel.env`, und jedes Geheimnis ist eine eigene Datei. Siehe *Eine Einstellung
ändern* für [Linux](Linux.md#changing-a-setting) oder [Windows](Windows.md#changing-a-setting).

## Wie Compose Einstellungen weitergibt

Der Container `sovrel` liest `.env` nicht selbst. Compose liest sie und gibt die Einstellungen
weiter, die in `docker-compose.yml` unter `sovrel: environment:` stehen. Also:

- **Aus `.env`:** `VAULT_MASTER_KEYS`, `EVE_CLIENT_ID`, `EVE_CLIENT_SECRET`, `PUBLIC_URL`,
  `SOURCE_URL`, `TRUST_CLOUDFLARE_IPS`, `HSTS_INCLUDE_SUBDOMAINS`, `CONSENT_POLICY_VERSION`,
  `AFFILIATION_INTERVAL_MINUTES`, die fünf Einstellungen `DISCORD_*`, die vier Grenzen
  `OIDC_*_PER_MINUTE`, `TELEMETRY_URL`, `UPDATE_CHECK`, `REPORTER_THRESHOLDS_FILE`, jede
  Einstellung `REPORTER_THRESHOLD_*` und `RUST_LOG`.
- **Von der Compose-Datei gebaut oder festgelegt:** `DATABASE_URL` und `DATABASE_MIGRATE_URL`
  (aus `POSTGRES_APP_PASSWORD` und `POSTGRES_PASSWORD`), `BIND_ADDR`, `TRUSTED_PROXIES` (plus
  `TRUSTED_PROXIES_EXTRA`), `CF_HEADER_PEERS`, `TUNNEL_ORIGIN` sowie `TUNNEL_CONNECTOR` und
  `TUNNEL_METRICS_URL` (beide gesetzt, wenn `CLOUDFLARE_TUNNEL_TOKEN` gesetzt ist). Werte dafür in `.env` werden ignoriert.

Der Rest von `.env` konfiguriert Compose und die anderen Dienste: `SOVREL_IMAGE`, die
Datenbankpasswörter, `CLOUDFLARE_TUNNEL_TOKEN` für den Connector,
`SOVREL_PORT` und die Einstellungen `BACKUP_*`.

## Geheimnisse aus Dateien

Sieben Einstellungen enthalten Geheimnisse: `DATABASE_URL`, `DATABASE_MIGRATE_URL`, `EVE_CLIENT_SECRET`, `VAULT_MASTER_KEYS`, `DISCORD_CLIENT_SECRET`, `DISCORD_BOT_TOKEN`, `SOVREL_SETUP_TOKEN`. Jede kann auch aus einer Datei kommen,
damit der Wert nicht in der Umgebung des Prozesses steht (wo `docker inspect` und
`/proc/<pid>/environ` ihn zeigen). Für jede gilt das Erste, das gesetzt ist:

1. `$CREDENTIALS_DIRECTORY/<name>`: ein systemd-Credential (`LoadCredential=`), klein und mit
   Bindestrichen benannt, zum Beispiel `vault-master-keys`.
2. `<NAME>_FILE`: der Pfad zu einer Datei mit dem Wert, zum Beispiel
   `VAULT_MASTER_KEYS_FILE=/run/secrets/vault-master-keys` mit Compose-Secrets.
3. `<NAME>`: die Einstellung selbst, wie in `.env`.

Sind `<NAME>_FILE` und `<NAME>` beide gesetzt, startet Sovrel nicht und sagt das. Ein
Zeilenumbruch am Ende der Datei wird ignoriert. Die mitgelieferte `docker-compose.yml` gibt
diese Werte weiterhin über die Umgebung weiter; Dateien sind für dein eigenes Override, eine
systemd-Unit oder ein von Hand gestartetes Programm. Das gilt auch für `core-api superadmin`,
`mfa-reset` und `admin`.

## Referenz

| Variable | Erforderlich | Standard | Was sie tut |
|---|---|---|---|
| `DATABASE_URL` | **ja** | von Compose gesetzt | PostgreSQL-Verbindungszeichenkette für die API-Rolle. Compose setzt sie auf `postgres://sovrel_app:<POSTGRES_APP_PASSWORD>@postgres:5432/sovrel`. Dieser Rolle gehören die Tabellen nicht. **Geheim** (enthält das Passwort). |
| `DATABASE_MIGRATE_URL` | für `migrate` | von Compose gesetzt | Verbindungszeichenkette für den Besitzer des Schemas, genutzt von `core-api migrate` (dem Dienst `migrate` in Compose), der die Migrationen anwendet und sich beendet, bevor Sovrel startet. Compose setzt sie nur für diesen Dienst auf `postgres://sovrel_owner:<POSTGRES_PASSWORD>@postgres:5432/sovrel`, die laufende App hat sie also nie. Sovrel selbst prüft beim Start, ob das Schema zu seinem Release passt, und startet sonst nicht. Bekommt die App sie trotzdem (eine ältere Compose-Datei), migriert sie beim Start wie früher, mit einer Warnung. **Geheim.** |
| `VAULT_MASTER_KEYS` | **ja** | — | Schlüssel für gespeicherte ESI-Tokens, `1:<64 hex chars>`. Mehrere Schlüssel werden durch Kommas getrennt: `1:<hex>,2:<hex>`. Die höchste Version verschlüsselt; alle aufgeführten Versionen können entschlüsseln. Leitet auch den Schlüssel für Anmelde-Cookies ab. **Geheim. Sichere ihn.** |
| `EVE_CLIENT_ID` | **ja** | keines; Compose startet nicht, solange es fehlt | Client ID deiner EVE-Anwendung. Die Anmeldung scheitert, solange sie leer ist (die IT-Seite warnt). |
| `EVE_CLIENT_SECRET` | **ja** | — | Secret Key deiner EVE-Anwendung. Ohne ihn startet Sovrel nicht. **Geheim.** |
| `PUBLIC_URL` | **ja** | — | Die genaue Adresse, die Piloten nutzen (`http://localhost:8080` für lokale Tests), ohne abschließenden Schrägstrich. Bestimmt den SSO-Callback (`PUBLIC_URL/sso/callback`), den OIDC-Issuer, sichere Cookies (an, wenn sie mit `https://` beginnt) und die Cross-Site-Prüfung bei Abmeldung und Zustimmung. |
| `SOURCE_URL` | nein | `https://github.com/Thrainkrilleve/Sovrel` | Repository, das in der Weboberfläche verlinkt ist, damit Nutzer dieser Installation an ihren Quellcode kommen (AGPL Abschnitt 13). Muss eine `http`- oder `https`-URL ohne Benutzername oder Passwort sein. Ein anderer Wert wird ignoriert. |
| `SITE_OPERATOR`, `SITE_CONTACT` | nein | leer | Wer diese Seite betreibt und wie Piloten sie zu ihren Daten erreichen, für die Datenschutzerklärung: `the directors of Example Alliance`, `EVE mail to Example Director`. Leer nennt die Seite die Organisation oben in Sovrels Baum. Eine Zeile reiner Text, höchstens 160 Zeichen, ohne `$`, Anführungszeichen, `\`, `#` oder Backticks; ein Wert damit wird mit einer Warnung im Log weggelassen. Die Installer fragen nach beiden. |
| `BIND_ADDR` | nein | von Compose gesetzt | Adresse und Port, auf denen Sovrel in seinem Container lauscht. Compose setzt `0.0.0.0:8080` und veröffentlicht den Port nur auf `127.0.0.1` (siehe `SOVREL_PORT`). |
| `LISTEN` | nein | nicht gesetzt | Bare Metal (Vorschau). Durch Kommas getrennte Listener, jeder mit den Headern, denen er vertraut; ersetzt `BIND_ADDR`: `unix:/run/sovrel/caddy.sock?trust=xff,unix:/run/sovrel/tunnel.sock?trust=cf,127.0.0.1:8080`. `trust=proxies` (Standard bei TCP) wendet `TRUSTED_PROXIES` wie bisher an; `none` (Standard bei einem Socket) vertraut keinem Header; `xff` nimmt den Client aus `X-Forwarded-For`, `cf` aus `CF-Connecting-IP`, jeweils ohne den anderen. `xff` und `cf` auf TCP brauchen eine Loopback-Adresse. `mode=660` (oktal) setzt die Rechte eines Sockets. Der Ursprung des Tunnels folgt dem `cf`-Listener, sofern `TUNNEL_ORIGIN` nicht gesetzt ist. Docker nutzt es nicht. |
| `TRUSTED_PROXIES` | nein | von Compose gesetzt | Durch Kommas getrennte IP-Bereiche (CIDR), die `X-Forwarded-For` / `X-Forwarded-Proto` setzen dürfen. Compose vertraut Loopback, dem eingebauten Caddy (`172.31.250.10`) und dem Connector `cloudflared` (`172.31.250.11`), plus `TRUSTED_PROXIES_EXTRA`. Einträge dürfen einzelne Adressen sein (`10.0.0.5` heißt `10.0.0.5/32`). |
| `TRUSTED_PROXIES_EXTRA` | nein | leer | Docker Compose: durch Kommas getrennte Adressen oder Bereiche, die zu `TRUSTED_PROXIES` hinzukommen, für einen eigenen Proxy. Siehe [Installation, Option C](Installation.md#option-c-a-reverse-proxy-you-already-run). |
| `TRUST_CLOUDFLARE_IPS` | nein | `false` | `true`, wenn der Verkehr über Cloudflare kommt. Sovrel vertraut dann `CF-Connecting-IP` für die echte Client-IP und hält die veröffentlichten Bereiche von Cloudflare täglich aktuell. |
| `CF_HEADER_PEERS` | nein | von Compose gesetzt | Gegenstellen außer Loopback und den eigenen Bereichen von Cloudflare, die `CF-Connecting-IP` setzen dürfen. Compose setzt die Adresse des Connectors `cloudflared`. Caddy ist ein vertrauenswürdiger Proxy, steht aber absichtlich nicht drin, damit er die Client-Adresse nicht über diesen Header wählen kann. Wird nur mit `TRUST_CLOUDFLARE_IPS=true` genutzt. |
| `HSTS_INCLUDE_SUBDOMAINS` | nein | `false` | `true` fügt dem HSTS-Header, den Sovrel über HTTPS sendet, `includeSubDomains` hinzu. Setze es nur, wenn jeder Name unter der übergeordneten Domain HTTPS nutzt. |
| `CLOUDFLARE_TUNNEL_TOKEN` | nein | nicht gesetzt | Connector-Token für den Tunnel: die lange Zeichenkette `eyJ...` aus Admin → Tunnel oder aus dem Installationsbefehl im Cloudflare-Dashboard, nicht die Tunnel-ID. Compose gibt es nur an den Dienst `cloudflared` weiter, einen eigenen Container; Sovrel selbst bekommt es nie. Der Dienst des öffentlichen Hostnamens muss `http://sovrel:8080` sein. Leer lässt den Connector untätig. Solange es gesetzt ist, ist Admin → Tunnel schreibgeschützt. **Geheim.** |
| `CONSENT_POLICY_VERSION` | nein | eingebaut (`5`) | Version der Datenschutzerklärung, der Piloten zustimmen, wenn sie sich anmelden oder etwas teilen. Der Standardtext umfasst Hintergrundprüfungen, den HR-Snapshot sowie Apps und Add-ons. Setze sie nur, wenn du diesen Text änderst, und dann auf eine höhere Zahl. Eine Zahl unter der eingebauten wird ignoriert. Piloten sehen die neue Version bei der nächsten Anmeldung. |
| `DISCORD_CLIENT_ID` | für Discord | nicht gesetzt | Application ID deiner Discord-App (Developer Portal → General Information). Der Discord-Abgleich ist nur an, wenn alle vier Einstellungen `DISCORD_*` unten gesetzt sind. |
| `DISCORD_CLIENT_SECRET` | für Discord | nicht gesetzt | OAuth2-Client-Secret dieser App. **Geheim.** |
| `DISCORD_BOT_TOKEN` | für Discord | nicht gesetzt | Das Bot-Token der App (Bot → Reset Token). **Geheim.** |
| `DISCORD_GUILD_ID` | für Discord | nicht gesetzt | ID deines Discord-Servers (Entwicklermodus an, Rechtsklick auf den Server → Server-ID kopieren). |
| `DISCORD_SET_NICKNAMES` | nein | `true` | `false` hindert Sovrel daran, die Server-Nicknames der Mitglieder auf den Namen ihres Mains zu setzen. |
| `AFFILIATION_INTERVAL_MINUTES` | nein | `60` | Wie oft Corporation und Allianz jedes Charakters neu geprüft werden, 60 bis 1440. CCP cacht diese Daten eine Stunde lang, niedrigere Werte würden also nicht helfen. Ein Pilot, der die Corporation verlässt, verliert den Zugriff innerhalb dieses Intervalls plus bis zu einer Stunde (die IT-Seite zeigt den schlimmsten Fall). Erhöhe es nur für sehr große Installationen. |
| `OIDC_AUTHORIZE_PER_MINUTE` | nein | `30` | Wie viele Anfragen an `/oauth/authorize` eine Client-IP pro Minute stellen darf. Getrennt vom Limit für die EVE-Anmeldung. 1 bis 10000. |
| `OIDC_TOKEN_PER_MINUTE` | nein | `120` | Wie viele Anfragen an `/oauth/token` und `/oauth/revoke` eine Client-ID von einer IP pro Minute stellen darf. 1 bis 10000. |
| `OIDC_TOKEN_IP_PER_MINUTE` | nein | `60` | Wie viele dieser Anfragen eine IP pro Minute stellen darf, egal welche Client-ID sie schickt. Verhindert, dass ein Aufrufer IDs durchwechselt, um bei jedem Versuch einen Passwort-Hash zu erzwingen. 1 bis 10000. |
| `OIDC_JWKS_PER_MINUTE` | nein | `60` | Wie viele Anfragen an `/oauth/jwks` eine Client-IP pro Minute stellen darf. 1 bis 10000. |
| `TELEMETRY_URL` | nein | der Empfänger des Projekts | Wohin der optionale tägliche Nutzungsbericht geht. `off` schaltet ihn für diese Installation ab, egal was der Schalter auf der IT-Seite sagt. Jeder andere Wert muss eine `https://`-URL ohne Benutzername oder Passwort sein, sonst startet Sovrel nicht. Nichts wird gesendet, bis ein Superadmin den Bericht einschaltet. Siehe [Telemetrie](Telemetry.md). |
| `UPDATE_CHECK` | nein | `on` | Alle sechs Stunden, und bei Refresh auf der IT-Seite, fragt Sovrel GitHub nach dem neuesten Sovrel-Release, und die IT-Seite sagt, wenn ein neueres da ist. Nichts über diese Installation wird gesendet. `off` schaltet es ab. Siehe [Telemetrie → Update-Prüfung](Telemetry.md#update-check). |
| `UPDATE_POLICY`, `UPDATE_WINDOW` | nein | `off`, jede Stunde | Docker Compose: automatische Updates, geschrieben von `update policy` des Installers. `off`, `patch` oder `all` und die Stunden in UTC, in denen sie laufen dürfen, zum Beispiel `03:00-05:00`. Siehe [Aktualisieren → Automatische Updates](Upgrading.md#automatic-updates). |
| `REPORTER_THRESHOLDS_FILE` | nein | nicht gesetzt | Optional. Pfad zu einer JSON-Datei mit den Schwellen der Hintergrundprüfungen. Setze sie stattdessen unter Admin → Hintergrundprüfungen. Siehe [Schwellen der Hintergrundprüfungen](#background-check-thresholds). |
| `REPORTER_THRESHOLD_*` | nein | nicht gesetzt | Optional. Eine Schwelle. Der Name ist `REPORTER_THRESHOLD_` plus der Schlüssel in Großbuchstaben, zum Beispiel `REPORTER_THRESHOLD_CORP_HOP_DAYS`. Eine Variable gewinnt über die Datei. Ein auf der Admin-Seite gespeicherter Wert gewinnt über beide. Leer heißt nicht gesetzt. |
| `BACKUP_DIR` | nein | `./backups` | Docker Compose: der Ordner, in den der Dienst `backup` die täglichen Datenbank-Backups schreibt. Die Dateien sind mit age verschlüsselt. Kopiere ihn vom Server weg. Siehe [Backups](Backups.md). |
| `BACKUP_HOUR` | nein | `3` | Docker Compose: die Stunde (UTC, 0 bis 23) des täglichen Backups. |
| `BACKUP_KEEP_DAYS` | nein | `14` | Docker Compose: tägliche Backups, die älter als so viele Tage sind, werden gelöscht; die drei neuesten bleiben immer. |
| `BACKUP_AGE_RECIPIENT`, `BACKUP_S3_*`, `OPS_DISCORD_WEBHOOK` | siehe englische Seite | | Verschlüsselung, optionale S3-Kopie und Discord. Alle Variablen: [Configuration.md](Configuration.md) und [Backups.md](Backups.md). |
| `RUST_LOG` | nein | `core_api=info,esi_engine=info,tower_http=info,sqlx=warn` | Detailgrad des Logs. Siehe [Betrieb → Logs](Server-Health.md#logs). |
| `SOVREL_IMAGE` | nein | das Image, das `docker-compose.yml` festlegt | Docker Compose: ein anderes Sovrel-Image, etwa ein eigener Build. Die Compose-Datei des Releases legt das signierte Image schon per Digest fest, die meisten Installationen lassen das also leer ([Installation → Die Images prüfen](Installation.md#check-the-images)). |
| `SOVREL_SETUP_TOKEN` | nein | — | Der einmalige Setup-Link `PUBLIC_URL/sso/setup?token=…`: die erste EVE-Anmeldung darüber wird Superadmin. 32 bis 128 Buchstaben, Ziffern, `-` oder `_`; der Installer schreibt einen. Er wirkt nicht mehr, sobald er benutzt wurde oder solange ein Superadmin existiert ([Installation, Schritt 5](Installation.md#5-become-superadmin-with-the-setup-link)). **Geheim**, bis er benutzt ist. |
| `COMPOSE_PROFILES` | nein | — | Liest Docker Compose selbst. `caddy` startet das eingebaute Caddy bei jedem `docker compose up`. |
| `POSTGRES_PASSWORD` | **ja** | — | Docker Compose: Passwort des Schema-Besitzers (`sovrel_owner`) des mitgelieferten PostgreSQL. Nur Buchstaben und Ziffern. Wirkt nur, wenn das Datenbank-Volume zum ersten Mal angelegt wird. **Geheim.** |
| `POSTGRES_APP_PASSWORD` | **ja** | — | Docker Compose: Passwort der Rolle, unter der Sovrel läuft (`sovrel_app`). Nur Buchstaben und Ziffern. Wirkt nur, wenn das Datenbank-Volume zum ersten Mal angelegt wird. **Geheim.** |
| `SOVREL_PORT` | nein | `8080` | Docker Compose: der Port auf `127.0.0.1`, unter dem Sovrel auf diesem Rechner veröffentlicht wird. |

## Schwellen der Hintergrundprüfungen

Der öffentliche Build hat keine Regeln eingeschaltet, Berichte bleiben also leer, bis ein Admin
welche hinzufügt. Baue Regeln, oder füge das optionale Startpaket hinzu, unter Admin →
Hintergrundprüfungen → Regeln. Das Startpaket bleibt aus, bis du es einschaltest. Pakete werden
als JSON importiert und exportiert. Die Schwellen setzt du auf derselben Seite. Es ist keine
Datei nötig.

Die Seite startet mit Werten, die eine typische Corporation nutzen kann. Ändere sie dort und
speichere. Der nächste Prüflauf benutzt, was du gespeichert hast.

Baue Erkennungsregeln unter Admin → Hintergrundprüfungen → Regeln. Es ist kein Code nötig.
Sie liegen als Daten in deiner Datenbank, und du musst sie nicht veröffentlichen. Siehe
[Entwicklung](Development.md#background-check-checks).

Das sind Startwerte zum Anpassen. Sie sind kein fertiges Setup für jede Corporation.

| Einstellung | Startwert |
|---|---|
| Mittlere Spende (`isk_medium_amount`) | 1.000.000.000 ISK |
| Feindliches Standing (`hostile_standing_max`) | -5 |
| Freundliches Standing (`friendly_standing_min`) | +5 |
| Fenster für feindliche Mails (`hostile_mail_days`) | 90 Tage |
| Berichtsfenster für Mitglieder (`member_report_days`) | 90 Tage |
| Hintergrund bei Bewerbern (`applicant_background_days`) | 365 Tage |
| Corporationsprung (`corp_hop_days`) | 30 Tage |
| Abrufpaket (`lookup_batch`) | 100 Charaktere |
| Abruf erneut (`lookup_refresh_days`) | 7 Tage |
| Corporationshaufen (`corp_cluster_min_characters`) | 3 Charaktere |

Eine Spende ab dem mittleren Betrag gilt als Medium. Standings gehen von -10 bis 10. Bei oder
unter der feindlichen Linie gilt als feindlich, bei oder über der freundlichen Linie als
freundlich. Bei Mitgliedern nutzen Bericht und Mail-Prüfung die Fenster oben. Bewerber werden
auf alles geprüft, und ältere Punkte stehen als Hintergrund. Ein Aufenthalt kürzer als die
Sprungdauer gilt als Sprung. Abrufpaket und Abstand steuern, wie schnell öffentliche Daten zu
fremden Charakteren nachgeladen werden. Ein Haufen ist so viele fremde Charaktere in einer
Corporation.

Ein auf der Seite gespeicherter Wert gewinnt über eine Umgebungsvariable. Eine
Umgebungsvariable gewinnt über die Datei. Die Datei gewinnt über den Startwert. Eine kaputte
Datei oder Variable verhindert weiterhin, dass Sovrel startet.

<details>
<summary>Erweitert: Konfiguration als Code</summary>

Nutze das, wenn die Zahlen in einer Datei oder in der Umgebung stehen sollen, nicht nur auf
der Seite. Datei und `.env` bleiben außerhalb von Git.

**Eine JSON-Datei** außerhalb des Repositorys, benannt durch `REPORTER_THRESHOLDS_FILE`. Mit
Compose hängst du die Datei in den Container (ein Volume in `docker-compose.override.yml`) und
setzt die Variable auf diesen Pfad im Container. Die Datei ist ein Objekt aus Schwellenname und
Zahl. Schlüssel, die du weglässt, bleiben auf dem Startwert, außer die Seite hat den Schlüssel
gespeichert. Ein unbekannter Schlüssel oder eine Zahl außerhalb des Bereichs verhindert, dass
Sovrel startet.

```json
{
  "isk_medium_amount": 500000000,
  "corp_hop_days": 14
}
```

**Umgebungsvariablen**, eine pro Schlüssel: `REPORTER_THRESHOLD_` plus der Schlüssel in
Großbuchstaben. `REPORTER_THRESHOLD_CORP_HOP_DAYS=14`. Steht derselbe Schlüssel in der Datei und
in einer Variable, gewinnt die Variable. Standings liegen zwischen -10 und 10. Jede andere
Schwelle ist null oder größer.

Die Schlüssel sind `isk_medium_amount`, `hostile_standing_max`, `friendly_standing_min`,
`hostile_mail_days`, `member_report_days`, `applicant_background_days`, `corp_hop_days`,
`lookup_batch`, `lookup_refresh_days` und `corp_cluster_min_characters`.

</details>

## Übliche Setups

Diese kommen in `.env`, zusätzlich zu den Einstellungen, die jede Installation braucht
([Installation, Schritt 2](Installation.md#2-run-the-installer)).

**Lokaler Test auf deinem eigenen PC**

```ini
PUBLIC_URL=http://localhost:8080
```

Öffne immer `http://localhost:8080`, nicht `http://127.0.0.1:8080`. Browser behandeln das als
verschiedene Sites, die Anmeldung geht also kaputt, wenn du sie mischst.

**Eingebautes Caddy** (`docker compose --profile caddy up -d`)

```ini
PUBLIC_URL=https://auth.example.com
TRUST_CLOUDFLARE_IPS=false
```

**Cloudflare Tunnel** (der Dienst `cloudflared`)

```ini
PUBLIC_URL=https://auth.example.com
TRUST_CLOUDFLARE_IPS=true
CLOUDFLARE_TUNNEL_TOKEN=<connector token>
```

Compose vertraut Caddy und dem Connector bereits, keiner von beiden braucht also
`TRUSTED_PROXIES`.

**Ein Reverse Proxy, den du schon betreibst:** setze `PUBLIC_URL` und die Adresse des Proxys in
`TRUSTED_PROXIES_EXTRA`, wie unter
[Installation, Option C](Installation.md#option-c-a-reverse-proxy-you-already-run).

## Discord

1. Erstelle im [Discord Developer Portal](https://discord.com/developers/applications) eine
   Anwendung. Füge unter **OAuth2 → Redirects** `PUBLIC_URL/discord/callback` hinzu
   (zum Beispiel `https://auth.example.com/discord/callback`).
2. Setze unter **Bot** das Token zurück und kopiere es. Privilegierte Intents sind nicht nötig.
3. Trag die vier Einstellungen `DISCORD_*` in `.env` ein und führe `docker compose up -d` aus.
4. Öffne **Admin → Zugriffskontrolle**. Wenn der Bot noch nicht auf deinem Server ist, hat das
   Banner dort einen Link **Invite the bot** mit den richtigen Berechtigungen (Rollen verwalten,
   Nicknames verwalten, Einladung erstellen).
5. In Discord unter **Servereinstellungen → Rollen**: Zieh die Rolle des Bots **über** jede
   Rolle, die Sovrel vergeben soll. Rollen darüber erscheinen in Sovrel als „(above the bot's
   role)“ und können nicht gewählt werden.
6. Wähle in der Zugriffskontrolle eine Discord-Rolle für einen State oder eine Gruppe. Piloten
   verknüpfen ihr Konto unter **Verbundene Dienste**.

Sovrel fügt nur die Rollen hinzu oder entfernt sie, die du einem State oder einer Gruppe
zugeordnet hast; andere Rollen der Mitglieder bleiben unberührt. Ein Bot kann nie den Nickname
des Server-Besitzers ändern, der Besitzer sieht also „Nickname not set“; das ist harmlos.

## Mit Sovrel anmelden (OIDC)

Dafür gibt es keine zusätzliche Einstellung. Der Issuer, den andere Apps nutzen, ist
`PUBLIC_URL`. Signaturschlüssel erzeugt Sovrel selbst und versiegelt sie mit
`VAULT_MASTER_KEYS`; geht dieser Schlüssel verloren, kann Sovrel keine ID-Tokens mehr signieren,
bis du den Signaturschlüssel unter **Admin → OIDC-Clients** wechselst (wofür der gerade laufende
Vault-Schlüssel nötig ist).

Registriere jede App unter **Admin → OIDC-Clients**. Die Schritte und ein Beispiel-Client stehen
unter [Betrieb → OIDC-Clients](Access-Control.md#oidc-clients-sign-in-with-sovrel).

## Deine Einstellungen prüfen

Melde dich als Superadmin an und öffne **Admin → IT**. Dort stehen die öffentliche
URL, der Callback, den Sovrel erwartet, das importierte Release der statischen Daten und wie
Sovrel deine Verbindung sieht: Client-IP, Protokoll und ob dein Proxy vertrauenswürdig ist. Es
warnt auch vor häufigen Fehlern. Jede Warnung wird unter
[Fehlerbehebung → Warnungen auf der IT-Seite](Troubleshooting.md#it-page-warnings)
erklärt.

Das Server-Log gibt nie Geheimnisse aus. Beim Start schreibt es die EVE-Client-ID ins Log, nie
das Secret.
