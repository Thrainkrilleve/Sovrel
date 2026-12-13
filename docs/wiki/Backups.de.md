<!-- Übersetzung von Backups.md. Entwurf, noch nicht von Muttersprachlern geprüft. -->
<!-- Die Überschriften bleiben Englisch, wie auf der aktuellen Seite, bis sie übersetzt sind. -->

# Sicherungen

Was vom Server weg muss, bevor ein Backup etwas taugt, und wie du es verschlüsselst, kopierst und wiederherstellst. Die Abschnitte unten tragen die englischen Überschriften von [Backups.md](Backups.md), damit die Links gleich bleiben. Befehle und Variablennamen sind unverändert.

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

## Before you update an existing install

Ein Release mit diesem Job schreibt keinen Klartext-Dump. Solange `BACKUP_AGE_RECIPIENT` fehlt, schlägt jeder Versuch fehl, die IT-Seite zeigt das, und Discord wird benachrichtigt, wenn `OPS_DISCORD_WEBHOOK` gesetzt ist. Mach das **vor** `docker compose up -d`.

1. Baue das Backup-Image einmal (es ist nicht das reine Postgres-Image; es bringt `age` und die AWS CLI mit):

    ```bash
    docker compose build backup
    ```

2. Erzeuge einen Schlüssel:

    ```bash
    mkdir -p backup-identity
    docker compose run --rm --no-deps \
      -v "$PWD/backup-identity:/out" \
      --entrypoint age-keygen backup -o /out/key.txt
    ```

    Unter Windows (PowerShell): `New-Item -ItemType Directory -Force backup-identity` und `-v "${PWD}/backup-identity:/out"`.

    Die Datei auf dem Rechner, `backup-identity/key.txt`, ist das Geheimnis (`AGE-SECRET-KEY-PQ-1…`). `-o backup-key.txt` ohne Mount schreibt die Datei in den Container, und `--rm` löscht sie. Auf der Standardfehlerausgabe steht außerdem `Public key: age1pq1…`. Die Zeile `# public key: ` in der Datei ist derselbe Empfänger. Die ganze Datei gehört in den Passwort-Manager. Nicht committen, nicht auf dem Server lassen, nicht in die Umgebung des laufenden Backup-Dienstes. Lösche `backup-identity/`, sobald das Geheimnis liegt.

3. In der `.env`, eine Zeile, der ganze Empfänger:

    ```ini
    BACKUP_AGE_RECIPIENT=age1pq1...
    ```

    Stattdessen geht eine Datei: `BACKUP_AGE_RECIPIENT_FILE` zeigt im Container auf eine Datei, die nur die Zeile `age1pq1…` enthält (oder die Zeile `# public key:` aus der Identität). Die Datei darf `AGE-SECRET-KEY-` nicht enthalten. Wenn beides gesetzt ist, gilt die Datei.

4. Dienst neu erzeugen:

    ```bash
    docker compose up -d --build backup
    ```

5. Ein Backup jetzt, und das Ergebnis ansehen:

    ```bash
    docker compose exec backup sh /usr/local/bin/backup.sh now
    ```

    Die neue Datei heißt `sovrel-<UTC-Zeit>.dump.age`. Admin → IT soll sie als verschlüsselt zeigen.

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

Der Client ist AWS CLI v2, für jeden S3-kompatiblen Speicher. Prüfsummen nur, wenn die Operation sie verlangt; das nimmt Cloudflare R2 an.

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
