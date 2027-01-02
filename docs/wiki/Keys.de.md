<!-- Übersetzung von Keys.md. Entwurf, noch nicht von Muttersprachlern geprüft. -->

# Schlüssel und Geheimnisse

Den Vault-Schlüssel, der ESI-Tokens verschlüsselt, und das Geheimnis der EVE-Anwendung rotieren. Der Backup-Schlüssel ist ein anderer Schlüssel.

**Ohne Docker?** Diese Seite zeigt die Docker-Befehle. [Was du ohne Docker ausführst](Operations.md#without-docker).

## The backup key

Tägliche Dumps werden an einen öffentlichen age-Empfänger verschlüsselt (`BACKUP_AGE_RECIPIENT`). Der geheime Schlüssel (`AGE-SECRET-KEY-PQ-1…` in der Datei von `age-keygen`) entschlüsselt die Datei. Das ist nicht `VAULT_MASTER_KEYS`. Er gehört in den Passwort-Manager, nicht auf den Server. Der laufende Backup-Dienst darf ihn nicht haben. Hänge ihn nur für `restore.sh` ein. Nach einer Wiederherstellung brauchst du beide: der age-Schlüssel öffnet die Datei, der Vault-Schlüssel die ESI-Tokens. Erzeugen und Wechseln steht in [Backups](Backups.md). Ein neuer Empfänger verschlüsselt neue Dateien; behalte jeden alten Geheimschlüssel, zu dem es noch eine Datei gibt.

## Den Vault-Schlüssel rotieren

Rotiere, wenn jemand geht, der den Schlüssel hatte, oder nach Plan.

1. Erzeuge einen neuen Schlüssel ([Installation → Ohne Installer installieren](Installation.md#install-without-the-installer)).
2. **Füge** ihn mit einer höheren Version hinzu und behalte den alten: `VAULT_MASTER_KEYS=1:<old>,2:<new>`.
3. Führe `docker compose up -d` aus (Compose erstellt `sovrel` mit dem neuen Wert neu). Neue und erneuerte Tokens werden mit Schlüssel 2 verschlüsselt. Bestehende Tokens lassen sich weiter mit Schlüssel 1 entschlüsseln.
4. Lass Schlüssel 1 eingetragen, während die Tokens umziehen. Ein Token wird mit Schlüssel 2 neu
   verschlüsselt, sobald es erneuert wird, und der tägliche Erneuerungslauf erneuert jedes nutzbare Token,
   also ist nach ein bis zwei Tagen jedes nutzbare Token auf Schlüssel 2. Prüfe das mit
   `docker compose exec postgres psql -U sovrel_owner -d sovrel -c "SELECT key_version, count(*) FROM esi_tokens WHERE status IN ('valid','missing_scopes') GROUP BY 1;"`
   Zeigt das nur noch Version 2, kann Schlüssel 1 weg. Widerrufene Tokens bleiben eventuell auf Schlüssel 1;
   sie sind ohnehin unbrauchbar.

Außerdem:
- Sovrels OIDC-Signaturschlüssel ziehen beim Start von Sovrel auf den neuen Schlüssel um.
- Das gespeicherte Cloudflare-API-Token (Admin → Tunnel) zieht beim Start von Sovrel auf den neuen Schlüssel um.
  Das Connector-Token wird nie gespeichert, der Tunnel läuft also weiter.
- Wer beim Neustart gerade mitten in der Anmeldung ist, muss neu anfangen (sein Anmelde-Cookie
  war mit dem alten Schlüssel geschützt). Bestehende Sitzungen sind nicht betroffen.
- **Schlüssel komplett verloren?** Setze einen neuen Schlüssel `1:<new>`. Jedes gespeicherte Token wird
  unbrauchbar, Piloten müssen sich also anmelden und ihre Twinks neu verknüpfen. Ihre Konten und Charaktere bleiben erhalten.

## Das EVE-Secret rotieren

1. Öffne auf developers.eveonline.com deine Anwendung und erzeuge den Secret Key neu.
2. Aktualisiere `EVE_CLIENT_SECRET` in der `.env` und führe `docker compose up -d` aus. Anmeldungen, die
   vor dem Neustart begonnen wurden, können einmal fehlschlagen.
