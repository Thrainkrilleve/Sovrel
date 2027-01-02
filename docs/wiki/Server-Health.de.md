<!-- Übersetzung von Server-Health.md. Entwurf, noch nicht von Muttersprachlern geprüft. -->

# Logs und Zustand

Wohin die Logs gehen, was der Health-Check antwortet und was Admin → IT zeigt.

**Ohne Docker?** Diese Seite zeigt die Docker-Befehle. [Was du ohne Docker ausführst](Operations.md#without-docker).

## Logs

Jeder Dienst schreibt seine Logs auf die Standardausgabe, und Docker bewahrt sie auf:

```bash
docker compose logs -f sovrel                    # Sovrel itself
docker compose logs --since 15m sovrel           # the last 15 minutes
docker compose logs backup                       # the daily backups
docker compose logs cloudflared                  # the tunnel connector
docker compose logs postgres                     # the database
```

| Stufe | Bedeutung |
|---|---|
| `INFO` | Normale Ereignisse: Start, Importe statischer Daten, Aktualisierung der Cloudflare-Bereiche |
| `WARN` | Etwas ist eingeschränkt, aber Sovrel lief weiter: ESI nicht erreichbar, ein Import wiederholt, eine Abfrage fehlgeschlagen |
| `ERROR` | Eine Anfrage ist wegen eines serverseitigen Problems fehlgeschlagen (meist die Datenbank) |

Mehr Details für eine Support-Anfrage:

```ini
RUST_LOG=core_api=debug,esi_engine=debug,tower_http=debug,sqlx=warn
```

Trag das in die `.env` ein und führe `docker compose up -d` aus. Stell es danach zurück; Debug-Logs sind groß. Logs enthalten nie Secrets oder Tokens, aber sie
enthalten Charakter-IDs und IP-Adressen. Kürze sie, wenn du Logs öffentlich postest
([Hilfe bekommen](Getting-Help.md#sharing-logs-safely)).

## Zustandsprüfungen

| Prüfung | Wer sie sieht | Wofür |
|---|---|---|
| `GET /api/v1/health` | Alle | Uptime-Monitore und Load Balancer. `200 {"status":"ok"}`, wenn die Datenbank erreichbar ist, sonst `503`. Verrät sonst nichts. |
| **Admin → IT** | Superadmins und `admin.system.view` | Datenbank, Release der statischen Daten, öffentliche URL und Callback, Proxy-/IP-Erkennung und Konfigurationswarnungen, Backups, Hintergrund-Jobs |

Richte einen Uptime-Monitor (UptimeRobot, Uptime Kuma, Healthchecks…) auf `https://auth.example.com/api/v1/health`.

### Die IT-Seite

**Admin → IT** zeigt, wie es der Installation geht. Sie liest nur; Wiederherstellungen,
Backup-Kopien und Updates laufen auf dem Server mit den Befehlen aus dieser Anleitung, nie über
eine Webseite. Ihr Abschnitt **Host commands** listet die gängigen, zum Kopieren bereit:
die für Docker oder, ohne Docker, die `sovrel …`-Befehle für [Linux](Linux.md) oder
[Windows](Windows.md).

- **Background jobs:** für jede Warteschlange, wie viele Jobs warten, nach einem Fehler erneut
  versuchen, laufen und fehlgeschlagen sind. Ein Job, der fehlschlägt, versucht es erneut und
  wartet jedes Mal länger. Einer, dem die Versuche ausgehen, steht mit seinem letzten Fehler unter
  **Failed jobs** und wird nach einer Woche gelöscht.
- **Server:** das Datenbankschema (die neueste angewendete Migration), wann die statischen
  EVE-Daten zuletzt geprüft wurden, der Wartungsmodus und der Build: seine Version, der Commit,
  aus dem er gebaut wurde, und ob es das signierte Release-Image oder ein auf dem Server gebautes
  Image ist. Mit einem Cloudflare-Tunnel außerdem, ob der Connector mit Cloudflare verbunden ist,
  mit wie vielen Verbindungen, und wie oft er seit dem Start von Sovrel neu gestartet ist.
- **Recent IT actions:** die letzten zehn Verwendungen der Aktionen unten und des Wartungsmodus
  unter Admin → Emergency, mit wem und wann. Nur sichtbar für alle, die auch das Audit-Log lesen
  dürfen (`admin.audit.view`).
- **Datenbank-Backups:** neben dem letzten Backup der freie Platz auf der Backup-Festplatte zum
  Zeitpunkt des Laufs. Die Seite warnt, wenn das unter 10 % der Festplatte liegt oder für weniger
  als fünf weitere Backups reicht.

Einige Aktionen bleiben auf der Seite. Jede hat ihre eigene Berechtigung, du kannst also eine
vergeben, ohne die anderen; ein Superadmin hat alle. Jede Nutzung steht im Audit-Log.

| Aktion | Berechtigung | Was sie tut |
|---|---|---|
| **Retry** bei einem fehlgeschlagenen Job | `it.retry_job` | Gibt dem Job seine Versuche zurück und startet ihn sofort |
| **Check static data now** | `it.trigger_sde_import` | Sucht jetzt nach einem neuen SDE-Release statt bei der nächsten sechsstündlichen Prüfung, und importiert es |
| **Re-check Discord roles** | `it.trigger_discord_sync` | Stellt für jeden Piloten mit verknüpftem Discord eine Rollenprüfung in die Warteschlange. Nur sichtbar, wenn Discord eingerichtet ist |
| **Automatic updates:** Turn off / Turn on | `it.auto_updates` | Hält automatische Updates an oder startet sie wieder. Sichtbar, sobald sie auf dem Server eingerichtet sind ([unten](#automatic-updates)) |
| **Turn maintenance on / off** | `it.maintenance_mode` | Wartungsmodus wie unter Admin → Emergency, mit einer Rückfrage statt eines getippten Satzes |

Solange der Wartungsmodus an ist, bleiben die IT-Seite, ihr Wartungsschalter und der Schalter für
automatische Updates erreichbar. Ihre anderen Aktionen warten, bis er aus ist.

## Automatische Updates

**Core → Automatic updates** zeigt, ob Sovrel sich selbst aktualisiert, und hat den Schalter.

Richte sie einmal auf dem Server ein; dort wählst du, welche Releases und welche Uhrzeiten:
[mit Docker](Upgrading.md#automatic-updates), [unter Linux](Linux.md#updates) oder
[unter Windows](Windows.md#updates). Bis dahin zeigt die Seite „off, not set up on the server“ und
keinen Knopf.

Danach funktionieren **Turn off** und **Turn on** auf der Seite. Der Server schaut jede Stunde auf
den Schalter, bevor er nach einem Release sucht; ein Update, das schon läuft, wird also nicht
angehalten. Andere Releases oder Uhrzeiten kann die Seite nicht wählen, und installiert werden immer
nur signierte Releases. Wer den Befehl auf dem Server noch einmal ausführt, schaltet sie damit auch
wieder ein.
