<!-- Entwurf, noch nicht von Muttersprachlern geprüft. -->

# Umzug von Alliance Auth

Für eine Allianz oder Corporation, die schon [Alliance Auth](https://gitlab.com/allianceauth/allianceauth)
betreibt und Anmeldung, Gruppen und Discord-Rollen an Sovrel übergeben will. Der Import ist eine
Datei, hochgeladen unter **Admin → Import**. ESI-Tokens werden nicht kopiert.

## Für wen das ist

Ihr habt bereits Piloten, States, Gruppen und Discord-Verknüpfungen in Alliance Auth und wollt
diese Konten in Sovrel, ohne dass sich alle neu registrieren. Eine neue Allianz ohne Alliance Auth
überspringt diese Seite und folgt der [Installation](Installation.md).

## Was mitkommt

Konten, Charaktere, States, Gruppen, Mitgliedschaften, offene Gruppenanfragen, Discord-Verknüpfungen
und Smart Groups (Secure Groups von Alliance Auth, wo Sovrel eine passende Regel hat).

Aus diesen Alliance-Auth-Apps, wenn sie installiert sind:

| Alliance-Auth-App | In Sovrel |
|---|---|
| Blacklist (`aa-blacklist`) | **Admin → Sperrliste**: gesperrte Charaktere, Corporations und Allianzen, mit Grund, wer sie eingetragen hat und wann, und der Stufe eingeschränkt oder streng eingeschränkt. |
| Fleet Activity Tracking (AFAT) | **Flotten & PAPs**: jede Flotte mit Name, Art, Doktrin, FC und Zeit, und jeder PAP mit Schiff und System. |
| Fittings | **Doktrinen**: jede Doktrin mit ihren Fits. Fits ohne Doktrin landen in einer Doktrin namens *Fittings from Alliance Auth*. |
| Ship Replacement (`aasrp`) | **SRP-Auszahlungen**: jede Anfrage mit Status und Auszahlung. |
| Buyback Program | **Ankaufprogramme**: Name, Vertragscharakter und Satz (100 % minus die Steuer) des Programms, ausgeschaltet, bis ihr es geprüft habt. |

Flotten, Doktrinen, SRP und Ankaufprogramme gehören in Sovrel zu einer Corporation oder Allianz. Die
Vorschau fragt, zu welcher.

## Was nicht mitkommt

Im Export sind keine ESI-Tokens, und es werden auch keine angelegt. Außerdem fallen weg und
stehen in der Vorschau oder im Ergebnis:

- in Alliance Auth gesperrte Charaktere, die auf einem Sovrel-Konto sind: sperrt stattdessen das
  Konto auf seiner Seite
- Ankaufregeln pro Item (Steuern pro Item, abgelehnte Items) und alte Ankaufverträge
- SRP-Anfragen, deren Killmail sich nicht lesen lässt oder deren Pilot nicht importiert wurde
- Daten aus den anderen Apps von Alliance Auth, die der Export-Kopf als übersprungen listet. Legt
  sie in Sovrel von Hand an.

States, die einzelne Charaktere nennen (oft ein *Blacklist*-State), haben kein Gegenstück: tragt
diese Charaktere selbst unter **Admin → Sperrliste** ein.

## Piloten melden sich neu an

Piloten melden sich mit EVE an und landen auf dem importierten Konto. Sie teilen jede Kategorie
erneut, weil Sovrel noch kein Token hat. Sagt ihnen das, bevor ihr umschaltet. Das EVE-Passwort
steht nie im Export und nie in Sovrel.

## Beide laufen lassen, dann umschalten

1. **Sichert** Sovrel ([Backups](Backups.md)) und Alliance Auth.
2. **Exportiert und lest die Vorschau** (unten). Wendet noch nichts an.
3. **Lasst Alliance Auth laufen**, nur lesend, wenn das geht: Piloten nutzen es weiter, während ihr die Vorschau prüft.
4. **Kündigt** den Tag, die neue Adresse und an, dass sich alle erneut mit EVE anmelden und neu teilen.
5. **Wendet** den Import an. Das Anwenden fragt nach einem zweiten Faktor, wenn ihr einen habt.
6. **Richtet den Discord-Bot auf Sovrel** und stoppt den Bot von Alliance Auth, damit Rollen nicht von beiden geschrieben werden.
7. Lasst Alliance Auth ein paar Tage nur lesend laufen, falls ihr etwas nachsehen müsst, und schaltet es dann ab.

## Die Vorschau lesen

**Admin → Import** zeigt die Datei, bevor sich etwas ändert:

- neue Konten und Charaktere
- Charaktere, die schon auf einem anderen Sovrel-Konto sind oder den Besitzer gewechselt haben (die werden übersprungen)
- die States von Alliance Auth und welche Sovrel-States sie ersetzen
- Gruppen und offene Anfragen
- verwendete Alliance-Auth-Berechtigungen. Hakt die Sovrel-Berechtigung an, die für jede steht. Ohne Haken wird nichts vergeben.
- Secure-Group-Filter, für die Sovrel keine Regel hat. Die stehen in der Liste und fallen weg.
- Sperrlisten-Einträge, Flotten und PAPs, Doktrinen und Fits, SRP-Anfragen und Ankaufprogramme,
  und die Corporation oder Allianz, zu der die letzten vier gehören

SRP braucht die Killmail jedes Verlusts. Beim Anwenden liest Sovrel die, die es noch nicht hat,
bei EVE und fragt zKillboard nach dem Schlüssel der Killmail, wenn Alliance Auth nur einen
zKillboard-Link hat.

Prüft die übersprungenen Charaktere und die Haken, bevor ihr anwendet. Das Anwenden läuft in
einer Transaktion. Ein späterer Export fügt hinzu, was neu ist, und lässt den Rest: was schon in
Sovrel ist, wird nicht geändert. Das Ergebnis listet alles, was wegfiel, zum Nachtragen von Hand.

## Zurück

Vor dem Anwenden verwirft **Discard** den Upload und ändert nichts. Danach ist der Weg zurück
das Sovrel-Backup aus Schritt 1: stellt es wieder her
([Backups](Backups.md#what-a-backup-is)) und zeigt mit Discord wieder auf Alliance Auth. Der Import
ändert die Datenbank von Alliance Auth nicht.

Audit-Log: `import.uploaded`, `import.applied`, `import.discarded`.

## Die Daten aus Alliance Auth exportieren

Auf dem Alliance-Auth-Server entweder die App `aa-sovrel-export` installieren (**Export to Sovrel**
im Menü, oder `python manage.py sovrel_export export.json.gz`) oder den Exporter ohne Installation
laufen lassen. Beides steht in
[integrations/allianceauth/README.md](https://github.com/Thrainkrilleve/Sovrel/blob/main/integrations/allianceauth/README.md).

Der Export liest nur. Er hat keine ESI-Tokens, Passwörter oder Geheimnisse. Er hat Charakternamen,
Owner-Hashes und Discord-IDs: haltet die Datei privat, ladet sie unter **Admin → Import** hoch und
löscht sie danach. Bei einer großen Installation kann der Download-Knopf das Zeitlimit des
Webservers überschreiten; nehmt dann den Befehl.
