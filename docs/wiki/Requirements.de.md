<!-- Übersetzung von Requirements.md (Entwurf, noch nicht von Muttersprachlern geprüft). Bei Änderungen an Requirements.md bitte hier nachziehen. -->

# Voraussetzungen

## Server

Sovrel läuft in Docker. Docker Compose startet Sovrel, PostgreSQL 18 und den Backup-Dienst für
dich, es gibt also sonst nichts zu installieren.


**Linux ohne Docker (Vorschau):** Debian 12 oder 13 oder Ubuntu 24.04 oder 26.04, auf `amd64`
oder `arm64`, in einer virtuellen Maschine oder auf einem echten Server. Das Setup installiert
PostgreSQL 18 und, wenn du sie wählst, Caddy oder `cloudflared` aus den Paketquellen der
Hersteller. Speicher, Platte und Netzwerk wie unten, nur ohne Docker. Siehe
[Linux ohne Docker](Linux.md).

**Windows ohne Docker (Vorschau):** Windows Server 2022 oder 2025, Windows 11 oder Windows 10
22H2, auf x64. Das Setup installiert PostgreSQL 18 und, wenn du sie wählst, Caddy oder
`cloudflared`. Speicher und Netzwerk wie unten, nur ohne Docker; halte 20 GB Platz frei. Siehe
[Windows ohne Docker](Windows.md).

| | Minimum | Empfohlen |
|---|---|---|
| Betriebssystem | 64-Bit-Linux mit Docker Engine oder Docker Desktop; Windows 10/11 mit Docker Desktop (WSL 2) | Linux (Debian/Ubuntu LTS) |
| Docker | Docker Compose v2.24 oder neuer (`docker compose version`). Vor 2.23.1 kann Compose den eingebetteten `configs:`-Eintrag der Compose-Datei nicht lesen. | Das neueste Docker-Release |
| Architektur | `amd64` oder `arm64` (das Release-Image wird für beide gebaut) | |
| CPU / RAM | 1 vCPU / 1 GB (plus was PostgreSQL braucht) | 2 vCPU / 4 GB |
| Festplatte | 2 GB frei (die Datenbank ist nach dem Import der statischen Daten etwa 20 MB groß und wächst mit den Piloten), plus Platz für die täglichen Backups | 20 GB SSD |

Jedes Image, das Compose ausführt, ist veröffentlicht und signiert: Sovrel, der Backup-Dienst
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
| `esi.evetech.net` | Zugehörigkeit und Namen von Charakteren, später alle ESI-Daten |
| `sde.evetech.net` | Die statischen Daten von CCP (Items, Systeme, Regionen) beim Start und alle 6 Stunden |
| `www.cloudflare.com` | Nur mit `TRUST_CLOUDFLARE_IPS=true`: tägliche Aktualisierung der IP-Bereiche von Cloudflare |
| `discord.com` | Nur mit der Discord-Integration: Konten verknüpfen, Rollen und Nicknames |
| Das Tunnel-Netzwerk von Cloudflare | Nur mit dem Cloudflare Tunnel (Dienst `cloudflared`; ausgehend Port 7844, oder 443 als Ausweichlösung) |
| `ghcr.io` | Um die signierten Images zu laden: den Installer, Sovrel, den Backup-Dienst und den Connector |
| Docker Hub (`registry-1.docker.io`) | Um die Images von PostgreSQL und Caddy zu laden |
| `api.cloudflare.com` | Nur beim Anlegen, Ändern oder Entfernen des Tunnels unter Admin → Tunnel |
| `api.github.com` | Tägliche Prüfung auf ein neueres Sovrel-Release, außer mit `UPDATE_CHECK=off` (siehe [Telemetrie](Telemetry.md#update-check)) |
| Der Telemetrie-Empfänger | Nur wenn ein Superadmin den täglichen Nutzungsbericht einschaltet (siehe [Telemetrie](Telemetry.md)) |

Die Browser der Piloten laden außerdem Porträts und Logos von `images.evetech.net`.

## Konten, die du brauchst

- Eine **EVE-Online-Entwickleranwendung** unter <https://developers.eveonline.com> (kostenlos;
  jedes EVE-Konto kann eine anlegen). Siehe
  [Installation, Schritt 1](Installation.md#1-register-an-eve-application).
- Ein **Domainname** für die öffentliche Adresse (empfohlen; für HTTPS erforderlich).
