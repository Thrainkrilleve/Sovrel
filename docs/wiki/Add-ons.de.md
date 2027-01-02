<!-- Übersetzung von Add-ons.md. Entwurf, noch nicht von Muttersprachlern geprüft. -->

# Add-ons betreiben

Add-ons installieren, betreiben und entfernen. Das Schreiben steht auf einer eigenen Seite.

## Add-ons

**Admin → Add-ons** (`admin.addons.manage`) installiert Add-ons: Funktionen, die jeder schreiben kann und die
in Sovrel in einer Sandbox laufen. Ein Add-on ist eine WebAssembly-Komponente. Es erreicht nur, was es
angegeben und du genehmigt hast: keine Dateien, keine Umgebung, kein Netzwerk außer den Hosts, die du genehmigst,
und keine von Sovrels eigenen Tabellen.

Ein Add-on kann eine **eigene API, eigenen Speicher, eigene Seiten, Hintergrundjobs und Netzwerkzugriff** auf die
von dir genehmigten Hosts haben und, wenn sein Paket es anfragt und du es genehmigst, **Sovrels Mitglieder lesen**, für
Charaktere, die es teilen, **ESI ausleihen** und **in einen Discord-Kanal posten**, den du wählst.

### Installieren

1. **Füge den Link des Add-ons ein** und klicke auf **Read from link**, oder **lade** seine
   `.sovrel-addon`-Datei hoch. Noch wird nichts installiert. Die Links für Sovrels eigene Add-ons,
   Schritt für Schritt (auf Englisch): [der Add-on-Ordner](https://github.com/Thrainkrilleve/Sovrel/tree/main/addons#readme).
2. **Lies die Prüfung:** Name, Autor, Version und der Fingerabdruck des Signaturschlüssels, dann alles,
   was es anfragt, in einfachen Worten, und etwaige Probleme. Ein Paket, dessen Signatur nicht zu seinen Dateien passt
   oder dessen Code kein Sovrel-Add-on ist, lässt sich nicht installieren.
3. **Installieren.** Es fragt nach deinem Passkey. Ein unsigniertes Paket braucht den Haken bei „I trust this package without
   a signature“.

Die erste Installation merkt sich den Signaturschlüssel. Ein Update, das mit einem anderen Schlüssel signiert ist, wird rot angezeigt
und braucht „Accept the new signing key“; nimm das nur an, wenn der Autor dir gesagt hat, dass er den Schlüssel gewechselt hat.
Ein Update listet, was es anfragt, was die installierte Version nicht angefragt hat.

**Welche Links funktionieren** (ab v0.7.1):

- Ordner, Repository oder Release-Seite eines Add-ons auf GitHub: Sovrel nimmt die
  `.sovrel-addon`-Datei aus dem neuesten Release des Projekts oder aus dem verlinkten Release;
- ein direkter `https://`-Link zu einer `.sovrel-addon`-Datei, auf jeder öffentlichen Seite.

Ein Paket darf höchstens 20 MB groß sein. v0.7.0 und älter nehmen nur den direkten Link.

### Betrieb von Add-ons

- Piloten erreichen ein Add-on unter `/api/v1/addons/<slug>/...`. Sovrel prüft zuerst die Sitzung: Gäste
  und abgemeldete Besucher erreichen es nie. Dem Add-on wird gesagt, wer es aufruft (Konto, Main-
  Charakter, State) und welche seiner eigenen Berechtigungen dieser hat.
- Seine Berechtigungen (`addon.<slug>.<code>`) erscheinen in **Zugriffskontrolle** wie alle anderen; gewähre sie
  States oder Gruppen.
- **Seiten** erscheinen im Menü in dem Bereich, den das Add-on nennt (Apps, wenn es keinen nennt), nur für
  Piloten mit der Berechtigung der Seite, und lassen sich wie jede andere Seite mit
  **Customize menu** verschieben. Eine Seite öffnet sich unter `/addons/<slug>/<page>` in Sovrel, in einem Sandbox-Frame:
  Sie kann Sovrels Cookies oder Seiten nicht lesen und hat kein eigenes Netzwerk.
- **Jobs** laufen nach dem Zeitplan in `[[jobs]]` des Add-ons (höchstens jede Minute), nur
  solange es an ist. Seine Karte listet jeden Job mit seinem letzten und nächsten Lauf. Ein Job, der
  fünfmal hintereinander scheitert, wird **pausiert**, und sein letzter Fehler wird angezeigt; **Resume** (oder **Run now**) führt
  ihn sofort aus. Ein Update zu installieren setzt pausierte Jobs fort.
- **Mitglieder:** Ein Add-on, das Mitglieder liest („Reads every member's main…“), sieht den Main-
  Charakter, die Corporation, Allianz, den State und die Gruppen jedes Mitglieds sowie dessen Charaktere. Mitglieder sind
  aktive Konten außerhalb des State Guest. Ohne das sieht ein Add-on nur den Piloten, der es aufruft.
- **ESI:** Ein Add-on, das eine Kategorie ausleiht („Borrows Location & ship access…“), bekommt
  kurzlebige Tokens für Charaktere, die sie teilen. Piloten werden nicht gefragt, auch nicht, wenn ein Update
  mehr ausleiht. Prüfe also vor der Genehmigung, was es ausleiht. Ein Pilot kann ein Add-on unter
  **Verbundene Dienste** ausschalten, dann bleibt es aus, und dort sehen, wie oft es ausgeliehen hat. Ein Token deckt nur ab, was der Charakter jetzt teilt
  (Charaktere & Tokens), nie die Charaktere eines Gasts, und jede Ausleihe wird festgehalten (Audit-Log
  `esi.token_lent`). Die Kategorien, die es ausleiht, zählen als benötigt für die automatischen Scope-Stufen unter
  Admin → Organisation.
- **Strukturen:** Ein Add-on, das Strukturen liest („Reads every corporation's structures…“), sieht
  Name, Typ, System, Zustand, Treibstoff und Timer jeder Struktur auf der Seite **Structures**, außer
  denen einer Holding-Corporation. Es kann sie auf seiner Seite Piloten mit seiner Berechtigung zeigen
  und in seinen Discord-Kanal posten. Prüfe also, wer beides sehen kann.
- **Discord:** Ein Add-on, das in Discord postet, hat auf seiner Karte ein Feld **Discord channel**: Füge
  einen Webhook aus Integrationen → Webhooks des Kanals ein. Bis dahin werden seine Posts abgelehnt. Posts
  gehen unter dem Namen des Add-ons mit abgeschalteten Erwähnungen raus, höchstens 30 pro Minute, und werden protokolliert
  (`addon.discord_posted`).
- **Netzwerk:** Ein Add-on erreicht nur die Hosts, die auf seiner Karte stehen („Talks to …“), über https,
  nur unter öffentlichen Adressen, und folgt nie einer Weiterleitung. Alles andere wird abgelehnt.
- **Grenzen:** 5 Sekunden pro Anfrage und 60 pro Job, 64 MB Speicher, 4 Aufrufe gleichzeitig (Anfragen
  und Jobs zusammen; weitere Anfragen warten und bekommen dann 503, ein Job wird bis zum nächsten Mal übersprungen),
  1 MB pro Anfrage und Antwort, Speicher bis zur `storage.quota_mb` des Pakets und pro Netzwerk-
  aufruf 10 Sekunden und 5 MB, 600 Aufrufe pro Minute. Ein Aufruf, der eine Grenze überschreitet, wird gestoppt (504 oder
  502 für eine Anfrage, ein Fehler für einen Job); Sovrel und andere Add-ons laufen weiter.
- **Log:** die eigenen Logzeilen des Add-ons und jede gestoppte Anfrage, die letzten 1.000, unter **Log** auf
  seiner Karte.
- **Turn off** antwortet auf seiner API mit 404 und behält alles. **Remove** löscht seinen Code und seine
  Berechtigungen (mit jeder Vergabe davon) und behält seine Daten 30 Tage, eine erneute Installation
  bringt die Daten also zurück; hake „Delete its data now“ an, um sie sofort zu löschen.

Seine Daten liegen in Sovrels Datenbank, also hat jedes Backup sie. Audit-Log: `addon.installed`,
`addon.updated`, `addon.enabled`, `addon.disabled`, `addon.uninstalled`, `addon.job_run`,
`addon.discord_set`, `addon.discord_posted`, `addon.lending_off`, `addon.lending_on`.

### Selbst eins schreiben

[Add-ons schreiben](Writing-Add-ons.md) behandelt das Kit `sovrel-addon`, die Rust- und TypeScript-
Vorlagen, jeden Host-Aufruf, die Grenzen und das Veröffentlichen. Das Sovrel-Image enthält auch die Befehle des Kits
(`docker compose exec sovrel core-api addon ...`), aber weder Rust noch Node.js und ein
schreibgeschütztes Dateisystem, also baue und packe Add-ons auf einem anderen Rechner.

Drei Add-ons liegen Sovrels Quellcode bei: [R3V-Coin](../../addons/fleet-rewards) (Coins für Flotten,
die man in einem Shop ausgibt), [Fleet Activity](../../addons/fleet-activity) (eine Rangliste mit
wöchentlicher Discord-Zusammenfassung) und [Structure Fuel](../../addons/structure-fuel) (Treibstoff
und Timer auf einer Seite, mit Warnungen). In der README steht jeweils, was es verlangt, und der Link
zum Einfügen.
