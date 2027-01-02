<!-- Übersetzung von Backups.md. Entwurf, noch nicht von Muttersprachlern geprüft. -->
<!-- Die Überschriften bleiben Englisch, wie auf der aktuellen Seite, bis sie übersetzt sind. -->

# Sicherungen

Was vom Server weg muss, bevor ein Backup etwas taugt, und wie du es verschlüsselst, kopierst und wiederherstellst. Die Abschnitte unten tragen die englischen Überschriften von [Backups.md](Backups.md), damit die Links gleich bleiben. Befehle und Variablennamen sind unverändert.

**Ohne Docker?** Diese Seite zeigt die Docker-Befehle. [Was du ohne Docker ausführst](Operations.md#without-docker).

## What a backup is

Drei Dinge, getrennt aufbewahrt:

| Was | Wo | Wofür |
|---|---|---|
| Der Datenbank-Dump | Auf dem Server, optional im Objektspeicher. Verschlüsselt. | Die Datenbank |
| Der geheime age-Schlüssel | Passwort-Manager, nicht auf dem Server | Entschlüsselt die Dump-Datei |
| `VAULT_MASTER_KEYS` | Passwort-Manager, nicht auf dem Server | Entschlüsselt die ESI-Tokens in der wiederhergestellten Datenbank |

Der age-Schlüssel und `VAULT_MASTER_KEYS` sind verschiedene Schlüssel. Eine Wiederherstellung braucht beide. Der age-Schlüssel liest die Datei. Der Vault-Schlüssel liest die Tokens.

Neue Dumps werden mit [age](https://github.com/FiloSottile/age) 1.4 verschlüsselt. `age-keygen` schreibt einen Post-Quantum-Empfänger (ML-KEM-768 und X25519). Der Dienst bekommt nur den öffentlichen Empfänger (`age1pq1…`, etwa 2.000 Zeichen) und kann nicht entschlüsseln, was er schreibt. Ein alter X25519-Empfänger (`age1…` ohne zweite `1`) wird abgelehnt.

Eine verschlüsselte Datei allein ist nicht lesbar. Ein **unverschlüsselter** Dump schon. Ein Tages-Dump von vor der Verschlüsselung ist Klartext. Er enthält Wallets, Kontakte und Mail-Header im Klartext. Lösche diese Dateien, oder verschlüssele sie und lösche danach den Klartext. Ein Klartext-Opt-out wird nicht hochgeladen. Tages-Namen werden aufgeräumt; eine Datei, deren Name kein Tages-Backup ist, bleibt, bis du sie löschst.

`BACKUP_ALLOW_PLAINTEXT=1` schreibt einen Klartext-`.dump` und lädt ihn nie hoch. Nur für eine Entwicklungs-Datenbank.

## A new backup key

Der Installer erzeugt das Schlüsselpaar: `init` bei einer neuen Installation und `upgrade` bei
einer Installation ohne Schlüssel ([Installation](Installation.md#2-run-the-installer)). Solange
`BACKUP_AGE_RECIPIENT` fehlt, schlägt jeder Versuch absichtlich fehl, ohne Klartext-Ersatz. Die
IT-Seite und ein Banner auf jeder Seite zeigen den Fehler, `docker compose ps` zeigt den Dienst
`backup` als `unhealthy`, und Discord wird benachrichtigt, wenn `OPS_DISCORD_WEBHOOK` gesetzt ist.

Ein neues Paar von Hand (ein verlorener Schlüssel oder eine Installation ohne Installer) erzeugt
`age-keygen` aus dem Backup-Image. Es gibt das Geheimnis aus und schreibt nichts:

```bash
docker run --rm --entrypoint age-keygen ghcr.io/thrainkrilleve/sovrel-backup:<release>
```

1. Die Ausgabe ist das Geheimnis (`AGE-SECRET-KEY-PQ-1…`, mit zwei Kommentarzeilen). Leg alles
   in den Passwort-Manager. Lass es nicht auf dem Server und nicht in der Umgebung des
   Backup-Dienstes. Es ist nicht `VAULT_MASTER_KEYS`.
2. Die Zeile `# public key: age1pq1…` ist der Empfänger. Trag den ganzen Wert in die `.env` ein:

    ```ini
    BACKUP_AGE_RECIPIENT=age1pq1...
    ```

    Eine eingehängte Datei geht auch: setz `BACKUP_AGE_RECIPIENT_FILE` auf einen Pfad im
    Container, der nur die Zeile `age1pq1…` enthält. Die Datei darf kein `AGE-SECRET-KEY-`
    enthalten. Häng sie in einem Compose-Override ein. Sind beide gesetzt, gilt die Datei.

3. Erstelle den Dienst neu und mach ein Backup:

    ```bash
    docker compose up -d backup
    docker compose exec backup backup.sh now
    ```

    Die neue Datei heißt `sovrel-<UTC time>.dump.age`. Admin → IT zeigt das Backup als
    verschlüsselt. `docker compose logs backup` enthält weder den geheimen Schlüssel noch das
    Object-Store-Geheimnis noch die Discord-Webhook-URL.

Ein neuer Schlüssel gilt nur für neue Backups. Bewahr das alte Geheimnis auf, solange du damit
gemachte Backups behältst.

## Health

Der Dienst `backup` hat einen Compose-Healthcheck (`backup.sh health`). Er ist `unhealthy`, wenn
die Verschlüsselung nicht eingerichtet ist, der letzte Lauf fehlgeschlagen ist oder das neueste
Tages-Backup älter als 36 Stunden ist. Eine neue Installation mit Schlüssel und noch ohne Backup
gilt als gesund. `docker compose ps` zeigt es, und `docker compose exec backup backup.sh health`
nennt den Grund.

## Schedule, retention, and names that are kept forever

Der Dienst sichert jeden Tag um `BACKUP_HOUR` UTC (Vorgabe 03:00) nach `BACKUP_DIR` (Vorgabe `./backups`), und einmal beim Start, wenn kein Tages-Backup jünger als einen Tag ist. Jeder Dump wird mit `pg_restore --list` gelesen, bevor er verschlüsselt wird. Ein Fehlversuch wird stündlich wiederholt.

`BACKUP_KEEP_DAYS` (Vorgabe 14) löscht ältere Tages-Backups nach einem guten Lauf. Die drei neuesten bleiben immer.

Nur diese Namen dürfen gelöscht werden:

```text
sovrel-YYYY-MM-DDTHHMMSSZ.dump.age
sovrel-YYYY-MM-DDTHHMMSSZ.dump
```

Alles andere im Ordner bleibt, bis du es löschst. Dazu gehört eine umbenannte Handkopie, die nicht zum Tages-Muster passt, und eine unfertige Datei (`.sovrel-*.partial`), die jünger als ein Tag ist. Ältere Reste eines abgebrochenen Laufs werden entfernt.

## Off-site copy

Optional. Wenn `BACKUP_S3_ENDPOINT`, `BACKUP_S3_BUCKET`, `BACKUP_S3_ACCESS_KEY_ID` und `BACKUP_S3_SECRET_ACCESS_KEY` alle leer sind, wird nichts hochgeladen. Fehlt nur ein Teil, bleibt das lokale Backup, und der Off-Site-Schritt gilt als fehlgeschlagen.

Hochgeladen wird nur die verschlüsselte Datei. Ein Klartext-Opt-out nie.

Das Backup-Programm spricht selbst mit jedem S3-kompatiblen Speicher (keine AWS CLI): Pfad-Adressierung, mit SigV4 signierte Anfragen, keine zusätzlichen Prüfsummen-Header; das nimmt Cloudflare R2 an. Ein Upload fasst höchstens 5 GiB; ein größeres Backup bleibt im lokalen Ordner, und der Status meldet die fehlgeschlagene Offsite-Kopie.

**Cloudflare R2.** Lege einen Bucket an und ein API-Token, das nur in diesem Bucket lesen und schreiben darf. Zum Aufräumen brauchst du Löschrecht, außer eine Lifecycle-Regel lässt die Objekte ablaufen.

```ini
BACKUP_S3_ENDPOINT=https://<account-id>.r2.cloudflarestorage.com
BACKUP_S3_BUCKET=<bucket>
BACKUP_S3_REGION=auto
BACKUP_S3_ACCESS_KEY_ID=<access-key-id>
BACKUP_S3_SECRET_ACCESS_KEY=<secret-access-key>
# BACKUP_S3_PREFIX=sovrel
```

`BACKUP_S3_REGION` ist standardmäßig `auto`. Der Endpunkt muss `https` sein. `BACKUP_S3_ALLOW_HTTP=1` ist nur für einen lokalen Test.

`BACKUP_S3_KEEP_DAYS` folgt `BACKUP_KEEP_DAYS`. `0` schaltet die Tagesgrenze aus. `BACKUP_S3_KEEP_COUNT` behält höchstens so viele Tagesobjekte und muss mindestens 3 sein. Die drei neuesten bleiben. Objekte, die keine Tages-Backups sind, werden nicht gelöscht.

Kann das Token nicht löschen, setze `BACKUP_S3_KEEP_DAYS=0`, lass die Anzahl weg, und lass eine Lifecycle-Regel ablaufen. Ein fehlgeschlagenes Löschen nach einem erfolgreichen Upload wird geloggt und auf der IT-Seite gezeigt. Die lokale Datei bleibt.

```bash
docker compose exec backup sh /usr/local/bin/backup.sh fetch sovrel-2026-12-13T030000Z.dump.age
```

## Discord

`OPS_DISCORD_WEBHOOK` ist der Betriebs-Webhook: in der `.env` auf dem Host, nur an den Backup-Container, nie in der Datenbank und nie auf einer Seite. Er muss `https://discord.com/api/webhooks/…` sein (oder `discordapp.com`, `canary.discord.com`, `ptb.discord.com`). Alles andere wird ignoriert. Erwähnungen sind aus. Die URL steht nicht im Log.

Der Dienst meldet einen fehlgeschlagenen Backup-Lauf, einen geschriebenen, eine fehlgeschlagene Off-Site-Kopie und eine Kopie, deren Aufbewahrung in der Ferne fehlschlug. Ein fehlender Webhook lässt das Backup nicht scheitern. „Seit 36 Stunden kein Backup“, während der Container steht, meldet nur die IT-Seite.

## Restore

### Mit dem Installer

Wähle **Backup wiederherstellen** in den Menüs oder auf der Seite des Installers, oder führe den Befehl aus:

```bash
docker run --rm -it -v "${PWD}:/work" -v /var/run/docker.sock:/var/run/docker.sock \
  ghcr.io/thrainkrilleve/sovrel-installer:latest restore
```

Ohne Namen listet er die Backups im Backup-Ordner, die neuesten zuerst. Mit einem Namen
(`restore sovrel-2026-12-13T030000Z.dump.age`) macht er Folgendes:

1. Er fragt nach dem geheimen Backup-Schlüssel, ohne ihn anzuzeigen (oder liest ihn aus `-e BACKUP_KEY`).
2. Er sichert die Datenbank, wie sie jetzt ist. War es die falsche Datei, stellst du dieses
   Backup wieder her.
3. Er stoppt Sovrel, stellt wieder her und startet Sovrel wieder.

Der Schlüssel erreicht den Backup-Container über dessen Eingabe und liegt nur in dessen
Arbeitsspeicher. Er landet weder im Installationsordner noch auf der Platte des Servers. Eine
fehlgeschlagene Wiederherstellung lässt die Datenbank, wie sie war: Sie läuft in einer
Transaktion. Jede Wiederherstellung steht in `restores.log` im Installationsordner und geht,
wenn `OPS_DISCORD_WEBHOOK` gesetzt ist, an Discord.

### Ein Backup woandershin kopieren

**Backup woandershin kopieren** im Menü des Installers, oder der Befehl:

```bash
docker run --rm -it -v "${PWD}:/work" -v /var/run/docker.sock:/var/run/docker.sock \
  ghcr.io/thrainkrilleve/sovrel-installer:latest backup export sovrel-2026-12-13T030000Z.dump.age /mnt/usb
```

`backup list` zeigt die Namen. Ohne Ordner geht die Kopie nach `exports/` im Installationsordner.
Ein vollständiger Pfad (`/mnt/usb`, `D:\Backups`) kann jeder Ordner sein, den Docker einbinden
kann; unter Docker Desktop muss er in dessen Einstellungen freigegeben sein. Die Datei wird
unverändert kopiert, also weiter verschlüsselt, ohne den geheimen Schlüssel, und nur der
Besitzer des Zielordners kann sie lesen. Eine vorhandene Datei gleichen Namens wird nie
überschrieben, und die Kopie wird Byte für Byte mit dem Original verglichen. Einen Download über
das Web gibt es nicht.

### Ohne den Installer

Stoppe zuerst Sovrel. Das Skript bricht ab, solange ein anderer Client an der Datenbank hängt, außer du setzt `RESTORE_FORCE=1`.

Das age-Geheimnis wird nur für diesen Befehl eingehängt. Der laufende Dienst hat es nicht.

```bash
docker compose stop sovrel
docker compose run --rm --no-deps \
  -v /path/to/backup-key.txt:/run/secrets/backup.key:ro \
  --entrypoint /usr/local/bin/restore.sh \
  backup /backups/sovrel-2026-12-13T030000Z.dump.age
docker compose start sovrel
```

`restore.sh` entschlüsselt in eine temporäre Datei (Modus 600), legt `sovrel_app` an, wenn die Rolle fehlt, gibt ihr `CONNECT` und führt `pg_restore --clean --if-exists` aus. Eine neue Rolle bekommt `POSTGRES_APP_PASSWORD`, wenn die Variable gesetzt ist. Das Passwort einer vorhandenen Rolle bleibt. Auf einer frischen Datenbank ohne `docker/postgres/init-app-role.sh` fehlt die Rolle, und `pg_restore` allein scheitert an den Grants.

Derselbe Befehl stellt auch einen Klartext-`.dump` wieder her und sagt das. Danach Sovrel mit dem `VAULT_MASTER_KEYS` starten, das beim Dump galt. Der age-Schlüssel entschlüsselt keine ESI-Tokens.

Eine von R2 geholte Datei geht denselben Weg. `backup.sh fetch` legt sie in den Backup-Ordner. Die Befehle sind in PowerShell dieselben; es gibt keine Shell-Umleitung, die die Binärdatei als Text umschreibt.

Teste eine Wiederherstellung mindestens einmal, auf einer Ersatz-Datenbank.

## By hand

Nimm `backup.sh now`. Ein rohes `pg_dump` ist Klartext, wird nicht hochgeladen und nicht aufgeräumt, wenn der Name nicht zum Tagesmuster passt:

```bash
docker compose exec backup sh /usr/local/bin/backup.sh now
```
