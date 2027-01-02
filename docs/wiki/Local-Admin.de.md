<!-- Übersetzung von Local-Admin.md. Entwurf, noch nicht von Muttersprachlern geprüft. -->

# Lokales Admin-Konto

Ein Superadmin, der sich ohne EVE anmeldet, für den Fall, dass die EVE-Anmeldung ausfällt.

**Ohne Docker?** Diese Seite zeigt die Docker-Befehle. [Was du ohne Docker ausführst](Operations.md#without-docker).

## Lokales Admin-Konto

Ein optionaler Superadmin, der sich ohne EVE anmeldet, für den Fall, dass die EVE-Anmeldung ausfällt oder sich kein EVE-
Superadmin anmelden kann. Es gibt keinen, bis du einen anlegst. Er hat keine Charaktere, kann Discord nicht
verknüpfen, sich nicht bei externen Apps anmelden und erscheint nicht unter Benutzer. Er kann jede Admin-
Seite und jede Add-on-Seite öffnen, und jede seiner Aktionen steht unter seinem Benutzernamen im Audit-Log.

Leg ihn auf dem Server an (einer pro Installation):

```bash
docker compose exec sovrel core-api admin init
```

Er fragt nach einem Benutzernamen und einem Passwort (mindestens 15 Zeichen), zeigt einen QR-Code für eine
Authenticator-App, prüft einen Code aus der App und gibt dann zehn Wiederherstellungscodes aus. Bewahre die
Wiederherstellungscodes offline auf, getrennt vom Passwort: Sie werden einmal angezeigt. `PUBLIC_URL` muss
`https` sein (oder eine Loopback-Adresse bei einer Testinstallation).

Melde dich unter `/admin-login` mit Benutzername, Passwort und einem Code aus der App an. Ein Wiederherstellungscode
funktioniert anstelle des App-Codes, jeder einmal; diese Sitzung kann nur einen neuen Passkey oder
Authenticator unter **Sicherheit** hinzufügen, bis sie das getan hat. Sitzungen halten höchstens 8 Stunden und enden nach
15 Minuten Untätigkeit. Jede Admin-Aktion, die einen zweiten Faktor verlangt, verlangt ihn auch vom lokalen Konto,
ohne Schonfrist.

Aktionen, die Geheimnisse bewegen oder Rechte vergeben, brauchen einen Passkey; ein Code aus der App reicht dafür nicht.
Beispiele: ein Add-on installieren, das Secret einer App ändern, den Tunnel ändern, jemanden zum Superadmin machen. Füge
vorher unter **Sicherheit** einen Passkey hinzu. **Sicherheit** erzeugt auch neue Wiederherstellungscodes (die alten funktionieren dann nicht mehr).

Fünf fehlgeschlagene Anmeldungen für einen Benutzernamen oder zwanzig von einer Adresse in 15 Minuten sperren die Anmeldung für
15 Minuten. Die Seite zeigt in beiden Fällen dieselbe Meldung.

Auf dem Server:

| Befehl | Was er tut |
|---|---|
| `core-api admin status` | Zeigt das Konto, seine Faktoren und unbenutzte Wiederherstellungscodes |
| `core-api admin disable` | Sperrt die Anmeldung und beendet seine Sitzungen |
| `core-api admin enable` | Schaltet es wieder ein; fragt nach einem Code aus seiner Authenticator-App |
| `core-api admin password` | Setzt ein neues Passwort und beendet seine Sitzungen |
| `core-api admin reset-mfa` | Entfernt seine Passkeys und den Authenticator, erzeugt einen neuen Authenticator und neue Wiederherstellungscodes |
| `core-api admin recovery-codes` | Gibt neue Wiederherstellungscodes aus; die alten funktionieren nicht mehr |

Führe sie mit `docker compose exec sovrel …` aus. Wer diese Befehle ausführen kann, kann die Installation
übernehmen, genau wie jeder mit Datenbankzugriff. Audit-Log-Einträge: `local_admin.created`,
`.enabled`, `.disabled`, `.login`, `.recovery_used`, `.locked`, `.password_changed`,
`.mfa_reset` und `.recovery_codes`. Zeilen aus dem Serverbefehl zeigen „the server command line“
als Ausführenden.
