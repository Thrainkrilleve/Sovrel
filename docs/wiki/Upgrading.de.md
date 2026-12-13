<!-- Übersetzung von Upgrading.md. Entwurf, noch nicht von Muttersprachlern geprüft. -->

# Aktualisieren

Eine Installation auf ein neues Sovrel-Release bringen.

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
