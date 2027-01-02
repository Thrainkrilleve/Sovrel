<!-- Übersetzung von Operations.md (Entwurf, noch nicht von Muttersprachlern geprüft). Bei Änderungen an Operations.md bitte hier nachziehen. -->

# Betrieb

Der laufende Betrieb einer Sovrel-Installation. Eine gesunde Installation ist ein signiertes Release, PostgreSQL, ein nächtliches verschlüsseltes Backup und Admin → IT ohne Warnungen. Upgrades, Schlüsselwechsel und Wiederherstellungen sind Befehle auf dem Server. Die Webseite liest nur; sie führt sie nicht aus.

Jede Überschrift sagt, wofür der Teil da ist. Die Schritte stehen auf der verlinkten Seite. Die Überschriften bleiben, damit ältere Links weiter aufgehen. `<release>` in einem Upgrade-Befehl ist der Tag auf der [Release-Seite](https://github.com/Thrainkrilleve/Sovrel/releases). Diese Seiten beschreiben `main`; ein Hinweis markiert, was noch nicht im letzten Release ist.

## Ohne Docker

Viele Seiten hier zeigen Docker-Befehle. Auf einer Installation ohne Docker nimmst du stattdessen
diese. Unter Windows führst du sie in einer als Administrator geöffneten PowerShell aus.
Die Dateien liegen unter Linux in `/etc/sovrel/` und unter Windows in `C:\ProgramData\Sovrel\`.

| Mit Docker | Unter Linux | Unter Windows |
|---|---|---|
| Eine Einstellung in `.env` ändern, dann `docker compose up -d` | In `sovrel.env` ändern, dann `sudo systemctl restart sovrel` | In `sovrel.env` ändern, dann `Restart-Service Sovrel` |
| Ein Geheimnis in `.env` ändern, etwa den Vault-Schlüssel | Seine Datei in `credentials/` ändern, dann genauso neu starten | Seine Datei in `credentials\sovrel\` ändern, dann genauso neu starten |
| `BACKUP_S3_*` und `OPS_DISCORD_WEBHOOK` in `.env` | In `backup.env` | In `backup.env`, dann `Restart-Service SovrelBackup` |
| `docker compose exec sovrel core-api …` | `sudo sovrel …` | `sovrel …` |
| `docker compose ps` | `sudo sovrel status` | `sovrel status` |
| `docker compose logs sovrel` | `sudo sovrel logs` | `sovrel logs` |
| `docker compose logs backup` oder `cloudflared` | `sudo sovrel logs --backup` oder `--tunnel` | `sovrel logs --backup` oder `--tunnel` |
| `docker compose exec backup backup.sh now` | `sudo sovrel backup` | `sovrel backup` |
| `docker compose restart cloudflared` | `sudo systemctl restart sovrel-cloudflared` | `Restart-Service SovrelTunnel` |
| `update`, `rollback`, `restore` und `doctor` des Installers | `sudo sovrel update` und so weiter | `sovrel update` und so weiter |

Die öffentliche Adresse, HTTPS, den Port und die EVE-Anwendung änderst du mit `sovrel setup` statt in
einer Datei, damit alles mitzieht, was davon abhängt: [Linux](Linux.md#changing-a-setting),
[Windows](Windows.md#changing-a-setting).

## Upgrades

Steht jetzt hier: [Upgrades](Upgrading.md#upgrading).

## Backups

Steht jetzt hier: [Backups](Backups.md#what-a-backup-is).

## Den Vault-Schlüssel rotieren

Steht jetzt hier: [Den Vault-Schlüssel rotieren](Keys.md#rotating-the-vault-key).

## Das EVE-Secret rotieren

Steht jetzt hier: [Das EVE-Secret rotieren](Keys.md#rotating-the-eve-secret).

## Logs

Steht jetzt hier: [Logs](Server-Health.md#logs).

## Zustandsprüfungen

Steht jetzt hier: [Zustandsprüfungen](Server-Health.md#health-checks).

### Die IT-Seite

Steht jetzt hier: [Die IT-Seite](Server-Health.md#the-it-page).

## Hintergrundaufgaben

Steht jetzt hier: [Hintergrundaufgaben](Background.md#background-behaviour).

## Anmelde-Ratenbegrenzung

Steht jetzt hier: [Anmelde-Ratenbegrenzung](Background.md#sign-in-rate-limit).

## Einwilligung und Pilotendaten

Steht jetzt hier: [Einwilligung und Pilotendaten](Background.md#consent-and-pilot-data).

## Organisation (Koalition, Allianzen, Corporations)

Steht jetzt hier: [Organisation (Koalition, Allianzen, Corporations)](Organisation.md#organisation-coalition-alliances-corporations).

### Kontoübersicht

Steht jetzt hier: [Kontoübersicht](Organisation.md#account-overview).

### Charakterseiten

Steht jetzt hier: [Charakterseiten](Organisation.md#character-pages).

### Mitglieder und Compliance

Steht jetzt hier: [Mitglieder und Compliance](Organisation.md#members-and-compliance).

### Aufgestiegen

Steht jetzt hier: [Aufgestiegen](Organisation.md#ascended).

### Hintergrundprüfungen, Berichte und HR

Berichte für Leiter und HR. Der öffentliche Build hat keine Regeln eingeschaltet, Berichte bleiben also leer, bis ein Admin welche baut oder das optionale Startpaket unter Admin → Hintergrundprüfungen → Regeln hinzufügt. Das Startpaket bleibt aus, bis du es einschaltest. Pakete werden als JSON importiert und exportiert. [Hintergrundprüfungen, Berichte und HR](Organisation.md#background-checks-reports-and-hr).

### Rekrutierung und Bewerbungen

Steht jetzt hier: [Rekrutierung und Bewerbungen](Organisation.md#recruitment-and-applications).

### Corporation-Wallets

Steht jetzt hier: [Corporation-Wallets](Organisation.md#corporation-wallets).

### Strukturen

Steht jetzt hier: [Strukturen](Organisation.md#structures).

### Timer-Board

Steht jetzt hier: [Timer-Board](Organisation.md#timer-board).

### Flotten und PAPs

Steht jetzt hier: [Flotten und PAPs](Organisation.md#fleets-and-paps).

### Doktrinen und Fittings

Steht jetzt hier: [Doktrinen und Fittings](Organisation.md#doctrines-and-fittings).

### Schiffsersatz (SRP)

Steht jetzt hier: [Schiffsersatz (SRP)](Organisation.md#ship-replacement-srp).

### Buyback

Steht jetzt hier: [Buyback](Organisation.md#buyback).

### Holding-Corporations

Steht jetzt hier: [Holding-Corporations](Organisation.md#holding-corporations).

### Startseiten

Steht jetzt hier: [Startseiten](Organisation.md#home-pages).

## Import aus Alliance Auth

Steht jetzt hier: [Import aus Alliance Auth](Alliance-Auth.md).

## Gäste

Steht jetzt hier: [Gäste](Access-Control.md#guests).

## Intelligente Gruppen

Steht jetzt hier: [Intelligente Gruppen](Access-Control.md#smart-groups).

## OIDC-Clients (Mit Sovrel anmelden)

Steht jetzt hier: [OIDC-Clients (Mit Sovrel anmelden)](Access-Control.md#oidc-clients-sign-in-with-sovrel).

## Add-ons

Steht jetzt hier: [Add-ons](Add-ons.md#add-ons).

### Installieren

Steht jetzt hier: [Installieren](Add-ons.md#installing).

### Betrieb von Add-ons

Steht jetzt hier: [Betrieb von Add-ons](Add-ons.md#running).

### Selbst eins schreiben

Steht jetzt hier: [Selbst eins schreiben](Add-ons.md#writing-one).

## Zugriffskontrolle

Steht jetzt hier: [Zugriffskontrolle](Access-Control.md#access-control).

## Benutzer

Steht jetzt hier: [Benutzer](Access-Control.md#users).

## Audit-Log

Steht jetzt hier: [Audit-Log](Access-Control.md#audit-log).

## Admin-MFA (Passkeys und Authenticator-App)

Steht jetzt hier: [Admin-MFA (Passkeys und Authenticator-App)](Admin-MFA.md#admin-mfa-passkeys-and-authenticator-app).

## Lokales Admin-Konto

Steht jetzt hier: [Lokales Admin-Konto](Local-Admin.md#local-admin-account).

## Tunnel

Steht jetzt hier: [Tunnel](Tunnel.md#tunnel).

## Notfall-Widerruf

Steht jetzt hier: [Notfall-Widerruf](Emergency.md#emergency-revoke).
