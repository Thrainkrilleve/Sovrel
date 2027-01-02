<!-- Übersetzung von Requirements.md (Entwurf, noch nicht von Muttersprachlern geprüft). Bei Änderungen an Requirements.md bitte hier nachziehen. -->

# Voraussetzungen

## Server

Sovrel läuft in Docker oder ohne Docker unter Debian, Ubuntu oder Windows Server. Docker ist der Standard
([was du wählen solltest](Installation.md)).

| | Docker | [Linux ohne Docker](Linux.md) (Vorschau) | [Windows ohne Docker](Windows.md) (Vorschau) |
|---|---|---|---|
| System | 64-Bit-Linux mit Docker Engine oder Docker Desktop, oder Windows mit Docker Desktop (WSL 2). Empfohlen: Ubuntu 24.04 oder 26.04, dort testen wir | Debian 12 oder 13, Ubuntu 24.04 oder 26.04 | Windows Server 2022 oder 2025 |
| Prozessor | `amd64` oder `arm64` | `amd64` oder `arm64` | x64 |
| Vorher installieren | Docker mit Compose v2.24 oder neuer (`docker compose version`). Vor 2.23.1 kann Compose den eingebetteten `configs:`-Eintrag der Compose-Datei nicht lesen. | Nichts | Nichts |
| Was das Setup hinzufügt | Nichts außerhalb von Docker: Sovrel, PostgreSQL 18, der Backup-Dienst und HTTPS sind Container | PostgreSQL 18 und, wenn du sie wählst, Caddy oder `cloudflared`, aus den Paketquellen der Hersteller | PostgreSQL 18 und, wenn du sie wählst, Caddy oder `cloudflared` |

### Was wir getestet haben

Sovrel wird von einer Person gepflegt, daher ist die Liste der Systeme kurz, auf denen es
vollständig installiert und getestet wurde. Was unter „Nicht getestet“ steht, funktioniert
vielleicht, aber wir wissen es nicht. Wenn du eines davon ausprobierst, sag uns bitte auf
[Discord](https://discord.gg/SpJGhxCha2), wie es lief.

| | Getestet | Nicht getestet |
|---|---|---|
| Docker | Ubuntu 24.04 und 26.04 auf `amd64` | Debian und andere Linux-Systeme. Windows mit Docker Desktop, das nur beim Entwickeln von Sovrel benutzt wurde. `arm64`: Die Images werden für jedes Release gebaut, aber keine Installation darauf wurde getestet |
| Linux ohne Docker | Debian 12 und 13, Ubuntu 24.04 und 26.04 auf `amd64`. Debian 13 auf `arm64` | Die anderen drei auf `arm64`: Das Programm startet dort, aber eine volle Installation wurde nicht getestet. Andere auf Debian basierende Systeme |
| Windows ohne Docker | Windows Server 2022 und 2025 | Windows 11 und Windows 10 22H2 |
| Umzug von Docker zu einer Installation ohne Docker | Backup und Wiederherstellung, auf jeder Art von Installation für sich | Der ganze Umzug von der einen zur anderen |

### Größe

Das sind Schätzungen; wie viele Piloten eine Größe trägt, haben wir nicht gemessen. Sie gelten für
alle drei:

| | Minimum | Empfohlen |
|---|---|---|
| CPU / RAM | 1 vCPU / 1 GB (plus was PostgreSQL braucht) | 2 vCPU / 4 GB |
| Festplatte | 2 GB frei, oder 3 GB unter Windows ohne Docker (die Datenbank ist nach dem Import der statischen Daten etwa 20 MB groß und wächst mit den Piloten), plus Platz für die täglichen Backups | 20 GB SSD |

Mit Docker gilt: Jedes Image, das Compose ausführt, ist veröffentlicht und signiert: Sovrel, der Backup-Dienst
(PostgreSQL-Werkzeuge plus `age` und das eigene Backup-Programm) und der Connector `cloudflared`. Auf dem Server
wird nichts kompiliert oder gebaut. Ein git-Checkout des Repositorys baut stattdessen das Backup-
und das Connector-Image lokal ([Installation → Aus einem git-Checkout](Installation.md#from-a-git-checkout)). Wie du Sovrel selbst baust, um am Code zu arbeiten, steht unter [Entwicklung](Development.md).

## Netzwerk

**Eingehend:** eine HTTPS-Adresse, die deine Piloten erreichen, zum Beispiel
`https://auth.example.com`. Sovrel selbst lauscht auf einfachem HTTP (standardmäßig Port 8080)
hinter einem Reverse Proxy oder Tunnel, der HTTPS übernimmt. Siehe
[Installation, Schritt 4](Installation.md#4-put-it-behind-https).

**Ausgehend** (HTTPS, Port 443) vom Server zu:

| Host | Wofür |
|---|---|
| `login.eveonline.com` | Anmeldung über EVE SSO und Signaturschlüssel |
| `esi.evetech.net` | Alles, was Sovrel aus EVE liest: Namen, Corporations und was Piloten teilen |
| `sde.evetech.net` | Die statischen Daten von CCP (Items, Systeme, Regionen) beim Start und alle 6 Stunden |
| `www.cloudflare.com` | Nur mit `TRUST_CLOUDFLARE_IPS=true`: tägliche Aktualisierung der IP-Bereiche von Cloudflare |
| `discord.com` | Nur mit der Discord-Integration: Konten verknüpfen, Rollen und Nicknames |
| Das Tunnel-Netzwerk von Cloudflare | Nur mit dem Cloudflare Tunnel (Dienst `cloudflared`; ausgehend Port 7844, oder 443 als Ausweichlösung) |
| `ghcr.io` | Mit Docker: um die signierten Images zu laden: den Installer, Sovrel, den Backup-Dienst und den Connector |
| Docker Hub (`registry-1.docker.io`) | Mit Docker: um die Images von PostgreSQL und Caddy zu laden |
| `github.com` | Ohne Docker: um die Releases von Sovrel zu laden. Unter Windows auch Caddy und `cloudflared` |
| `apt.postgresql.org`, `dl.cloudsmith.io`, `pkg.cloudflare.com` | Linux ohne Docker: die Pakete von PostgreSQL, Caddy und `cloudflared` |
| `get.enterprisedb.com` | Windows ohne Docker: das Installationsprogramm von PostgreSQL |
| `api.cloudflare.com` | Nur beim Anlegen, Ändern oder Entfernen des Tunnels unter Admin → Tunnel |
| `api.github.com` | Alle sechs Stunden die Prüfung auf ein neueres Sovrel-Release, außer mit `UPDATE_CHECK=off` (siehe [Telemetrie](Telemetry.md#update-check)) |
| Der Telemetrie-Empfänger | Nur wenn ein Superadmin den täglichen Nutzungsbericht einschaltet (siehe [Telemetrie](Telemetry.md)) |

Die Browser der Piloten laden außerdem Porträts und Logos von `images.evetech.net`.

## Konten, die du brauchst

- Eine **EVE-Online-Entwickleranwendung** unter <https://developers.eveonline.com> (kostenlos;
  jedes EVE-Konto kann eine anlegen). Siehe
  [Installation, Schritt 1](Installation.md#1-register-an-eve-application).
- Ein **Domainname** für die öffentliche Adresse (empfohlen; für HTTPS erforderlich).
