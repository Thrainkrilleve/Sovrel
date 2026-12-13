<!-- Übersetzung von Backups.md. Entwurf, noch nicht von Muttersprachlern geprüft. -->

# Sicherungen

Was vom Server wegkopiert werden muss, und wie ein Datenbank-Dump unter Linux und Windows entsteht und zurückgespielt wird.

## Backups

Zwei Dinge müssen gesichert werden, und zwar **getrennt**:

| Was | Wie oft | Wo |
|---|---|---|
| Die PostgreSQL-Datenbank | Täglich, plus vor Upgrades | Nicht auf dem Server |
| `VAULT_MASTER_KEYS` (und der Rest der `.env`) | Einmal, dann bei jeder Änderung | Passwort-Manager |

Ein Datenbank-Backup ohne den Vault-Schlüssel kann gespeicherte Tokens nicht entschlüsseln. Das galt nur
für die Tokens: Wallets, Kontakte und Mail-Header lagen im Dump im Klartext. Neue Backups werden mit age
verschlüsselt (ein eigener Schlüssel, nicht `VAULT_MASTER_KEYS`). Ohne den age-Geheimschlüssel ist die Datei
nicht lesbar. Beide Schlüssel gehören in den Passwort-Manager, nicht auf den Server. Die Einrichtung,
die Off-Site-Kopie und das Wiederherstellen stehen in der englischen [Backups.md](Backups.md). Die Befehle
weiter unten beschreiben das alte unverschlüsselte Format und gelten nicht für eine `.dump.age`-Datei.

**Automatische Backups (Docker Compose).** Der Dienst `backup` sichert die Datenbank jeden Tag um
03:00 UTC nach `./backups` auf dem Server, und einmal beim Start, wenn kein Backup jünger als einen Tag
ist. Jedes Backup wird durch Zurücklesen geprüft, bevor es zählt. Backups, die älter als 14 Tage sind,
werden nach einem erfolgreichen Lauf gelöscht, aber die neuesten drei bleiben immer, damit eine Serie von
Fehlschlägen nie die letzten guten Kopien entfernt. Ein fehlgeschlagenes Backup wird stündlich wiederholt.
Ordner, Uhrzeit und Tage änderst du mit `BACKUP_DIR`, `BACKUP_HOUR` und `BACKUP_KEEP_DAYS` in der `.env`.

- Die **IT-Seite** zeigt das letzte gute Backup und warnt, wenn der letzte Lauf fehlgeschlagen ist oder
  es seit 36 Stunden kein gutes Backup gab. Das Log des Dienstes hat die Details:
  `docker compose logs backup`.
- **Die Backups liegen auf demselben Server wie die Datenbank.** Kopiere den Ordner zusätzlich woanders
  hin, zum Beispiel mit einem nächtlichen `rsync` oder `rclone` nach 03:00. Die Dateien sind nur für root
  lesbar.
- **Vor einem Upgrade** mach eins von Hand: `docker compose exec backup sh /usr/local/bin/backup.sh now`.

Bei einer bestehenden Installation startet `docker compose up -d` den neuen Dienst; das erste
Backup läuft innerhalb einer Minute.

**Von Hand sichern:**

```bash
docker compose exec -T postgres pg_dump -U sovrel_owner -Fc sovrel > sovrel-$(date +%F).dump
```

**Wiederherstellen** in eine leere Datenbank, mit gestopptem Sovrel (`docker compose stop sovrel`):

```bash
docker compose exec -T postgres pg_restore -U sovrel_owner -d sovrel --clean --if-exists < sovrel-2026-12-03.dump
```

`>` und `<` oben gelten für bash. In PowerShell verderben sie einen binären Dump
(`>` schreibt ihn als Text um, und `<` ist keine Umleitung). Schreib die Datei im Container
und kopiere sie heraus:

```powershell
$day = Get-Date -Format 'yyyy-MM-dd'
docker compose exec -T postgres pg_dump -U sovrel_owner -Fc -f "/tmp/sovrel-$day.dump" sovrel
docker compose cp "postgres:/tmp/sovrel-$day.dump" "sovrel-$day.dump"
docker compose exec -T postgres rm -f "/tmp/sovrel-$day.dump"
```

Wiederherstellen, mit gestopptem Sovrel:

```powershell
docker compose cp sovrel-2026-12-03.dump "postgres:/tmp/sovrel.dump"
docker compose exec -T postgres pg_restore -U sovrel_owner -d sovrel --clean --if-exists /tmp/sovrel.dump
docker compose exec -T postgres rm -f /tmp/sovrel.dump
```

`docker compose exec backup sh /usr/local/bin/backup.sh now` kommt ohne Umleitung aus und
funktioniert in beiden Shells. Eins der automatischen Backups stellst du genauso wieder her:
`< backups/sovrel-2026-12-03T030000Z.dump` (als root, weil die Dateien root gehören).

Teste mindestens einmal eine Wiederherstellung, auf einer Ersatz-Datenbank.
