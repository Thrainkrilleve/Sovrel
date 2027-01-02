<!-- SPDX-FileCopyrightText: 2026 Thrainkrilleve -->
<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<!-- Übersetzung von Windows.md (Entwurf, noch nicht von Muttersprachlern geprüft). Bei Änderungen an Windows.md bitte hier nachziehen. -->

# Windows ohne Docker (Vorschau)

Sovrel kann auch direkt unter Windows als Dienst laufen, ganz ohne Docker. Ein Befehl
installiert Sovrel, PostgreSQL 18, tägliche verschlüsselte Backups und HTTPS (Caddy oder einen
Cloudflare-Tunnel) und hinterlässt eine funktionierende Anmeldeseite.

**Das ist eine Vorschau.** Docker Compose ([Installation](Installation.md)) bleibt der Standard
und der am besten getestete Weg. Nimm Windows ohne Docker, wenn dein Server unter Windows läuft
und du dort kein Docker willst. Beide nutzen dieselbe Datenbank, dieselben Backups und
Schlüssel, du kannst also [von einem zum anderen umziehen](#moving-from-docker).

## Bevor du anfängst

- **Windows Server 2022 oder 2025, 64 Bit (x64).** Nur diese haben wir getestet. Der Installer
  läuft auch unter Windows 11 und Windows 10 22H2, aber dort hat niemand Sovrel getestet, also
  verlass dich nicht darauf. Windows auf ARM funktioniert nicht. Der Rest der
  [Voraussetzungen](Requirements.md) (Speicher, Netzwerk) ist wie bei Docker. Das Setup braucht
  3 GB frei auf dem Systemlaufwerk; 20 GB sind ein besserer Anfang, für Datenbank und Backups.
- **Ein Administratorkonto.** Das Setup fügt Programme, Dienste und mit Caddy Firewall-Regeln
  hinzu.
- **Kein Rechner, auf dem Sovrel schon in Docker läuft.** Für einen Umzug siehe
  [Umzug von Docker](#moving-from-docker).
- **Eine EVE-Anwendung,** angelegt wie in
  [Installation, Schritt 1](Installation.md#1-register-an-eve-application). Halte ihre Client ID
  und ihren Secret Key bereit.
- **Wie Piloten Sovrel erreichen:** ein Cloudflare-Tunnel (eine Domain bei Cloudflare, keine
  offenen Ports), Caddy (Ports 80 und 443 offen, DNS zeigt auf den Server), ein Proxy, den du
  schon betreibst, oder gar keine Adresse, zum Ausprobieren auf dem Server selbst.
- **Ein Server, der an bleibt.** Sovrel ist nur erreichbar, solange Windows läuft. Er darf also nie
  in den Energiesparmodus gehen.

## Installieren

Klicke mit rechts auf Start, wähle **Terminal (Administrator)** oder **Windows PowerShell
(Administrator)** und führe aus:

```powershell
irm https://github.com/Thrainkrilleve/Sovrel/releases/latest/download/install.ps1 | iex
```

Um das Skript vorher zu lesen:

```powershell
irm https://github.com/Thrainkrilleve/Sovrel/releases/latest/download/install.ps1 -OutFile install.ps1
notepad install.ps1
powershell -ExecutionPolicy Bypass -File install.ps1
```

Das Skript prüft den Rechner, lädt das neueste Release dafür herunter und prüft es gegen die
signierte Dateiliste des Releases. Ist [`cosign`](https://docs.sigstore.dev/cosign/system_config/installation/)
installiert, prüft es auch die Signatur; mit `$env:SOVREL_REQUIRE_SIGNATURE = '1'` bricht es ohne
`cosign` ab. Dann startet es `sovrel setup`, das:

1. **Seine Fragen stellt,** im Terminal: die öffentliche Adresse, die EVE-Anwendung und wie
   Piloten Sovrel erreichen. `sovrel setup --web` stellt sie stattdessen auf einer Seite im
   Browser dieses Rechners.
2. **Seinen Plan zeigt:** jedes Programm, jede Datei, jeden Dienst und jede Firewall-Regel, die
   es hinzufügt. Nichts ändert sich, bis du zustimmst.
3. **Alles installiert und startet,** das erste Backup macht und das Ergebnis prüft. Am längsten
   dauert PostgreSQL, ein paar Minuten.
4. **Den geheimen Backup-Schlüssel zeigt, einmal.** Backups werden für ihn verschlüsselt, und der
   Server behält ihn nicht. Speichere ihn jetzt in einem Passwortmanager oder sonst außerhalb des
   Servers: ohne ihn lässt sich kein Backup wiederherstellen.
5. **Den Setup-Link zeigt.** Öffne ihn und melde dich mit EVE an: dieser Charakter wird
   Superadmin. Er funktioniert einmal.

Eine Installation per Skript braucht keine Fragen. Für jede gibt es eine Option
(`sovrel setup --help`):

```powershell
$env:EVE_CLIENT_ID = '...'
$env:EVE_CLIENT_SECRET = '...'
irm https://github.com/Thrainkrilleve/Sovrel/releases/latest/download/install.ps1 -OutFile install.ps1
powershell -ExecutionPolicy Bypass -File install.ps1 --public-url https://auth.example.com --https caddy --yes
```

**PostgreSQL 18 ist schon auf dem Server?** Das Setup kann Sovrels Datenbank dort anlegen.
Setze vorher das Passwort des Benutzers `postgres` in `$env:SOVREL_POSTGRES_PASSWORD`. Diesen
Server aktuell zu halten, bleibt deine Aufgabe.

Führst du `sovrel setup` später noch einmal aus, repariert es die Installation: es stellt
fehlende oder geänderte Dienste, Ordner und Berechtigungen wieder her und fragt nichts.

### Wenn Windows vor Sovrel warnt

Sovrels Programme für Windows sind noch nicht codesigniert. Lädst du das Zip im Browser herunter
und startest `sovrel.exe` selbst, kann SmartScreen **Der Computer wurde durch Windows
geschützt** melden, und manche Virenscanner misstrauen neuen, unsignierten Programmen. Beim
Installationsbefehl oben erscheint die SmartScreen-Warnung normalerweise nicht.

Die Warnung sagt, dass Windows den Herausgeber nicht kennt, nicht, dass etwas gefunden wurde.
Dass eine Datei wirklich von uns ist, zeigt `SHA256SUMS` des Releases, das von Sovrels
Release-Workflow signiert ist. Das Installationsskript vergleicht den Download damit. So prüfst
du ein Zip selbst:

```powershell
Get-FileHash sovrel-<release>-windows-x64.zip
```

Der Hash muss der sein, der für diese Datei in `SHA256SUMS` auf der
[Release-Seite](https://github.com/Thrainkrilleve/Sovrel/releases) steht. Stimmt er, wähle
**Weitere Informationen** und **Trotzdem ausführen**. Stimmt er nicht, lösche die Datei und
[sag uns Bescheid](Getting-Help.md). Schalte SmartScreen oder deinen Virenscanner nicht für
Sovrel aus.

## Was wohin kommt

| | |
|---|---|
| `C:\Program Files\Sovrel\releases\<version>` | Die Releases auf der Platte (das laufende und das davor) |
| `C:\Program Files\Sovrel\current` | Zeigt auf das laufende Release und steht im `PATH` des Systems |
| `C:\Program Files\Sovrel\components` | Caddy oder `cloudflared`, wenn du eins gewählt hast |
| `C:\ProgramData\Sovrel\sovrel.env` | Einstellungen ([Konfiguration](Configuration.md)) |
| `C:\ProgramData\Sovrel\credentials\` | Die Geheimnisse: der Vault-Schlüssel, der EVE Secret Key, die Datenbankpasswörter, das Token des Setup-Links |
| `C:\ProgramData\Sovrel\backup.env` | Die Einstellungen des Backups, auch für die externe Kopie |
| `C:\ProgramData\Sovrel\backups` | Die täglichen Backups, verschlüsselt |
| `C:\ProgramData\Sovrel\logs` | Die Logs der letzten 14 Tage |
| `C:\ProgramData\Sovrel\state` | Der Nachweis der Updates |
| `Sovrel` | Der Dienst, der Sovrel ausführt, als `LocalService` mit wenigen Rechten |
| `SovrelBackup` | Der Dienst, der das tägliche Backup macht |
| `postgresql-x64-18` | PostgreSQL 18 (oder die Version, auf die du gewechselt bist, siehe unten), nur von diesem Rechner aus erreichbar |
| `SovrelCaddy` oder `SovrelTunnel` | Der Dienst für HTTPS, wenn du ihn gewählt hast |

Nur Administratoren, Windows selbst und der eine Dienst, der eine Datei braucht, können
Einstellungen, Geheimnisse, Backups und Logs lesen.

## Alltägliche Befehle

Führe sie in einer PowerShell aus, die du **als Administrator** geöffnet hast. Die IT-Seite
(Admin → IT, **Host commands**) zeigt sie auch, mit Knöpfen zum Kopieren.

| Um… | Führe aus |
|---|---|
| zu sehen, was läuft | `sovrel status` |
| die ganze Installation zu prüfen | `sovrel doctor` |
| Sovrels Log zu lesen | `sovrel logs -n 200` (mitlesen: `-f`) |
| ein anderes Log zu lesen | `sovrel logs --backup`, `--update`, `--tunnel` oder `--caddy` |
| jetzt ein Backup zu machen | `sovrel backup` |
| die Backups aufzulisten | `sovrel restore` |
| Sovrel neu zu starten | `Restart-Service Sovrel` |
| das lokale Adminkonto zu sehen | `sovrel admin status` ([Lokaler Admin](Local-Admin.md)) |
| den zweiten Faktor eines Admins zu löschen | `sovrel mfa-reset "Character Name"` |
| die Versionen von PostgreSQL, Caddy und `cloudflared` zu sehen | `sovrel components` ([unten](#postgresql-caddy-and-cloudflared)) |
| auf ein neueres PostgreSQL zu wechseln | `sovrel upgrade postgres` ([unten](#postgresql-versions)) |

Jeder Befehl erklärt sich mit `--help`. Kennt PowerShell `sovrel` nicht, öffne ein neues
Fenster: der `PATH` wird beim Öffnen gelesen.

## Updates

```powershell
sovrel update
```

Es findet das neueste Release, prüft seine Signatur und fragt, bevor es anfängt. Dann macht es
ein Backup, stoppt Sovrel, aktualisiert die Datenbank, wechselt zum neuen Release und wartet, bis
es antwortet. Startet das neue Release nicht, stellt es Datenbank und altes Release im selben
Lauf von selbst wieder her und sagt, warum. `sovrel update --check` zeigt, was ein Update täte,
ohne etwas zu ändern.

**Bricht ein Update ab**, durch einen Neustart oder ein geschlossenes Terminal, führe `sovrel update`
noch einmal aus. Das schließt es ab; `sovrel rollback` macht es rückgängig.

**Ein Update zurücknehmen:** `sovrel rollback`. Hat das Update die Datenbank nicht geändert,
startet einfach das alte Release wieder, und nichts geht verloren. Hat es sie geändert, wird das
Backup von direkt vor dem Update wiederhergestellt, und alles seither Geschriebene ist weg; es
sagt dir vor der Frage, wie lange das her ist. Es braucht den geheimen Backup-Schlüssel:
`--key-file`, oder es bittet dich, ihn einzufügen.

**Automatische Updates:**

```powershell
sovrel update policy patch --window 03:00-05:00
```

`patch` nimmt nur Patch-Releases (0.7.0 auf 0.7.1), `all` jedes Release, `off` schaltet sie ab.
Das Zeitfenster ist in UTC. Eine Aufgabe in der Aufgabenplanung (`\Sovrel\Update`) schaut jede
Stunde nach, beginnend nach deinem ersten Update von Hand. Ein Release, das einen Handgriff
braucht, wird nie automatisch installiert; Sovrel sagt es stattdessen deinem Discord-Kanal
(`OPS_DISCORD_WEBHOOK` in `C:\ProgramData\Sovrel\backup.env`).

Ein Release, das hier fehlgeschlagen ist oder das du zurückgerollt hast, wird nicht noch einmal
automatisch installiert. Das nächste schon, oder du startest das Update von Hand.

Sobald sie eingerichtet sind, kannst du sie unter **Administration → IT** aus- und wieder einschalten
([so geht es](Server-Health.md#automatic-updates)).

Windows Update hält weiterhin Windows selbst aktuell. Nach einem Neustart starten Sovrels
Dienste von selbst, noch bevor sich jemand anmeldet.

### PostgreSQL, Caddy und cloudflared

Windows hat keine Paketverwaltung, die diese Programme aktuell hält, also macht Sovrel das. Jedes
Release nennt die Versionen, mit denen es getestet wurde, und `sovrel update` bringt sie am Ende
auf diesen Stand. Ohne ein Sovrel-Update geht das so:

```powershell
sovrel components          # was installiert ist und womit dieses Release getestet wurde
sovrel components update
```

Ein neueres PostgreSQL 18 bedeutet ein Backup und ein paar Minuten ohne Sovrel. Läuft ein neues
Caddy oder `cloudflared` nicht stabil, kommt das vorherige zurück. Ein PostgreSQL, das schon vor
Sovrel auf dem Rechner war, bleibt unangetastet.

## Backups

Jeden Tag läuft ein Backup (um 03:00 UTC, wenn du keine andere Stunde gewählt hast),
verschlüsselt für deinen Backup-Schlüssel. Die letzten 14 Tage bleiben in
`C:\ProgramData\Sovrel\backups`. Die IT-Seite zeigt das neueste.

**Eine Kopie außerhalb des Servers:** fülle die vier Zeilen `BACKUP_S3_*` in
`C:\ProgramData\Sovrel\backup.env` aus (jeder S3-kompatible Speicher: Cloudflare R2, Backblaze
B2, MinIO, AWS S3), führe dann `Restart-Service SovrelBackup` und `sovrel backup` aus und prüfe
`sovrel logs --backup`.

**Ein Backup wiederherstellen:**

```powershell
sovrel restore                       # auflisten
sovrel restore <file>.dump.age --key-file C:\path\to\backup.key
```

Es sichert zuerst die Datenbank, wie sie jetzt ist, setzt das Backup an ihre Stelle, bringt es
auf den Stand des laufenden Releases und startet Sovrel wieder. Mehr zu Schlüsseln:
[Schlüssel](Keys.md).

## PostgreSQL-Versionen

Neue Installationen bekommen PostgreSQL 18. Um auf eine neuere Version zu wechseln, die Sovrel
unterstützt (19):

```powershell
sovrel upgrade postgres --check   # was es täte
sovrel upgrade postgres
```

Es installiert die neue Version neben der alten. Sovrel ist währenddessen nicht erreichbar, bei
den meisten Seiten ein paar Minuten. Es macht zuerst ein Backup, kopiert die Datenbank und
vergleicht jede Tabelle Zeile für Zeile, bevor etwas umgestellt wird. Weicht etwas ab oder ist
Sovrel auf der neuen Version nicht gesund, startet es unverändert wieder auf der alten. Deine
Änderungen an der `postgresql.conf` der alten Version werden aufgelistet, damit du sie wieder
eintragen kannst. Das geht nur mit einem PostgreSQL, das Sovrels Setup installiert hat und in dem
keine anderen Datenbanken liegen.

Die alte Version bleibt gestoppt erhalten, damit du zurück kannst:

| Um… | Führe aus |
|---|---|
| zur alten Version zurückzugehen und alles seither Geschriebene zu behalten | `sovrel upgrade postgres --rollback` |
| die alte Version zu entfernen und ihren Platz freizugeben | `sovrel upgrade postgres --forget-old` |
| einen unterbrochenen Lauf abzuschließen | `sovrel upgrade postgres --resume` |
| einen unterbrochenen Lauf zurückzunehmen | `sovrel upgrade postgres --abort` |

Bis ein unterbrochener Lauf abgeschlossen oder zurückgenommen ist, starten `update`, `rollback`,
`restore`, `backup` und `setup` nicht.

## Eine Einstellung ändern

Die Adresse, den Weg der Piloten dorthin über HTTPS, den lokalen Port oder die EVE-Anwendung
änderst du mit einem Befehl am installierten Sovrel:

```powershell
sovrel setup --public-url https://auth.example.com
```

Die Optionen sind die der Installation (`--https`, `--port`, `--eve-client-id`, …). Alles, was von
der Einstellung abhängt, zieht mit: der Port von Sovrel, Caddy oder der Tunnel mit seinem
DNS-Eintrag und die Dienste. Setup zeigt vorher, was sich ändert, und fragt nach. Am Ende nennt es,
was nur du tun kannst, etwa die Callback-URL deiner EVE-Anwendung.

Für die anderen Einstellungen gilt: Öffne `C:\ProgramData\Sovrel\sovrel.env` in einem als Administrator gestarteten Editor (die
Einstellungen sind die aus [Konfiguration](Configuration.md)) und führe dann
`Restart-Service Sovrel` aus. Geheimnisse sind Dateien in
`C:\ProgramData\Sovrel\credentials\sovrel\`, eine je Geheimnis; nach einer Änderung startest du
genauso neu. Hast du den Cloudflare-Tunnel ohne Token gewählt, gib ihm später eins mit
`sovrel setup --tunnel-token <token>`. Wer die Seite betreibt und wie man diese Person erreicht,
für die Datenschutzseite, steht als `SITE_OPERATOR` und `SITE_CONTACT` in derselben Datei.

## Umzug von Docker

Beide Installationen nutzen dieselbe Datenbank, dasselbe Backup-Format und denselben
Vault-Schlüssel; ein Umzug ist also ein Backup und eine Wiederherstellung. Er geht auf einen
anderen Rechner: das Setup lehnt einen ab, auf dem Sovrel schon in Docker läuft.

**Den ganzen Umzug haben wir noch nicht getestet,** nur Backup und Wiederherstellung auf jeder Art
von Installation. Behalte den Docker-Server und seine Backups, bis der neue funktioniert.

Auf dem Docker-Server, im Installationsordner:

1. Stoppe Sovrel, damit nach dem Backup nichts mehr geschrieben wird:
   `docker compose stop sovrel`.
2. Mach ein Backup: `docker compose exec backup sh /usr/local/bin/backup.sh now`. Es ist die
   neueste Datei in `./backups`.
3. Kopiere diese Datei auf den neuen Rechner und notiere die Zeile `VAULT_MASTER_KEYS` aus
   `.env`. Du brauchst auch den geheimen Backup-Schlüssel, den du bei der Installation
   gespeichert hast.

Auf dem neuen Rechner, in einer PowerShell als Administrator:

4. Installiere mit dem [Befehl oben](#install), mit derselben öffentlichen Adresse, derselben
   EVE-Anwendung und demselben Zugangsweg. Gib dem Setup bei einem Cloudflare-Tunnel noch kein
   Token (Schritt 7).
5. Setze den alten Vault-Schlüssel an die Stelle des neuen, damit die ESI-Tokens im Backup
   lesbar sind:

    ```powershell
    Stop-Service Sovrel
    Set-Content C:\ProgramData\Sovrel\credentials\sovrel\vault-master-keys '<the VAULT_MASTER_KEYS value>' -NoNewline -Encoding ascii
    ```

6. Stelle das Backup wieder her. Das startet Sovrel wieder:

    ```powershell
    Copy-Item <file>.dump.age C:\ProgramData\Sovrel\backups\
    sovrel restore <file>.dump.age --key-file C:\path\to\backup.key
    ```

7. Lass dein DNS auf den neuen Rechner zeigen. Bei einem Cloudflare-Tunnel stoppe den alten
   Connector (`docker compose stop cloudflared`) und führe auf dem neuen Rechner
   `sovrel setup --tunnel-token <token>` mit demselben Connector-Token aus.
8. Melde dich an und prüfe Admin → IT. Behalte die Docker-Installation gestoppt, bis du sicher
   bist.

## Sovrel entfernen

`sovrel service remove` entfernt Sovrels Dienste, die geplante Aufgabe und die Firewall-Regeln.
Deine Daten bleiben in `C:\ProgramData\Sovrel` und in PostgreSQL, und `sovrel setup` bringt die
Installation zurück.

Um alles endgültig zu entfernen, deinstalliere PostgreSQL unter Windows-Einstellungen → Apps,
sofern nichts anderes es nutzt, und lösche dann `C:\Program Files\Sovrel` und
`C:\ProgramData\Sovrel`. Damit sind auch die Backups auf diesem Rechner und der Vault-Schlüssel
gelöscht. PostgreSQLs Deinstallation lässt den Datenordner unter `C:\Program Files\PostgreSQL`
zurück; den löschst du selbst.

## Wenn etwas nicht stimmt

Beginne mit `sovrel doctor`: es prüft die Dienste, die Einstellungen und ihre Berechtigungen, den
Zustand, das neueste Backup, die Uhr und den freien Platz und sagt zu jedem Problem, was zu tun
ist. Dann die Logs (`sovrel logs`) und die [Fehlersuche](Troubleshooting.md). Ein Dienst, der
nicht startet, hinterlässt auch einen Eintrag in der Ereignisanzeige, unter Windows-Protokolle →
Anwendung. Wenn du um Hilfe bittest, sag, dass es die Windows-Installation ohne Docker ist, und
leg `sovrel status` bei.
