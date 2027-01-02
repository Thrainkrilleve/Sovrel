<!-- Übersetzung von Tunnel.md. Entwurf, noch nicht von Muttersprachlern geprüft. -->

# Cloudflare-Tunnel

Was Admin → Tunnel tut, wenn der Tunnel schon steht. Das Anlegen steht in der Installationsanleitung.

**Ohne Docker?** Diese Seite zeigt die Docker-Befehle. [Was du ohne Docker ausführst](Operations.md#without-docker).

## Tunnel

**Admin → Tunnel** (nur Superadmins) erstellt den Cloudflare-Tunnel und seinen DNS-Eintrag; siehe
[Installation, Option A](Installation.md#option-a-cloudflare-tunnel-no-open-ports).
`cloudflared` ist ein eigener Container. Diese Seite startet ihn nicht und zeigt nicht das
Log des Connectors.

- **Create** speichert das Cloudflare-API-Token, mit dem Vault-Schlüssel versiegelt, und zeigt das
  Connector-Token einmal, ohne es zu speichern. Trag das Connector-Token in
  `CLOUDFLARE_TUNNEL_TOKEN` ein und führe `docker compose up -d` aus. Der Dienst des öffentlichen Hostnamens ist
  `http://sovrel:8080`.
- **Change** verlegt den Tunnel auf einen anderen Hostnamen. Lass das Token leer, um das gespeicherte zu nutzen,
  oder füge ein neues Token ein, um es zu ersetzen (zum Beispiel nachdem du das Token bei Cloudflare erneuert hast). Kopiere
  das neue Connector-Token nach `CLOUDFLARE_TUNNEL_TOKEN`.
- **Remove** löscht den Tunnel und seinen DNS-Eintrag bei Cloudflare mit dem gespeicherten Token und
  löscht das gespeicherte Token. Lehnt Cloudflare einen Teil davon ab (eine Verbindung besteht noch oder das
  Token wurde widerrufen), listet die Seite, was von Hand zu löschen bleibt. Stopp zuerst den Connector
  mit `docker compose stop cloudflared`. Es gibt keinen Knopf, der den Connector aus
  Sovrel heraus abschaltet.
- **Den Vault-Schlüssel rotieren** zieht das gespeicherte API-Token beim Start von Sovrel auf den neuen Schlüssel um
  („Cloudflare API token re-sealed with the new vault key“ im Log). Wird der Schlüssel, mit dem es
  versiegelt war, vorher entfernt, fragt die Seite erneut nach dem Token.
- Starte den Connector mit `docker compose restart cloudflared` neu.

Jede Änderung steht im Audit-Log (`tunnel.*`). Ist `CLOUDFLARE_TUNNEL_TOKEN` gesetzt (das Connector-
Token, die lange Zeichenkette `eyJ...`, nicht die Tunnel-ID), bleibt die Seite schreibgeschützt; ändere den
Tunnel dann im Cloudflare-Dashboard. Der Dienst des öffentlichen Hostnamens muss
`http://sovrel:8080` sein.
