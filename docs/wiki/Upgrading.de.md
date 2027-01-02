<!-- Übersetzung von Upgrading.md. Entwurf, noch nicht von Muttersprachlern geprüft. -->

# Aktualisieren

Eine Installation auf ein neues Sovrel-Release bringen.

**Ohne Docker** ist es `sudo sovrel update` unter [Linux](Linux.md#updates) und `sovrel update` unter
[Windows](Windows.md#updates). Auf diesen Seiten steht auch, wie du ein Update rückgängig machst und
automatische Updates einschaltest. Diese Seite gilt für Docker.

## Upgrades

Lies zuerst die Release Notes auf der [Releases-Seite](https://github.com/Thrainkrilleve/Sovrel/releases).
Starte dann im Ordner, den der Installer geschrieben hat, den neuesten Installer mit derselben
Zeile wie bei der Installation:

```bash
docker run --rm -it --pull always -p 127.0.0.1:9000:9000 -v "${PWD}:/work" -v /var/run/docker.sock:/var/run/docker.sock ghcr.io/thrainkrilleve/sovrel-installer:latest
```

Wähle **Aktualisieren** (im Menü oder auf der Browserseite). Er zeigt, was sich ändert, fragt
nach jeder neuen Einstellung, die einen Wert von dir braucht, und dann:

1. prüft er, dass jedes neue Sovrel-Image vom Sovrel-Release-Workflow signiert ist, und lehnt
   jedes andere ab, bevor sich irgendetwas ändert;
2. lädt er die neuen Images;
3. macht er ein Backup, mit Offsite-Kopie, wenn eine eingerichtet ist;
4. macht er im Installer eine Rücksicherungskopie der Datenbank, verschlüsselt mit einem
   Schlüssel nur für diese Aktualisierung, der nur im Arbeitsspeicher liegt. Beide werden
   gelöscht, wenn die Aktualisierung endet;
5. schreibt er die neue `docker-compose.yml` (die alte wird zu `docker-compose.yml.bak`) und
   ergänzt neue Einstellungen in `.env`;
6. startet er die neue Version, erstellt nur die Dienste neu, deren Image sich geändert hat, und
   wartet, bis jeder Dienst gesund ist;
7. setzt er, wenn etwas schiefgeht, `docker-compose.yml` und `.env` zurück, stellt die
   Datenbank aus der Rücksicherungskopie wieder her, falls neue Datenbankänderungen gelaufen
   sind, und startet die alte Version wieder.

Bricht ein Update mittendrin ab, durch einen Neustart oder ein geschlossenes Terminal, führe
`update` noch einmal aus: Es sagt das und schließt das Update ab. `rollback` geht stattdessen zur
alten Version zurück.

Das Ergebnis landet in `updates.log` im Ordner und geht an den Discord-Webhook für den Betrieb,
wenn `OPS_DISCORD_WEBHOOK` gesetzt ist. Prüfe danach **Admin → IT**.

Ohne Terminal ist dasselbe ein Befehl: `update --check` zeigt, was sich ändern würde,
`update --yes` führt es aus. Neue Pflichteinstellungen kommen aus `-e NAME=Wert`, und
`--keep-image yes|no` beantwortet die Frage zu `SOVREL_IMAGE`.

Die Aktualisierung hält an und ändert nichts, wenn:

- der manuelle Schritt aus den Release Notes gilt (der Installer zeigt ihn),
- die neue Version PostgreSQL auf eine neue Hauptversion hebt (das braucht Dump und Restore),
- die Installation keinen Backup-Schlüssel hat (wähle zuerst **Backup-Schlüssel einrichten**),
- der Ordner ein git-Checkout ist (unten).

**Bleib beim selben Ordner.** Das Datenbank-Volume wird aus jedem Ordner gefunden, weil der
Projektname fest ist (`name: sovrel`). Backups landen aber in `./backups` neben der
Compose-Datei, sofern `BACKUP_DIR` nichts anderes sagt. In einem neuen Ordner blieben die alten
Backups zurück, und die IT-Seite zeigte keine.

**Vorher prüfen, jederzeit.** **Installation prüfen** im Menü oder auf der Seite (`doctor` als
Befehl) prüft die Einstellungen, die Dienste, die Adresse, den Speicherplatz, die Backups, die
Uhr und die Signaturen der Images und sagt zu jedem Problem, was zu tun ist. `start` führt die
Einstellungsprüfungen selbst aus und startet bei einem Fehler nicht.

### Ein Update rückgängig machen

Ein abgeschlossenes Update, das sich als falsch erweist, macht **Letztes Update rückgängig
machen** im Menü oder auf der Seite rückgängig, oder `rollback` (`rollback --check` sagt nur, was
es tun würde). Jedes abgeschlossene Update behält die Dateien der verlassenen Version und den
Namen des Backups aus Schritt 3 in `.sovrel/` im Installationsordner. Rollback:

1. prüft, dass die Images der alten Version signiert sind;
2. stellt, wenn das Update Datenbankänderungen ausgeführt hat, das Backup aus Schritt 3 wieder
   her, nach einem Backup des aktuellen Stands. **Alles, was seit dem Update geschrieben wurde,
   geht dann verloren**, und Rollback fragt nach dem geheimen Backup-Schlüssel (oder
   `-e BACKUP_KEY`). Es sagt vorher, wie lange das Update her ist. Ein Update ohne
   Datenbankänderungen wird rückgängig gemacht, ohne die Datenbank anzufassen; es geht nichts
   verloren;
3. legt die alte `docker-compose.yml` und `.env` zurück;
4. startet die alte Version. Schlägt ein Schritt fehl, wird die neuere Version zurückgelegt und
   gestartet.

Nur das letzte Update lässt sich rückgängig machen, einmal. Es steht in `updates.log`, geht an
Discord und erscheint unter **Admin → IT**.

### Automatische Updates

Aus, solange du sie nicht einschaltest. **Automatische Updates** im Menü, oder:

```bash
docker run --rm -it -v "${PWD}:/work" -v /var/run/docker.sock:/var/run/docker.sock \
  ghcr.io/thrainkrilleve/sovrel-installer:latest update policy patch --window 03:00-05:00
```

- `off`: Updates startest du selbst. Admin → IT sagt, wenn eine neue Version da ist.
- `patch`: nur Patch-Versionen (0.7.0 auf 0.7.1). Alles Größere wartet auf dich.
- `all`: jede Version.

`--window` legt fest, wann Updates laufen dürfen, 24-Stunden-Uhr in UTC; ohne läuft es, sobald
eine Version gefunden wird. Die Einstellung steht in `.env` (`UPDATE_POLICY`, `UPDATE_WINDOW`).

Ein Container kann auf seinem Rechner keinen Zeitplan anlegen. Der Installer schreibt ihn daher
in den Installationsordner und zeigt den einen Befehl, der ihn einschaltet: ein systemd-Timer
unter Linux (`sovrel-update.service` und `sovrel-update.timer`, ohne systemd eine Cron-Zeile)
oder eine Aufgabe der Aufgabenplanung unter Windows (`sovrel-update.cmd`). Er läuft stündlich
und tut außerhalb des Fensters nichts.

Jeder Lauf lädt den neuesten Installer und prüft seine Signatur gegen den Sovrel-Release-Workflow,
bevor er an ihn übergibt. Das Update ist dasselbe wie von Hand, mit Backup, Gesundheitsprüfung
und Rückgängigmachen. Es läuft nicht, wenn ein Mensch entscheiden muss: ein manueller Schritt in
den Release Notes, eine neue Pflichteinstellung, eine neue PostgreSQL-Hauptversion oder
`SOVREL_IMAGE` in `.env`. Dann sagt es das einmal auf Discord und wartet auf dich. Automatische
Updates beginnen erst, nachdem ein Update in dieser Installation von Hand durchgelaufen ist.

Ein Release, das hier fehlgeschlagen ist oder das du zurückgerollt hast, wird nicht noch einmal
automatisch installiert. Das nächste schon, oder du startest das Update von Hand.

Sobald sie eingerichtet sind, kannst du sie unter **Administration → IT** aus- und wieder einschalten
([so geht es](Server-Health.md#automatic-updates)). Zum Entfernen: `update policy off`, und den
Zeitplan mit dem angezeigten Befehl entfernen.

### Von Hand

Die Schritte, die die Aktualisierung ausführt, ohne ihre Prüfungen und Rücksicherung:

1. Ein Backup machen:

    ```bash
    docker compose exec backup backup.sh now
    ```

2. Den Installer der neuen Version mit `upgrade` ausführen. Er schreibt die neue
   `docker-compose.yml`, listet jede neue Einstellung und fragt nach denen, die einen Wert
   brauchen:

    ```bash
    docker run --rm -it -v "${PWD}:/work" ghcr.io/thrainkrilleve/sovrel-installer:<release> upgrade
    ```

3. Laden und starten:

    ```bash
    docker compose pull
    docker compose up -d
    ```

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

Eine `docker-compose.override.yml`, die Sovrel baut, braucht eine eigene `image:`-Zeile, für `sovrel` und für `migrate`
([Installation](Installation.md#building-sovrel-yourself)).

> **Bearbeite niemals Dateien in `migrations/`.** Sovrel vergleicht jede Datei Byte für Byte mit dem, was
> bereits angewendet wurde. Das Release-Image bringt seine eigene Kopie mit, das betrifft also nur ein Image,
> das aus einem veränderten Checkout gebaut wurde. Siehe
> [Fehlerbehebung → migration was modified](Troubleshooting.md#migration--was-previously-applied-but-has-been-modified).

### Upgrade auf 0.7.0

Von 0.6.x: Starte das Update wie oben. Von Hand ist nichts zu tun, außer einer dieser Punkte trifft auf dich zu:

- **Du baust Sovrel selbst.** Gib `migrate` in deiner `docker-compose.override.yml` dasselbe Image
  wie `sovrel` ([Installation](Installation.md#building-sovrel-yourself)).
- **Du nutzt das eingebaute Caddy.** Seine Domain kommt jetzt aus `PUBLIC_URL`; `SOVREL_DOMAIN`
  wird nicht mehr verwendet.
- **Deine `.env` setzt `CONSENT_POLICY_VERSION`.** Du kannst die Zeile löschen. Eine ältere Nummer
  zählt nicht mehr.

Was ein Pilot teilt, bleibt jetzt geteilt, bis er es ausschaltet: Verbundene Apps und installierte
Add-ons können die von dir freigegebenen Kategorien bei allen Mitgliedern nutzen, die sie teilen.
Was ein Pilot widerrufen oder gestoppt hatte, bleibt aus.

Von 0.5.x: Mach zusätzlich die Schritte unten.

### Upgrade auf 0.6.0, 0.6.1, 0.6.5, 0.6.6, 0.6.7 und 0.6.8

Von 0.5.x (0.5.1 oder 0.5.0). Es gibt keinen PostgreSQL-Upgrade-Schritt. Diese Schritte gelten für 0.6.0, 0.6.1, 0.6.5, 0.6.6, 0.6.7 und 0.6.8. Mach die Schritte oben, und zusätzlich diese.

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
    - `docker-compose.yml` nennt `ghcr.io/thrainkrilleve/sovrel:v0.6.8`, und das lokal gebaute
      Connector-Image ist `ghcr.io/thrainkrilleve/sovrel-cloudflared:v0.6.8`.
    - Der öffentliche Build hat keine Background-Checks-Regeln eingeschaltet, Berichte bleiben
      also leer, bis ein Admin welche hinzufügt. Baue Regeln, oder füge das optionale Startpaket
      hinzu, unter Admin → Hintergrundprüfungen → Regeln. Das Startpaket bleibt aus, bis du es
      einschaltest. Pakete werden als JSON importiert und exportiert. Die Schwellen setzt du auf
      dieser Seite.
    - Der Import aus Alliance Auth bringt auch Blacklist-Einträge, Flotten und PAPs, Fittings,
      SRP und Buyback-Programm-Einstellungen mit.
