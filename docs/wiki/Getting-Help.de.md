<!-- Übersetzung von Getting-Help.md (Entwurf, noch nicht von Muttersprachlern geprüft). Bei Änderungen an Getting-Help.md bitte hier nachziehen. -->

# Hilfe bekommen

## Bevor du fragst

1. Suche in der [Fehlerbehebung](Troubleshooting.md) nach dem genauen Fehlertext.
2. Durchsuche den [Sovrel-Discord](https://discord.gg/SpJGhxCha2), die [GitHub-Issues](https://github.com/Thrainkrilleve/Sovrel/issues?q=is%3Aissue) und die [GitHub-Diskussionen](https://github.com/Thrainkrilleve/Sovrel/discussions). Vielleicht hat es schon jemand gelöst. Ein eigenes Hilfe-Forum gibt es nicht.
3. Schau auf <https://status.eveonline.com>. Wenn SSO oder ESI von CCP ausgefallen sind, kann Sovrel das nicht beheben.

## Auf Discord fragen

Der Projekt-Discord ist [Sovrel Discord](https://discord.gg/SpJGhxCha2).
Poste dort, **eine Nachricht pro Problem**, mit dieser Vorlage:

```
**What I was doing:**
(e.g. "first install, signing in for the first time")

**What happened:**
(exact error text or a screenshot — see "Never share" below)

**What I expected:**

**Setup:**
- Sovrel version: (shown on Admin → IT, or the release you installed)
- Image: (the `SOVREL_IMAGE` digest, if set)
- OS, and with or without Docker: (e.g. Ubuntu 24.04 with Docker Engine, Windows Server 2025 without Docker)
- In front of Sovrel: (Cloudflare Tunnel / built-in Caddy / my own proxy / nothing)

**IT page:** (screenshot of Admin → IT, if you can sign in)

**Log:** (the 20–30 lines around the error, see "Sharing logs safely")

**What I've tried:**
```

Wenn das Problem gelöst ist, antworte mit der Lösung, damit die nächste Person die Antwort findet.

## Ein GitHub-Issue eröffnen

Für einen Bug oder einen Feature-Wunsch eröffne ein Issue auf
[GitHub](https://github.com/Thrainkrilleve/Sovrel/issues/new/choose). Gib dieselben Angaben an wie
in der Discord-Vorlage oben. Issues sind öffentlich, also gilt die Liste „Niemals teilen“ unten.

Eine Sicherheitslücke gefunden? Eröffne kein Issue. Melde sie vertraulich, wie in der
[Sicherheitsrichtlinie](https://github.com/Thrainkrilleve/Sovrel/security/policy) beschrieben.

## Niemals teilen

Das sind **Geheimnisse**. Wer sie hat, kann sich als die Anwendung deiner Allianz ausgeben oder
die Daten von Piloten lesen:

- Die Datei `.env` oder irgendeine Zeile daraus
- `VAULT_MASTER_KEYS`
- `EVE_CLIENT_SECRET`
- `POSTGRES_PASSWORD` und `POSTGRES_APP_PASSWORD`
- `CLOUDFLARE_TUNNEL_TOKEN`, das Cloudflare-API-Token und die `DISCORD_*`-Geheimnisse
- Cookies (`sovrel_session`) oder alles, was aus den Entwicklertools des Browsers kopiert wurde
- Datenbank-Dumps oder Zeilen aus `esi_tokens`

Deine **Client ID** und deine **öffentliche URL** darfst du teilen.

Aus Versehen ein Geheimnis gepostet? Lösch die Nachricht und wechsle dann das Geheimnis: Erzeuge
den EVE Secret Key auf developers.eveonline.com neu, ändere das Datenbankpasswort oder wechsle
den Vault-Schlüssel ([Betrieb](Keys.md#rotating-the-vault-key)).

## Logs sicher teilen

Sovrel schreibt nie Geheimnisse oder Tokens ins Log. Es schreibt aber **Charakter-IDs** und
**IP-Adressen**. Für einen öffentlichen Kanal ersetze IPs durch `x.x.x.x`.

```bash
docker compose logs --no-color --since 15m sovrel | sed -E 's/[0-9]+\.[0-9]+\.[0-9]+\.[0-9]+/x.x.x.x/g' > sovrel-log.txt
```

Unter Windows (PowerShell):

```powershell
docker compose logs --no-color --since 15m sovrel | ForEach-Object { $_ -replace '\d+\.\d+\.\d+\.\d+','x.x.x.x' } | Set-Content sovrel-log.txt
```

Ohne Docker nimmst du `sudo sovrel logs -n 500` (Linux) oder `sovrel logs -n 500` (Windows) statt
`docker compose logs --no-color --since 15m sovrel`.

Für mehr Details schalte zuerst das Debug-Logging ein ([Betrieb → Logs](Server-Health.md#logs)),
stelle das Problem nach und sammle dann das Log.

## Ist es ein Bug?

| Es ist wahrscheinlich die **Konfiguration**, wenn … | Es ist wahrscheinlich ein **Bug**, wenn … |
|---|---|
| Es hat auf dieser Installation nie funktioniert | Es hat funktioniert und ist nach einem Upgrade ohne Konfigurationsänderung kaputtgegangen |
| Die IT-Seite zeigt eine Warnung | Das Log zeigt `ERROR` mit einer Datenbankmeldung, oder einen Absturz/Panic |
| Der Fehler steht in der Fehlerbehebung | Dieselben Schritte scheitern auf einer frischen Testinstallation |

Melde Bugs als GitHub-Issue im Sovrel-Repository oder im Discord, mit derselben
Vorlage. Eine Absturz- oder Panic-Meldung ist das Nützlichste, was du mitschicken kannst.

## Was du erwarten kannst

Hilfe kommt von Freiwilligen. Ein klarer Beitrag mit ausgefüllter Vorlage wird zuerst
beantwortet. Bei etwas Dringendem („niemand in der Allianz kann sich anmelden“) schreib das in
den Titel.
