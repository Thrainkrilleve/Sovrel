<!-- Übersetzung von Upgrading.md. Entwurf, noch nicht von Muttersprachlern geprüft. -->

# Aktualisieren

Eine Installation auf ein neues Sovrel-Release bringen.

## Upgrades

Vor jedem Upgrade:

1. Lies die Release Notes auf der [Release-Seite](https://github.com/Thrainkrilleve/Sovrel/releases)
   auf neue Einstellungen.
2. Mach ein Datenbank-Backup: `docker compose exec backup sh /usr/local/bin/backup.sh now`.
   Ein Release, das Backups verschlüsselt, verweigert das, bis `BACKUP_AGE_RECIPIENT` gesetzt ist.
   Mach das zuerst ([Backups](Backups.md#before-you-update-an-existing-install)), sonst schlägt der
   nächtliche Job fehl. Es gibt keinen Klartext-Ersatz.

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
docker compose up -d --build
```

Häng bei beiden `--profile caddy` an, wenn du das eingebaute Caddy nutzt. `--build` baut das
Backup-Image auf diesem Rechner neu. `docker compose up -d` allein behält ein vorhandenes
`sovrel-backup`-Image, und ein Image von vor `age` schlägt dann jede Nacht fehl. Nur diesen
Dienst neu bauen: `docker compose up -d --build backup`. Dasselbe `up` baut auch das kleine
`cloudflared`-Image neu, wenn sich seine Version ändert.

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

### Upgrade auf 0.6.0 und 0.6.1

Von 0.5.x (0.5.1 oder 0.5.0). Es gibt keinen PostgreSQL-Upgrade-Schritt. Diese Schritte gelten für 0.6.0 und 0.6.1. Mach die Schritte oben, und zusätzlich diese.

1. **Backup-Schlüssel, vor `docker compose up`.** Setze `BACKUP_AGE_RECIPIENT` wie unter
   [Backups](Backups.md#before-you-update-an-existing-install). Solange er fehlt, schlägt jeder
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
