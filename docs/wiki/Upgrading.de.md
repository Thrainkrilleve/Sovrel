<!-- Übersetzung von Upgrading.md. Entwurf, noch nicht von Muttersprachlern geprüft. -->

# Aktualisieren

Eine Installation auf ein neues Sovrel-Release bringen.

## Upgrades

Drei Befehle, in dem Ordner, den der Installer geschrieben hat. Lies vorher die Release Notes auf
der [Release-Seite](https://github.com/Thrainkrilleve/Sovrel/releases).

1. Mach ein Backup:

    ```bash
    docker compose exec backup backup.sh now
    ```

2. Führe den Installer des neuen Releases mit `upgrade` aus (dieselbe Zeile in bash und PowerShell):

    ```bash
    docker run --rm -it -v "${PWD}:/work" ghcr.io/thrainkrilleve/sovrel-installer:<release> upgrade
    ```

    Er schreibt die neue `docker-compose.yml` (die alte wird zu `docker-compose.yml.bak`) und
    listet jede neue Einstellung mit ihrem Zweck auf. Er fragt nach jeder neuen Einstellung, die
    einen Wert von dir braucht. Wenn die `.env` `SOVREL_IMAGE` setzt, fragt er, ob du es behalten
    willst, denn ein alter Pin hält Sovrel auf der alten Version. Bei einer Installation ohne
    Backup-Schlüssel bietet er an, einen zu erzeugen.

3. Ziehen und starten:

    ```bash
    docker compose pull
    docker compose up -d
    ```

Datenbankänderungen werden beim Start der neuen Version angewendet („migrations verified“ in
`docker compose logs sovrel`). Prüf danach **Admin → IT**.

**Bleib im selben Ordner.** Das Datenbank-Volume wird aus jedem Ordner gefunden, weil der
Projektname fest ist (`name: sovrel`). Backups landen aber in `./backups` neben der Compose-Datei,
außer `BACKUP_DIR` sagt etwas anderes. In einem neuen Ordner blieben die alten Backups zurück, und
die IT-Seite zeigte keine.

**Für ein Rollback** spielst du das Backup aus Schritt 1 zurück und führst den Installer des
vorherigen Releases mit `upgrade` aus. Neuere Datenbankänderungen werden nicht automatisch
rückgängig gemacht, das Backup ist also der einzige Weg zurück.

Das ist eine Übergangslösung. Nichts hier prüft danach den Zustand oder rollt von selbst zurück.
Das wird die Aufgabe eines Befehls `sovrel update` auf dem Server, der diese Schritte für dich
ausführt.

### Eine Installation als git-Checkout

Vor dem Installer waren Installationen ein Klon des Repositorys. Entweder aktualisierst du weiter
mit git:

```bash
git pull            # or: git fetch --tags && git checkout <release>
docker compose up -d --build
```

oder du ziehst auf den Installer um. `upgrade` verweigert die Arbeit in einem Checkout, weil das
Überschreiben der versionierten `docker-compose.yml` das nächste `git pull` scheitern ließe. Zum
Umziehen:

1. Mach ein Backup (Schritt 1 oben).
2. Leg einen neuen, leeren Ordner an und kopier die `.env` hinein. Wenn der Checkout eine
   `docker-compose.override.yml` hat, kopier die auch.
3. Trag in der neuen `.env` `BACKUP_DIR=` mit dem vollen Pfad des `backups`-Ordners im Checkout
   ein, damit die alten Backups in Gebrauch bleiben.
4. Führ im neuen Ordner die Schritte 2 und 3 oben aus. Nutz danach den Checkout-Ordner nicht mehr
   für `docker compose`-Befehle.

Eine `docker-compose.override.yml`, die Sovrel baut, braucht eine eigene `image:`-Zeile
([Installation](Installation.md#building-sovrel-yourself)).

> **Bearbeite niemals Dateien in `migrations/`.** Sovrel vergleicht jede Datei Byte für Byte mit dem, was
> bereits angewendet wurde. Das Release-Image bringt seine eigene Kopie mit, das betrifft also nur ein Image,
> das aus einem veränderten Checkout gebaut wurde. Siehe
> [Fehlerbehebung → migration was modified](Troubleshooting.md#migration--was-previously-applied-but-has-been-modified).

### Upgrade auf 0.6.0 und 0.6.1

Von 0.5.x (0.5.1 oder 0.5.0). Es gibt keinen PostgreSQL-Upgrade-Schritt. Diese Schritte gelten für 0.6.0 und 0.6.1. Mach die Schritte oben, und zusätzlich diese.

1. **Backup-Schlüssel, vor `docker compose up`.** Setze `BACKUP_AGE_RECIPIENT` wie unter
   [Backups](Backups.md#a-new-backup-key). Solange er fehlt, schlägt jeder
   Backup-Versuch absichtlich fehl. Es gibt keinen Klartext-Ersatz. Der geheime Schlüssel bleibt
   im Passwort-Manager, nicht auf dem Server und nicht in der Umgebung des Backup-Dienstes. Er
   ist nicht `VAULT_MASTER_KEYS`.
2. **Backup-Image neu bauen.** `docker compose pull` aktualisiert es nicht. Das Image wird auf
   dem Server gebaut, außerhalb des signierten Sovrel-Images. Wenn der Empfänger in der `.env` steht:

    ```bash
    docker compose up -d --build backup
    ```

    Nimm stattdessen `docker compose up -d --build`, wenn du im selben Schritt den ganzen Stack
    neu erstellst. Dann `docker compose exec backup sh /usr/local/bin/backup.sh now` und prüfe eine
    Datei `sovrel-….dump.age`. Admin → IT sollte das Backup als verschlüsselt zeigen.
3. **Was sich ändert.**
    - Backups werden mit age verschlüsselt. Eine optionale S3-kompatible Kopie, auch Cloudflare R2,
      lädt nur die verschlüsselte Datei hoch.
    - Admin → IT zeigt zusätzlich die Build-Zeile (Version, Commit und ob es das signierte
      Release-Image ist), die Verbindungszahl des Tunnel-Connectors, **Recent IT actions**, freien
      Platz auf der Backup-Platte, und ob das letzte Backup verschlüsselt und extern kopiert wurde.
    - `docker-compose.yml` nennt `ghcr.io/thrainkrilleve/sovrel:v0.6.1`, und das lokal gebaute
      Connector-Image ist `sovrel-cloudflared:0.6.1`.
    - Der öffentliche Build hat keine Background-Checks-Regeln eingeschaltet, Berichte bleiben
      also leer, bis ein Admin welche hinzufügt. Baue Regeln, oder füge das optionale Startpaket
      hinzu, unter Admin → Hintergrundprüfungen → Regeln. Das Startpaket bleibt aus, bis du es
      einschaltest. Pakete werden als JSON importiert und exportiert. Die Schwellen setzt du auf
      dieser Seite.
    - Der Import aus Alliance Auth bringt auch Blacklist-Einträge, Flotten und PAPs, Fittings,
      SRP und Buyback-Programm-Einstellungen mit.
