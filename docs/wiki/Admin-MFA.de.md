<!-- Übersetzung von Admin-MFA.md. Entwurf, noch nicht von Muttersprachlern geprüft. -->

# Admin-MFA

Passkeys, Authenticator-Apps und welche Admin-Aktionen einen zweiten Faktor verlangen.

## Admin-MFA (Passkeys und Authenticator-App)

**Sicherheit** (unter Persönlich) lässt jeden einen zweiten Faktor zu seinem Konto hinzufügen:

- **Passkeys und Sicherheitsschlüssel:** ein YubiKey oder ein anderer Schlüssel, Windows Hello, Touch ID oder ein Passkey
  in einem Handy oder Passwort-Manager. Braucht Sovrel über https (`PUBLIC_URL`); einfaches `http://localhost`
  funktioniert für die Entwicklung.
- **Authenticator-App:** ein 6-stelliger Code (Aegis, Google Authenticator, 1Password und so weiter). Das
  Secret ist mit dem Vault-Schlüssel versiegelt, wie ESI-Tokens.

Vor einer gefährlichen Änderung bittet Sovrel die Person, mit einem Faktor zu bestätigen, und die Bestätigung
gilt 5 Minuten für diese Browser-Sitzung. Die Prüfung passiert auf dem Server: Die API antwortet
`401 step_up_required:<level>:<action>`, und die Web-App zeigt einen Dialog „Confirm it's you“.

| Braucht einen Passkey oder Sicherheitsschlüssel | Braucht einen beliebigen Faktor |
|---|---|
| Superadmin vergeben oder entziehen | Auf die Blacklist setzen und davon nehmen (Konten und Einträge) |
| Tunnel einrichten und entfernen | Den Discord-Webhook und den Link zur Allianztabelle |
| Rotation von OIDC-Signaturschlüssel und Client-Secret | Einen OIDC-Client löschen |
| Notfall-Widerruf jeder ESI-Freigabe | Die Scope-Kategorien der Organisation |
| **Require MFA for admin actions** ein- oder ausschalten | Eigene Faktoren hinzufügen oder entfernen (sobald du einen hast; einen Passkey, sobald du einen Passkey hast) |
| Ein Add-on installieren | Ein Add-on aktivieren, deaktivieren oder entfernen |
| | Ein Modul ein- oder ausschalten (Admin → Organisation) |
| | Einen Alliance-Auth-Import anwenden |
| | Den Nutzungsbericht ein- oder ausschalten |

**Der erste Faktor** braucht eine frische EVE-Anmeldung: Liegt die letzte mehr als 10 Minuten zurück,
melde dich ab, wieder an und füge ihn sofort hinzu. Das hindert jemanden mit einer kopierten Sitzung daran,
seinen eigenen Faktor hinzuzufügen.

**Einführung.** Anfangs wird jemand ohne Faktor nicht aufgehalten; Superadmins sehen ein Erinnerungs-
banner. Halte diese Phase kurz: Solange der Schalter aus ist, stehen die Step-up-Aktionen einer kopierten
Sitzung von jedem ohne Faktor offen. Sobald jeder Admin einen Faktor hinzugefügt hat (Superadmins einen Passkey),
schaltet ein Superadmin **Sicherheit → Require MFA for admin actions** ein (gespeichert als `admin_mfa_required`).
Ab dann wird jedem ohne den passenden Faktor diese Aktionen verweigert, auch Blacklist-
Verwaltern und OIDC-Admins, und ein Superadmin kann seinen letzten Faktor nicht entfernen.

**Fünf falsche Codes oder Schlüssel in 15 Minuten** sperren die Bestätigungen dieses Kontos für 15 Minuten
(`mfa.locked` im Audit-Log). Die Sperre löst sich von selbst.

**Alle Schlüssel verloren?** Entferne auf dem Server die Faktoren dieses Kontos über den Namen seines Main-Charakters:

```bash
docker compose exec sovrel core-api mfa-reset "Main Character Name"
```

Ohne Docker ist es `sudo sovrel mfa-reset "Main Character Name"`, unter Windows dasselbe ohne `sudo`.

Das schreibt `mfa.reset` ins Audit-Log. Die Person meldet sich dann erneut mit EVE an und fügt einen neuen
Faktor hinzu. Prüfe, wer fragt, bevor du das ausführst: Es ist der Weg an der MFA dieses Kontos vorbei.

Ein Superadmin kann dasselbe unter **Admin → Benutzer** im Panel des Kontos tun: **Reset two-step
sign-in**, bestätigt mit einem Passkey. Der Audit-Eintrag nennt dann den Superadmin.

Audit-Log-Einträge: `mfa.enrolled`, `mfa.removed`, `mfa.step_up` (mit der Aktion, für die er war),
`mfa.locked`, `mfa.counter_regressed` (der Zähler eines Sicherheitsschlüssels ging rückwärts: möglicherweise ein
geklonter Schlüssel; entferne diesen Schlüssel), `mfa.required_changed` und `mfa.reset`.
