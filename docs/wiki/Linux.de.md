<!-- SPDX-FileCopyrightText: 2026 Thrainkrilleve -->
<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<!-- Übersetzung von Linux.md (Entwurf, noch nicht von Muttersprachlern geprüft). Bei Änderungen an Linux.md bitte hier nachziehen. -->

# Linux ohne Docker (Vorschau)

Sovrel kann auch direkt auf einem Linux-Server als Systemdienst laufen, ganz ohne Docker. Ein
Befehl installiert Sovrel, PostgreSQL 18, tägliche verschlüsselte Backups und HTTPS (Caddy oder
einen Cloudflare-Tunnel) und hinterlässt eine funktionierende Anmeldeseite.

**Das ist eine Vorschau.** Docker Compose ([Installation](Installation.md)) bleibt der Standard
und der am besten getestete Weg. Nimm Linux ohne Docker, wenn du kein Docker auf dem Server
willst oder auf einem kleinen VPS weniger bewegliche Teile möchtest. Beide nutzen dieselbe
Datenbank, dieselben Backups und Schlüssel, du kannst also
[von einem zum anderen umziehen](#moving-from-docker).

## Bevor du anfängst

- **Ein getestetes System:** Debian 12 oder 13 oder Ubuntu 24.04 oder 26.04, auf `amd64`. Auf
  `arm64` ist nur Debian 13 vollständig getestet. Andere auf Debian basierende Systeme mit glibc
  2.36 oder neuer funktionieren vielleicht; das Setup sagt dir, dass sie nicht getestet sind
  ([was wir getestet haben](Requirements.md#what-we-have-tested)). Ubuntu 22.04,
  Debian 11 und Alpine funktionieren nicht. Der Rest der [Voraussetzungen](Requirements.md)
  (Speicher, Platte, Netzwerk) ist wie bei Docker.
- **Eine virtuelle Maschine oder ein echter Server,** kein Container. systemd kann Sovrel in den
  meisten Containern seine Geheimnisse nicht übergeben; das Setup prüft das und hört auf, bevor
  es etwas ändert.
- **`sudo` (root).** Das Setup fügt Pakete, Benutzer und Dienste hinzu.
- **Kein Server, auf dem Sovrel schon in Docker läuft.** Für einen Umzug siehe
  [Umzug von Docker](#moving-from-docker).
- **Eine EVE-Anwendung,** angelegt wie in
  [Installation, Schritt 1](Installation.md#1-register-an-eve-application). Halte ihre Client ID
  und ihren Secret Key bereit.
- **Wie Piloten Sovrel erreichen:** ein Cloudflare-Tunnel (eine Domain bei Cloudflare, keine
  offenen Ports), Caddy (Ports 80 und 443 offen, DNS zeigt auf den Server), ein Proxy, den du
  schon betreibst, oder gar keine Adresse, zum Ausprobieren auf dem Server selbst.

## Installieren

Führe das auf dem Server aus:

```bash
curl -fsSL https://github.com/Thrainkrilleve/Sovrel/releases/latest/download/install.sh | sudo sh
```

Um das Skript vorher zu lesen:

```bash
curl -fsSLO https://github.com/Thrainkrilleve/Sovrel/releases/latest/download/install.sh
less install.sh
sudo sh install.sh
```

Das Skript prüft den Server, lädt das neueste Release dafür herunter und prüft es gegen die
signierte Dateiliste des Releases. Ist [`cosign`](https://docs.sigstore.dev/cosign/system_config/installation/)
installiert, prüft es auch die Signatur; mit `SOVREL_REQUIRE_SIGNATURE=1` bricht es ohne
`cosign` ab. Dann startet es `sovrel setup`, das:

1. **Seine Fragen stellt,** im Terminal: die öffentliche Adresse, die EVE-Anwendung und wie
   Piloten Sovrel erreichen. `sudo sovrel setup --web` stellt sie stattdessen auf einer Seite
   (auf `127.0.0.1` des Servers; von deinem eigenen Rechner aus vorher
   `ssh -L 9000:127.0.0.1:9000 <server>`).
2. **Seinen Plan zeigt:** jedes Paket, jeden Benutzer, jede Datei und jeden Dienst, den es
   hinzufügt. Nichts ändert sich, bis du zustimmst.
3. **Alles installiert und startet,** das erste Backup anlegt und das Ergebnis prüft.
4. **Den geheimen Backup-Schlüssel einmal zeigt.** Backups werden damit verschlüsselt, und der
   Server behält ihn nicht. Speichere ihn jetzt in einem Passwortmanager oder sonst außerhalb des
   Servers: Ohne ihn lässt sich kein Backup wiederherstellen.
5. **Den Setup-Link zeigt.** Öffne ihn und melde dich mit EVE an: Dieser Charakter wird
   Superadmin. Er funktioniert einmal.

Eine geskriptete Installation ist eine Zeile. Jede Frage hat eine Option
(`sovrel setup --help`):

```bash
curl -fsSL https://github.com/Thrainkrilleve/Sovrel/releases/latest/download/install.sh \
  | sudo EVE_CLIENT_ID=... EVE_CLIENT_SECRET=... sh -s -- \
    --public-url https://auth.example.com --https caddy --yes
```

Ein späteres erneutes `sudo sovrel setup` repariert die Installation: Es stellt fehlende oder
geänderte Dienste, Ordner und Rechte wieder her und fragt nichts.

## Was wohin kommt

| | |
|---|---|
| `/opt/sovrel/releases/<version>` | Die Releases auf der Platte (das laufende und das vorherige) |
| `/opt/sovrel/current` | Zeigt auf das laufende Release; `/usr/local/bin/sovrel` ist ein Link darauf |
| `/etc/sovrel/sovrel.env` | Einstellungen ([Konfiguration](Configuration.md)) |
| `/etc/sovrel/credentials/` | Die Geheimnisse: der Vault-Schlüssel, der EVE Secret Key, das Token des Setup-Links (nur root) |
| `/etc/sovrel/backup.env` | Die Einstellungen des Backups, auch die Kopie außer Haus |
| `/var/lib/sovrel/backups` | Die täglichen Backups, verschlüsselt |
| `/var/lib/sovrel/state` | Das Update-Protokoll |
| `sovrel.service` | Sovrel, als Benutzer `sovrel`, von systemd abgeschottet |
| `sovrel-backup.timer` | Das tägliche Backup |
| `postgresql@18-main` | PostgreSQL 18 (oder die Version, auf die du gewechselt hast, siehe unten), nur über seinen lokalen Socket erreichbar, ohne Passwörter |
| `caddy.service` oder `sovrel-cloudflared.service` | HTTPS, wenn du es gewählt hast |

## Alltägliche Befehle

Die IT-Seite (Admin → IT, **Host commands**) zeigt sie auch, mit Kopier-Buttons.

| Um… | Ausführen |
|---|---|
| zu sehen, was läuft | `sudo sovrel status` |
| die ganze Installation zu prüfen | `sudo sovrel doctor` |
| das Log von Sovrel zu lesen | `sudo sovrel logs -n 200` (mitlesen: `-f`) |
| ein anderes Log zu lesen | `sudo sovrel logs --backup`, `--update`, `--tunnel` oder `--caddy` |
| jetzt ein Backup zu machen | `sudo sovrel backup` |
| die Backups aufzulisten | `sudo sovrel restore` |
| das lokale Admin-Konto zu sehen | `sudo sovrel admin status` ([Lokaler Admin](Local-Admin.md)) |
| den zweiten Faktor eines Admins zu löschen | `sudo sovrel mfa-reset "Character Name"` |

Jeder Befehl erklärt sich mit `--help`.

## Updates

```bash
sudo sovrel update
```

Es findet das neueste Release, prüft seine Signatur und fragt, bevor es anfängt. Dann macht es
ein Backup, stoppt Sovrel, aktualisiert die Datenbank, wechselt auf das neue Release und wartet,
bis es antwortet. Startet das neue Release nicht, stellt es Datenbank und altes Release im selben
Lauf von selbst wieder her und sagt, warum. `sudo sovrel update --check` zeigt, was ein Update
tun würde, ohne etwas zu ändern.

**Bricht ein Update ab**, durch einen Neustart oder ein geschlossenes Terminal, führe `sudo sovrel update`
noch einmal aus. Das schließt es ab; `sudo sovrel rollback` macht es rückgängig.

**Ein Update rückgängig machen:** `sudo sovrel rollback`. Hat das Update die Datenbank nicht
geändert, startet einfach das alte Release wieder und nichts geht verloren. Hat es sie geändert,
wird das Backup von direkt vor dem Update wiederhergestellt; alles seitdem Geschriebene geht
verloren. Es sagt dir vorher, wie lange das her ist. Es braucht den geheimen Backup-Schlüssel:
`--key-file`, oder es bittet dich, ihn einzufügen.

**Automatische Updates:**

```bash
sudo sovrel update policy patch --window 03:00-05:00
```

`patch` nimmt nur Patch-Releases (0.7.0 auf 0.7.1), `all` jedes Release, `off` schaltet sie ab.
Das Zeitfenster ist in UTC. Ein stündlicher Timer prüft, ab deinem ersten Update von Hand. Ein
Release mit einem manuellen Schritt wird nie automatisch installiert; Sovrel sagt stattdessen
deinem Discord-Kanal Bescheid (`OPS_DISCORD_WEBHOOK` in `/etc/sovrel/backup.env`).

Ein Release, das hier fehlgeschlagen ist oder das du zurückgerollt hast, wird nicht noch einmal
automatisch installiert. Das nächste schon, oder du startest das Update von Hand.

Sobald sie eingerichtet sind, kannst du sie unter **Administration → IT** aus- und wieder einschalten
([so geht es](Server-Health.md#automatic-updates)).

## Backups

Jeden Tag läuft ein Backup (um 03:00 UTC, wenn du keine andere Stunde gewählt hast),
verschlüsselt mit deinem Backup-Schlüssel; die letzten 14 Tage bleiben in
`/var/lib/sovrel/backups`. Die IT-Seite zeigt das neueste.

**Eine Kopie außerhalb des Servers:** Fülle die vier `BACKUP_S3_*`-Zeilen in
`/etc/sovrel/backup.env` aus (jeder S3-kompatible Speicher: Cloudflare R2, Backblaze B2, MinIO,
AWS S3), führe dann `sudo sovrel backup` aus und prüfe
`sudo sovrel logs --backup`.

**Ein Backup wiederherstellen:**

```bash
sudo sovrel restore                       # list them
sudo sovrel restore <file>.dump.age --key-file /path/to/backup.key
```

Es sichert zuerst die Datenbank, wie sie jetzt ist, setzt das Backup an ihre Stelle, bringt es
auf den Stand des laufenden Releases und startet Sovrel wieder. Mehr zu Schlüsseln:
[Schlüssel](Keys.md).

## PostgreSQL-Versionen

Neue Installationen bekommen PostgreSQL 18. Wechsel auf eine neuere Version, die Sovrel
unterstützt (19):

```bash
sudo sovrel upgrade postgres --check   # zeigt, was passieren würde
sudo sovrel upgrade postgres
```

Sovrel ist während des Kopierens nicht erreichbar, bei den meisten Seiten etwa eine Minute. Es
sichert zuerst, kopiert die Datenbank in die neue Version neben der alten und vergleicht jede
Tabelle Zeile für Zeile, bevor irgendetwas umgeschaltet wird. Weicht etwas ab oder ist Sovrel auf
der neuen Version nicht gesund, startet es wieder unverändert auf der alten. Einstellungen im
Ordner `conf.d` der alten Version werden übernommen; andere Änderungen an ihrer
`postgresql.conf` werden aufgelistet, damit du sie wieder einträgst.

Die alte Version bleibt gestoppt erhalten, damit du zurück kannst:

| Um… | Ausführen |
|---|---|
| Zur alten Version zurückzukehren, mit allem, was seitdem geschrieben wurde | `sudo sovrel upgrade postgres --rollback` |
| Die alte Version zu entfernen und ihren Platz freizugeben | `sudo sovrel upgrade postgres --forget-old` |
| Einen unterbrochenen Lauf abzuschließen | `sudo sovrel upgrade postgres --resume` |
| Einen unterbrochenen Lauf rückgängig zu machen | `sudo sovrel upgrade postgres --abort` |

Bis ein unterbrochener Lauf abgeschlossen oder rückgängig gemacht ist, starten `update`,
`rollback`, `restore`, `backup` und `setup` nicht.

## Eine Einstellung ändern

Die Adresse, den Weg der Piloten dorthin über HTTPS, den lokalen Port oder die EVE-Anwendung
änderst du mit einem Befehl am installierten Sovrel:

```bash
sudo sovrel setup --public-url https://auth.example.com
```

Die Optionen sind die der Installation (`--https`, `--port`, `--eve-client-id`, …). Alles, was von
der Einstellung abhängt, zieht mit: der Port von Sovrel, Caddy oder der Tunnel mit seinem
DNS-Eintrag und die Dienste. Setup zeigt vorher, was sich ändert, und fragt nach. Am Ende nennt es,
was nur du tun kannst, etwa die Callback-URL deiner EVE-Anwendung.

Für die anderen Einstellungen gilt: Bearbeite `/etc/sovrel/sovrel.env` (die Einstellungen aus [Konfiguration](Configuration.md)),
dann `sudo systemctl restart sovrel`. Geheimnisse sind Dateien in `/etc/sovrel/credentials/`,
eine pro Geheimnis; nach einer Änderung genauso neu starten. Hast du den Cloudflare-Tunnel ohne
Token gewählt, gib ihm später eins mit `sudo sovrel setup --tunnel-token <token>`. Wer die Seite
betreibt und wie man sie erreicht, für die Datenschutzerklärung, sind `SITE_OPERATOR` und
`SITE_CONTACT` in derselben Datei.

## Umzug von Docker

Beide Installationen nutzen dieselbe Datenbank, dasselbe Backup-Format und denselben
Vault-Schlüssel, ein Umzug ist also ein Backup und eine Wiederherstellung. Er geht auf einen neuen
Server: Das Setup lehnt einen Server ab, auf dem Sovrel schon in Docker läuft.

**Den ganzen Umzug haben wir noch nicht getestet,** nur Backup und Wiederherstellung auf jeder Art
von Installation. Behalte den Docker-Server und seine Backups, bis der neue funktioniert.

Auf dem Docker-Server, im Installationsordner:

1. Stoppe Sovrel, damit nach dem Backup nichts mehr geschrieben wird: `docker compose stop sovrel`.
2. Mach ein Backup: `docker compose exec backup sh /usr/local/bin/backup.sh now`. Die neueste
   Datei in `./backups` ist es.
3. Kopiere diese Datei auf den neuen Server und notiere die Zeile `VAULT_MASTER_KEYS` aus `.env`.
   Du brauchst auch den geheimen Backup-Schlüssel, den du bei der Installation gespeichert hast.

Auf dem neuen Server:

4. Installiere mit der [Zeile oben](#install), mit derselben öffentlichen Adresse, derselben
   EVE-Anwendung und demselben Zugangsweg. Für einen Cloudflare-Tunnel gib dem Setup noch kein
   Token (Schritt 7).
5. Setze den alten Vault-Schlüssel anstelle des neuen ein, damit die ESI-Tokens im Backup lesbar
   sind:

    ```bash
    sudo systemctl stop sovrel
    sudo sh -c 'umask 077; printf "%s" "<the VAULT_MASTER_KEYS value>" > /etc/sovrel/credentials/vault-master-keys'
    ```

6. Stelle das Backup wieder her. Das startet Sovrel wieder:

    ```bash
    sudo cp <file>.dump.age /var/lib/sovrel/backups/
    sudo sovrel restore <file>.dump.age --key-file /path/to/backup.key
    ```

7. Lass dein DNS auf den neuen Server zeigen. Bei einem Cloudflare-Tunnel stoppe den alten
   Connector (`docker compose stop cloudflared`) und führe auf dem neuen Server
   `sudo sovrel setup --tunnel-token <token>` mit demselben Connector-Token aus.
8. Melde dich an und prüfe Admin → IT. Behalte die Docker-Installation, gestoppt, bis du sicher
   bist.

## Wenn etwas nicht stimmt

Fang mit `sudo sovrel doctor` an: Es prüft die Dienste, die Einstellungen und ihre Rechte, die
Gesundheit, das neueste Backup, die Uhr und den freien Platz und sagt zu jedem Problem, was zu
tun ist. Dann die Logs (`sudo sovrel logs`) und [Fehlerbehebung](Troubleshooting.md). Wenn du um
Hilfe bittest, sag, dass es die Linux-Installation ohne Docker ist, und häng
`sudo sovrel status` an.
