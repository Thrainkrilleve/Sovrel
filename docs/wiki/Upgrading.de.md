<!-- Übersetzung von Upgrading.md. Entwurf, noch nicht von Muttersprachlern geprüft. -->

# Aktualisieren

Eine Installation auf ein neues Sovrel-Release bringen. Ein neues PostgreSQL-Major hat eigene Schritte.

## Upgrades

Vor jedem Upgrade:

1. Lies die Release Notes auf der [Release-Seite](https://github.com/Thrainkrilleve/Sovrel/releases)
   auf neue Einstellungen.
2. Mach ein Datenbank-Backup: `docker compose exec backup sh /usr/local/bin/backup.sh now`.

Dann checke das neue Release aus, damit die Compose-Datei zum Image passt:

```bash
cd Sovrel
git fetch --tags
git checkout <release>       # the tag you're moving to, from the releases page
```

Prüfe das neue Tag mit `cosign verify` wie in
[Installation, Schritt 2](Installation.md#2-get-sovrel-and-check-the-image), trage den neuen Digest in
`SOVREL_IMAGE` in der `.env` ein und dann:

```bash
docker compose pull
docker compose up -d
```

Häng bei beiden `--profile caddy` an, wenn du das eingebaute Caddy nutzt. `docker compose up -d` baut
außerdem das kleine `cloudflared`-Image neu, wenn sich seine Version ändert.

Datenbankänderungen werden beim Start der neuen Version automatisch angewendet („migrations verified“ in
`docker compose logs sovrel`).

Für ein Rollback spielst du das vor dem Upgrade gemachte Backup zurück und gehst zum vorherigen Release
zurück (sein Tag und sein Digest in `SOVREL_IMAGE`). Neuere Datenbankänderungen werden nicht automatisch
rückgängig gemacht, ein Backup ist also der einzige Weg zurück.

Das Release, das `cloudflared` in einem eigenen Container betreibt, verwendet `172.31.250.0/24` für das
Edge-Netz. Eine Installation, die noch das alte Netz `<project>_sovrel` auf diesem Subnetz hat, scheitert bei
`docker compose up` mit `Pool overlaps with other one on this address space`. Führe
`docker compose down` aus, dann `docker network rm <project>_sovrel`, dann `docker compose up -d`.
Mit dem Projektnamen aus dieser Compose-Datei heißt das Netz `sovrel_sovrel`. Der Dienst des öffentlichen
Hostnamens muss `http://sovrel:8080` sein; siehe
[Installation, Option A](Installation.md#option-a-cloudflare-tunnel-no-open-ports).

> **Bearbeite niemals Dateien in `migrations/`.** Sovrel vergleicht jede Datei Byte für Byte mit dem, was
> bereits angewendet wurde. Das Release-Image bringt seine eigene Kopie mit, das betrifft also nur ein Image,
> das aus einem veränderten Checkout gebaut wurde. Siehe
> [Fehlerbehebung → migration was modified](Troubleshooting.md#migration--was-previously-applied-but-has-been-modified).

### PostgreSQL upgraden

Kleinere PostgreSQL-Releases (18.7 auf 18.8) kommen mit Sovrel-Releases und brauchen nichts von dir. Eine
neue Hauptversion (17 auf 18) kann die Daten der alten nicht lesen. Das Release, das auf eine neue wechselt,
sagt das deshalb in seinen Notes, und die Datenbank muss mit `scripts/upgrade-postgres.sh` umgezogen werden,
bevor der Stack startet. Das Skript exportiert die Datenbank mit der alten Hauptversion, legt die alten Daten
im selben Volume beiseite, spielt sie in die neue Hauptversion ein, prüft, dass jede Tabelle gleich viele
Zeilen hat, startet Sovrel und macht ein erstes Backup. Es läuft unter Linux und unter Windows aus einer
WSL-Shell (Docker Desktop nutzt ohnehin WSL 2).

1. Checke das neue Release aus und setze sein `SOVREL_IMAGE` wie oben. **Führe
   `docker compose up` noch nicht aus.**
2. Schau dir an, was das Skript tun wird. Es ändert nichts:

    ```bash
    scripts/upgrade-postgres.sh check
    ```

3. Führe es aus. Sovrel ist während des ganzen Laufs nicht erreichbar, bei den meisten Allianzen ein bis zwei
   Minuten. Es braucht freien Speicher in doppelter Größe der Datenbank und startet ohne ihn gar nicht erst:

    ```bash
    scripts/upgrade-postgres.sh run
    ```

    Schlägt etwas fehl, bevor Sovrel läuft und gesund ist, legt das Skript die alten Daten zurück und
    sagt das. Checke dein vorheriges Release aus und führe `docker compose up -d` aus, um wie bisher weiterzumachen.

4. Starte den Rest des Stacks: `docker compose up -d` (häng `--profile caddy` an, wenn du es nutzt).

Stell den Befehlen `sudo` voran, wenn dein Benutzer `docker` nicht ohne ausführen darf.

Hast du das neue Release gestartet, bevor du das Skript ausgeführt hast, startet der `postgres`-Container
immer wieder neu mit `Error: in 18+, these Docker images are configured to store database data in
a format which is compatible with "pg_ctlcluster"`. Das ist das Image, das sich weigert, auf alten Daten zu
starten, und es geht nichts verloren. Führe das Skript aus.

**Zurückrollen.** Die alten Daten bleiben im Volume, bis du sie löschst. Um zurückzugehen:

```bash
scripts/upgrade-postgres.sh rollback --yes
git checkout v0.4.0             # the release you came from, and its SOVREL_IMAGE
docker compose up -d
```

Ein Rollback verliert alles, was seit dem Upgrade geschrieben wurde. Das Skript speichert diese Datenbank
vorher als Dump im Backup-Ordner (`sovrel-pg18-before-rollback-….dump`), aber der Dump einer neueren
Hauptversion lässt sich nicht einfach so in die ältere laden.

**Platz freigeben.** Wenn Sovrel eine Weile gut auf der neuen Hauptversion gelaufen ist, lösch die alten
Daten mit `scripts/upgrade-postgres.sh forget-old --yes`. Danach geht es nur noch über die Wiederherstellung
eines Dumps zurück.
