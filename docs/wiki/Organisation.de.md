<!-- Übersetzung von Organisation.md. Entwurf, noch nicht von Muttersprachlern geprüft. -->

# Organisation und Leitung

Der Organisationsbaum und die Werkzeuge für Leiter: Mitglieder, Berichte, Recruiting, Wallets, Strukturen, Timer, Fleets, Doktrinen, SRP, Buyback und Startseiten.

## Organisation (Koalition, Allianzen, Corporations)

**Admin → Organisation** (braucht `admin.org.manage`) legt einmal die Form der Seite fest: eine
Koalition, eine Allianz oder eine Corporation. Eine Koalition bekommt dann Mitgliedsallianzen, die über den
exakten Namen hinzugefügt werden. Corporation-Seiten entstehen von selbst, sobald sich ein Pilot, dessen **Main** in
einer Mitgliedsallianz ist, anmeldet oder neu geprüft wird, und wandern mit, wenn die Corp die Allianz wechselt.

| Wer | Sieht | Leitet |
|---|---|---|
| Ein Pilot | Die Corporation seines Mains, deren Allianz und die Koalitions-Startseite | Nichts |
| CEO und Direktoren einer Corp | Wie oben | Ihre Corporation-Seite und deren Mitglieder |
| CEO und Direktoren der Executor-Corp | Wie oben | Ihre Allianz und jede Corp darin |
| Mitglieder der Leitungsgruppe einer Seite | Wie oben | Diese Seite und alles darunter |
| Superadmins | Alles | Alles |

Piloten sehen nie die Seiten einer anderen Allianz oder Corporation; der Server antwortet ihnen mit 404.
CEOs und Executors werden stündlich aus EVEs öffentlichen Daten gelesen (oder mit **Refresh from EVE**).
Direktoren werden nur bei Piloten erkannt, die
`esi-characters.read_corporation_roles.v1` gewährt haben; ein Direktor, dessen Rollen seit 26
Stunden nicht neu gelesen wurden, zählt nicht mehr. Jede Änderung auf der Seite wird ins Audit-Log geschrieben (`org.*`).

**Module.** Dieselbe Seite hat einen Ein/Aus-Schalter für Strukturen und Timer, Flotten und PAPs,
Doktrinen, SRP und Buyback. Aus blendet die Seiten des Moduls aus, und seine API antwortet mit 404; seine Daten bleiben
und kommen zurück, wenn du es wieder einschaltest. Jedes Modul ist anfangs an.

**What Sovrel asks pilots for.** Jede EVE-Scope-Kategorie ist **Automatic**, außer du wählst
eine Stufe von Hand. Automatic heißt *Requested*, solange ein eingeschaltetes Modul oder eine aktivierte App, die
die Kategorie ausleiht, sie braucht, und sonst *Optional*; die Seite sagt, was sie braucht. Eine Stufe,
die du von Hand wählst (Off, Optional oder Requested), bleibt, bis du sie wieder auf Automatic setzt.

### Ein Sovrel pro Allianz oder Koalition

Ein Sovrel dient einer Organisation: eine Datenbank, ein Vault-Schlüssel, ein Kreis von Admins. Das
kann eine einzelne Corporation sein, eine Allianz oder eine Koalition mit ihren Mitgliedsallianzen,
deren Corporations und Holding-Corporations. Blues brauchen keine Seite: Gib ihnen über die
[State-Regeln](Access-Control.md) einen eigenen State.

Zwei getrennte Organisationen auf einem Sovrel gehen nicht, und das ist auch nicht geplant.
Superadmins sehen alles, Backups enthalten alles, und ein Fehler in der einen träfe auch die andere.
Organisationen ohne gemeinsame Leitung sollten jeweils ihr eigenes betreiben.

| Ihr seid | So geht es |
|---|---|
| Eine Koalition mit gemeinsamer Leitung und einem Kreis von Admins | Ein Sovrel, als Koalition eingerichtet |
| Allianzen, die zusammenarbeiten, aber die Daten ihrer Piloten behalten | Je ein Sovrel, und ihr teilt die Tools (unten) |
| Eine Corporation in einer Allianz, die schon Sovrel betreibt | Nutzt das der Allianz |

**Ein Wiki, Forum oder einen Mapper mit getrennten Sovrels teilen.** Jedes Sovrel ist ein
OpenID-Connect-Anbieter. Registriere das Tool in jedem davon, und füge jedes dem Tool als
Anmeldemöglichkeit hinzu („Anmelden mit Allianz A“, „Anmelden mit Allianz B“). Jede Allianz
entscheidet, wer von ihren Piloten das Tool nutzen darf, und wer geht, verliert es dort. Zwischen den
Sovrels fließen keine Tokens, Charaktere oder Hintergrundprüfungen: Das Tool sieht nur, was die
Anmeldung des Piloten mitschickt.

- Das Tool muss mehr als einen OpenID-Connect-Anbieter unterstützen. Wiki.js 3 kann das, Discourse
  nimmt nur einen. Betreibt ein solches Tool mit dem Sovrel einer Allianz, und gebt den Piloten der
  anderen dort einen State.
- Gruppennamen kommen von jedem Sovrel getrennt, und denselben Slug kann es in beiden geben. Gebt
  geteilten Gruppen Namen, die sagen, wem sie gehören, etwa `alliance-a-fc`.
- Ein Sovrel kann sich nicht bei einem anderen anmelden. Gruppen und States werden nicht abgeglichen.

Wie du ein Tool registrierst, steht unter
[Apps verbinden](Connecting-Apps.md#set-up-common-tools).

### Kontoübersicht

Jedes Konto hat eine Übersicht (`/account/<account id>`). Links zu einem Charakter
(`/pilot/<character id>`, aus **Charaktere & Tokens**, Mitgliederlisten oder **Admin → Benutzer**) öffnen sie mit
diesem Charakter ausgewählt. Oben: der Main und Summen für das ganze Konto (Skill-
punkte, Wallets, geschätzter Asset-Wert, Schiffe). Darunter ein Charakterwechsler („All
characters“ oder einer) und diese Tabs:

| Tab | Zeigt |
|---|---|
| Overview | Alle Charaktere in einer Tabelle (SP, Wallet, Assets, Schiff, Standort, letzter Login) oder die Seite eines Charakters (unten) |
| Skills | Gesamte und nicht verteilte SP, einen SP-Verlauf (ein Punkt pro Tag), die Trainingswarteschlange und ein Diagramm, wo die SP stecken (trainiert oder noch in der Warteschlange), mit jeder Skill-Gruppe als aufklappbarem Balken. Wählt man einen Skill, sieht man, was er braucht, zu welchen Skills er führt und welche Schiffe ihn brauchen, markiert danach, ob dieser Pilot sie schon trainieren oder fliegen kann |
| Clones | Heimatstation, letzter Klonsprung, aktive Implantate, Sprungklone mit ihren Implantaten |
| Assets | Wert nach Ort; öffne einen Ort, dann jedes Schiff oder jeden Container darin. Suche nach Item, Name oder Gruppe; **Ships only** listet jedes Schiff |
| Wallet | Saldo und 30-Tage-Ein-/Ausgänge pro Charakter; eine **Breakdown** (Standard) der ISK-Ein- und -Ausgänge pro Tag und nach Eintragsart, für 7, 30 oder 90 Tage oder alles Gespeicherte, mit den größten Gegenparteien jeder Art; das Journal (Suche, Filter nach Eintragsart); Markttransaktionen; **Who ISK moved to and from**, wobei die eigenen Charaktere des Kontos markiert sind |
| Market | Offene Kauf- und Verkaufsaufträge (mit dem Wert der Verkaufsaufträge und dem, was im Kauf-Escrow liegt) und abgeschlossene Aufträge der letzten 90 Tage |
| Contracts | Ausgestellte oder erhaltene Verträge (EVE listet etwa die letzten 30 Tage): Art, Titel, wer an wen, Preis oder Belohnung, Status. Filter offen oder abgeschlossen, Suche nach Titel |
| Mail | Mail-Header (Absender, Betreff, Empfänger). Öffnet man eine Mail, wird ihr Text in dem Moment von EVE gelesen; der Text wird nie gespeichert. **Jede Mail, die ein Leiter oder Superadmin öffnet, wird ins Audit-Log geschrieben** (`account.mail_read`) |
| Notifications | Ingame-Benachrichtigungen (Strukturalarme, Kriegserklärungen, Corp-Bewerbungen und so weiter), gefiltert nach Art, mit den Details, die EVE schickt |
| Contacts | Die Kontaktliste mit Standings, Beobachtet- und Blockiert-Markierungen und NPC-Standings (Fraktionen, NPC-Corporations, Agenten) |
| Kills | Kills und Verluste mit Schiff, Opfer, System und geschätztem Wert (CCPs Durchschnittspreise), mit Summen |
| History | Werdegang jedes Charakters, Charakteralter und Sicherheitsstatus (öffentliche Daten, täglich gelesen) |

Listen zeigen 50 pro Seite. Asset-Werte nutzen CCPs durchschnittliche Marktpreise, täglich aktualisiert: eine
Schätzung, nicht das, was die Items beim Verkauf bringen würden. Blaupausenkopien zählen als null.

**Was gesammelt wird und wie lange es bleibt.** Der Charakterdurchlauf liest jede geteilte
Kategorie in ihrem eigenen Intervall und speichert:

- Skills, die Warteschlange, Sprungklone und Assets: bei jedem Lesen ersetzt (Assets alle 6 Stunden);
- das Wallet-Journal, Markttransaktionen und die täglichen SP-Punkte: ergänzt und nach
  **180 Tagen** gelöscht. EVE selbst liefert nur die letzten 30 Tage des Journals, der Verlauf wächst also
  ab dem Tag, an dem ein Pilot seine Wallet teilt.
- Mail-Header und Benachrichtigungen: ergänzt, nach **180 Tagen** gelöscht. Mail-Texte werden nie
  gespeichert;
- Verträge und Marktaufträge: bei jedem Lesen aktualisiert; abgeschlossene werden nach
  **180 Tagen** gelöscht;
- Kontakte und NPC-Standings: bei jedem Lesen ersetzt;
- Killmails: an welchen jeder Charakter beteiligt war (wird mit der Kategorie gelöscht), und die Killmails
  selbst, die öffentlich sind und aufbewahrt werden. Pro Charakter und Lauf werden bis zu 25 neue Killmails gelesen.

Schaltet ein Pilot eine Kategorie ab, hört die neue Sammlung auf und ihre Zeilen werden sofort gelöscht. Schon entstandene Befunde bleiben für die Bericht-Aufbewahrung (7 bis 365 Tage, standardmäßig 180) und werden dann gelöscht. Geht ein Token verloren oder
gewährt es die Scopes nicht mehr, verschwinden sie beim nächsten Durchlauf (innerhalb von etwa 5 Minuten).

**Wer es sieht:** der Besitzer; Leiter der Einheit, zu der der Main des Besitzers gehört, oder einer Einheit darüber;
Superadmins. Alle anderen bekommen 404. Jeder Tab, den ein Leiter oder Superadmin öffnet, wird ins
Audit-Log als `account.viewed` geschrieben (mit dem Tab), höchstens einmal pro Tab alle 10 Minuten. Jede Mail,
die sie öffnen, wird jedes Mal getrennt als `account.mail_read` protokolliert:

```sql
SELECT created_at, actor_account_id, target_id, metadata->>'tab', metadata->>'as_leader_of'
FROM audit_logs WHERE action = 'account.viewed' ORDER BY id DESC LIMIT 20;
```

### Charakterseiten

Jeder Charakter hat außerdem eine Seite, die im Tab Overview der Kontoübersicht erscheint, wenn dieser
Charakter ausgewählt ist: Porträt, Corporation und Allianz, Alter, Sicherheitsstatus, Corporation-
Werdegang und eine Karte pro Kategorie mit dem, was sie ist und wer sie sieht. Eine Karte, deren Kategorie abgeschaltet ist, sagt das und zeigt nichts, auch wenn vorher Daten
gesammelt wurden. Piloten können **Refresh now** drücken (höchstens einmal pro Minute).

Leiter der Einheit, zu der der **Main** eines Piloten gehört, oder einer Einheit darüber, können dieselbe
Seite schreibgeschützt für jeden Charakter dieses Piloten öffnen: das ist die Hintergrundprüfung. Jeder Aufruf wird
ins Audit-Log als `character.profile_viewed` geschrieben, mit der Einheit, für die der Leiter gehandelt hat.
Alle anderen bekommen 404.

```sql
SELECT created_at, actor_account_id, target_id, metadata->>'as_leader_of'
FROM audit_logs WHERE action = 'character.profile_viewed' ORDER BY id DESC LIMIT 20;
```

### Mitglieder und Compliance

**Mitglieder** (unter Verwaltung) erscheint für alle, die eine Seite leiten. Wähle eine Seite, die du leitest, um
jeden Piloten zu sehen, dessen Main in ihr oder darunter ist, eine Zeile pro Pilot mit seinen Charakteren
darunter eingeklappt. Jede Zeile listet ihre Prüfungen:

| Prüfung | Art | Bedeutet |
|---|---|---|
| No working token | Problem | Das Token eines Charakters wurde widerrufen, hat den Besitzer gewechselt oder hat nie existiert |
| Missing scopes | — | Wird nicht aus einem State abgeleitet. Scopes sind die Kategorien unter Admin → Organisation. Ein Token bleibt gültig, außer EVE widerruft es oder der Charakter wechselt den Besitzer. Charaktere listet Organisations-Scopes, die EVE nicht gewährt hat. |
| Not a member State | Problem | Der Pilot hat keinen State oder nur den Standard-State |
| Characters outside | Hinweis | Ein Twink ist in einer Corporation / Allianz außerhalb der Organisation |
| Switched off data | Hinweis | Der Pilot hat Kategorien abgeschaltet (welche) |
| Inactive 30+ days | Hinweis | Seit 30 Tagen hat sich kein Charakter eingeloggt (braucht die Kategorie Standort) |
| Discord | Hinweis | Discord ist nicht verknüpft, oder der Pilot hat den Server verlassen (nur mit eingerichtetem Discord) |

**Registration by corporation** vergleicht die in Sovrel registrierten Charaktere mit der
Ingame-Mitgliederzahl der Corporation (EVEs öffentliche Daten, stündlich gelesen).

**Export CSV** lädt die Liste herunter; jeder Export wird ins Audit-Log geschrieben als
`leadership.members_exported`. Pro Seite werden bis zu 5.000 Piloten gelistet; wähle für
größere Gruppen eine tiefere Seite. Leiter einer benachbarten Allianz oder Corporation können die Listen der anderen nicht öffnen (404).

**Filter.** Chips über der Liste grenzen sie auf Piloten mit Problemen, Hinweisen, offenen Berichtspunkten
oder einer Blacklist-Markierung ein. Ein rotes Schild in einer Zeile heißt, dass ihr Bericht der Hintergrundprüfung Punkte der Stufe High oder
Medium hat; es öffnet den Bericht.

### Aufgestiegen

**Aufgestiegen** (unter Mitglieder) sehen alle angemeldeten Mitglieder. Wer `members.memorial`
hat, markiert einen Piloten, der gestorben ist: den Main und alle Twinks, oder einen Charakter,
der sich nie registriert hat. Der Dialog sucht nach Namen: Ein registrierter Pilot wird über
jeden Teil des Namens gefunden, ein Pilot, der sich nie registriert hat, über den vollen Namen
bei EVE (eine Charakter-ID geht auch). Der Eintrag speichert die öffentliche
Charakter-ID, den Namen, die Corporation und das Portrait, das Datum des Abschieds und eine
optionale kurze Notiz. Keine Mails, keine Wallet, kein Standort und keine anderen privaten
EVE-Daten.

Der Pilot fällt aus Mitglieder & Compliance: Charakterzahlen, fehlende Token, Handlungsbedarf,
kein gültiges Token, die Discord-Prüfung und die Registrierungslücke der Corporation.
Hintergrundjobs lesen keine privaten EVE-Daten mehr, frischen das Token nicht auf, prüfen das
Konto nicht und ändern die Gruppen nicht. Sovrel vergibt und entzieht keine Discord-Rollen.
Wer die Rollen ändern will, tut das in Discord.

Markieren, Bearbeiten und Zurücknehmen stehen im Audit-Log als `memorial.marked`,
`memorial.edited` und `memorial.undone`. Zurücknehmen setzt den Piloten wieder in die
Compliance. Der Eintrag selbst wird von der Datenaufbewahrung nicht gelöscht.

### Hintergrundprüfungen, Berichte und HR

Sovrel schreibt pro Konto einen **Bericht** in einfachen Sätzen, zum Beispiel,
dass ein Pilot wahrscheinlich ein nicht registrierter Twink ist oder mit einer feindlichen Corporation gehandelt hat. Jeder Punkt sagt,
was man den Piloten fragen sollte und was ihn entkräften würde. Der Bericht steht im Tab **Report** der Kontoseite.

- **Wer einen Bericht sehen kann:** Superadmins, Inhaber von `hr.audit.view` und Leiter einer Seite,
  in der der Pilot ist, außer der Pilot hat einen höheren Posten als sie. Wer kein Superadmin ist, kann den Bericht
  eines Superadmins nicht öffnen. Nie der Pilot selbst (dieselbe 404 wie bei einem fehlenden Konto). Jeder Aufruf wird
  ins Audit-Log geschrieben. Ein anderes Konto, das in einem Bericht genannt wird, ist verborgen, außer der Betrachter könnte
  dessen Bericht öffnen.
- **Schweregrad:** Punkte der Stufe High sind „likely“ oder „very likely“, Medium „possibly“. Schwächere Signale bleiben
  unten in **Raw findings**. HR oder ein Superadmin kann einen Punkt als **Expected** markieren (ein bekannter
  Twink, ein abgesprochenes Geschäft) oder ihn **Dismiss**en; dieser Status gilt global, und der vorherige Status und die
  Notiz stehen im Audit-Log. Wiederherstellen kannst du ihn aus Raw findings. Bewerber werden auf alles geprüft;
  Mitglieder auf ein jüngeres Zeitfenster, von 1 bis 365 Tagen.
- **Aufbewahrung:** Ein Befund aus Daten, die der Pilot noch teilt, wird die unter
  Thresholds eingestellte Zahl an Tagen (Standard 180, höchstens 365) nach dem letzten Auftreten aufbewahrt und dann gelöscht, zusammen mit
  Abfragen und Alarmzeilen, auf die nichts mehr verweist. Eine Kategorie abzuschalten oder das
  Token zu verlieren stoppt neue Prüfungen auf diesen Daten, aber bereits erstellte Befunde bleiben als Nachweis und
  laufen genauso ab, gezählt ab ihrem jeweils letzten Auftreten.

Der öffentliche Build hat keine Regeln eingeschaltet, Berichte bleiben also leer, bis ein Admin
welche hinzufügt. Baue Erkennungsregeln, oder füge das optionale Startpaket hinzu, unter Admin →
Hintergrundprüfungen → Regeln. Das Startpaket bleibt aus, bis du es einschaltest. Pakete werden
als JSON importiert und exportiert. Regeln liegen als Daten in deiner Datenbank. Die Schwellen
setzt du auf dieser Seite. Es ist keine Datei nötig. Die Seite startet mit Werten, die eine
typische Corporation nutzen kann. Siehe [Entwicklung](Development.md#background-check-checks) und
[Konfiguration](Configuration.md#background-check-thresholds).

**Admin → Hintergrundprüfungen** (`reporter.manage`): jetzt ausführen; testen; Alarme für Medium-Punkte und
neue Registrierungen; täglicher oder wöchentlicher Digest; die manuellen Listen feindlich und freundlich (Standings,
unsere eigenen Einheiten und beide Blacklists werden automatisch hinzugefügt); Schwellenwerte; Regeln (Erkennungsregeln bauen, testen, importieren und exportieren); und die Berichtsregeln
(eine Regel abschalten oder ihre Punktzahl ändern). Ein freundlicher Eintrag, der einen Blacklist-Treffer überstimmt, wird
auf der Listenseite hervorgehoben. Der Discord-Webhook und der Link zur Allianztabelle sind
nur für Superadmins. Alarme posten den Namen des Piloten und einen Link, nicht den Befund: Belege, Blacklist-
Gründe, Mails und Schlussfolgerungen bleiben in Sovrel. Befunde werden 7 bis 365 Tage nach ihrem letzten
Auftreten aufbewahrt (standardmäßig 180).

**Blacklist** (`blacklist.manage`): Ein Konto auf die Blacklist zu setzen oder einen Charakter auf die Sovrel-
Blacklist zu setzen sperrt diesem Charakter die Anmeldung, beendet die Sitzungen des Kontos, widerruft seine ESI-
Tokens und stuft das Konto auf den Standard-State zurück. Corporation-Einträge, Allianz-Einträge und
die Allianztabelle sperren die Anmeldung nicht; sie tauchen in Berichten auf. Einen Leiter, der nicht unter dir steht,
kannst du nicht auf die Blacklist setzen. Setze ein Mitglied über seinen Tab Report auf die Blacklist, oder füge einen beliebigen Charakter,
eine Corporation oder Allianz per Name unter **Admin → Sperrliste** hinzu. Gründe können auf
`blacklist.view_restricted` oder `blacklist.view_ultra_restricted` beschränkt werden, und einen Eintrag oberhalb
deiner Stufe kannst du weder ändern noch entfernen. Einträge aus der Allianztabelle sind in Sovrel schreibgeschützt.

**HR → HR-Prüfliste** (`hr.applications.act`): alle Angemeldeten, die noch nicht in einem Mitglieds-
State sind. Die Berichtsspalten brauchen zusätzlich `hr.audit.view`. Beanspruche einen Bewerber; nur die
Person, die ihn beansprucht hat, kann annehmen, ablehnen oder freigeben, und ein zweiter Anspruch wird abgewiesen.
Notizen werden als Verlauf aufbewahrt, nicht überschrieben. Das hält die Entscheidung fest; die Mitgliedschaft selbst
folgt weiter den State-Regeln. Jede Aktion und jeder Blick auf die Warteschlange wird im Audit-Log protokolliert.

### Rekrutierung und Bewerbungen

Jede Corporation kann eine öffentliche **Rekrutierungsseite** haben. Ihre Leiter öffnen **Verwaltung →
Bewerbungen**, wählen die Corporation unter *Recruiting pages* und schreiben eine Überschrift, ein
*About us*, Anforderungen und bis zu 30 Fragen (kurzer Text, langer Text oder Auswahl). Hake
*Open* an, um sie unter `/join` und auf der Anmeldeseite zu listen; der Link zur Seite steht neben dem Kästchen.
Holding-Corporations und Allianzseiten können nicht rekrutieren.

- **Rekrutierer:** Wähle eine Gruppe als Rekrutierergruppe der Corporation. Ihre Mitglieder, die
  Leiter der Corporation (nach der üblichen Rangregel), Inhaber von `hr.audit.view` oder
  `hr.applications.act` und Superadmins sehen die Bewerbungen der Corporation. HR mit nur
  `hr.audit.view` liest, kann aber nicht entscheiden.
- **Bewerben:** Der Pilot meldet sich über die Seite an (die nach jeder Kategorie fragt, die die
  Organisation nutzt), wählt einen Charakter und beantwortet die Fragen. Eine offene Bewerbung pro
  Corporation. Nicht geteilte Kategorien werden in der Bewerbung aufgeführt.
- **Prüfen:** beanspruchen, freigeben, annehmen oder ablehnen, mit einer Notiz, die der Pilot nie sieht. Solange eine
  Bewerbung offen ist, dürfen ihre Prüfer Konto, Bericht und HR-Snapshot des Bewerbers öffnen,
  obwohl der Pilot noch nicht in der Corporation ist; das Audit-Log sagt *Application to …*.
  Annehmen hält nur die Entscheidung fest: Lade den Piloten im Spiel ein, und die Mitgliedschaft folgt den
  State-Regeln, sobald er beitritt.
- **HR-Snapshot:** Schaltet ein Bewerber eine Kategorie ab, werden die Daten, die Sovrel hatte, in einen
  schreibgeschützten Snapshot kopiert (höchstens 5.000 Zeilen pro Tabelle), bevor sie gelöscht werden, und im
  Tab **HR snapshot** des Kontos allen gezeigt, die das Konto lesen dürfen, nie dem Piloten. Er wird
  gelöscht, wenn die Kategorie wieder geteilt wird, oder nach der Berichtsaufbewahrung unter *Thresholds*.
- **Audit-Log:** `recruitment.page_saved`, `application.*` und `hr.snapshot_frozen`.

### Corporation-Wallets

**Corp-Wallets** (unter Verwaltung) erscheint für alle, die eine Seite leiten. Eine Corporation-Seite
zeigt ihre eigene Wallet; eine Allianz- oder Koalitionsseite (Allianzen haben in EVE keine Wallet) summiert
jede verbundene Corporation darunter, und du kannst eine Corporation wählen, um sie einzeln zu sehen.
Ansichten: eine **Breakdown** der ISK-Ein- und -Ausgänge pro Tag und nach Eintragsart, das **Journal** (nach
Division, Suche, Eintragsart) und **Who ISK moved to and from**.

**Eine Wallet verbinden.** Ein Leiter der Corporation (oder einer Seite darüber) klickt **Connect
wallet** und meldet sich einmal bei EVE an, als Charakter in dieser Corporation mit der Rolle
**Accountant**, **Junior Accountant** oder **Director**. Diese Anmeldung fragt einen zusätzlichen
Scope an, `esi-wallet.read_corporation_wallets.v1`; gewöhnliche Piloten werden nie danach gefragt. Der
Charakter wird dem Konto des Leiters hinzugefügt, falls er noch nicht dazugehört, und spätere Anmeldungen auf diesem
Konto fragen den Scope weiter an, damit er nicht verloren geht. **Deine EVE-Anwendung muss diesen
Scope erlauben** (siehe [Installation](Installation.md)), sonst lehnt EVE die Verbindungsanmeldung ab.

- Nur Leiter der Corporation und der Seiten darüber können ihre Wallet sehen (404 für
  alle anderen), wie bei Mitglieder.
- Verbinden ersetzt einen früheren Charakter für diese Corporation. **Disconnect** stoppt das Lesen
  und löscht die gespeicherten Salden und das Journal. Beides wird ins Audit-Log geschrieben
  (`corp_wallet.connected`, `corp_wallet.disconnected`).
- Verliert der Charakter die Rolle, verlässt die Corporation oder funktioniert sein Login nicht mehr, sagt die
  Corporation-Karte das. Verbinde erneut mit einem anderen Charakter.

### Strukturen

**Strukturen** (unter Operationen) erscheint für alle, die eine Seite leiten, wie Corp-Wallets. Sie
listet die Upwell-Strukturen der verbundenen Corporations mit ihrem Zustand, Reinforcement-Timer
(EVE-Zeit), verbleibendem Treibstoff und Diensten sowie die Strukturbenachrichtigungen der letzten 90 Tage.

**Verbinden.** Ein Leiter der Corporation (oder einer Seite darüber) klickt **Connect
structures** und meldet sich einmal bei EVE an, als Charakter in dieser Corporation mit der Rolle **Station
Manager** oder **Director** (oder als CEO). Diese Anmeldung fragt
`esi-corporations.read_structures.v1` und `esi-characters.read_notifications.v1` an. **Deine EVE-
Anwendung muss beide erlauben** (siehe [Installation](Installation.md)). Sovrel liest dann:

- die Strukturliste jede Stunde (so lange speichert EVE sie zwischen);
- die EVE-Benachrichtigungen dieses Charakters alle 10 Minuten, wobei nur die zu Strukturen behalten werden: Angriffe,
  Schild und Panzerung verloren, zerstört, wenig Energie, Treibstoff, Dienste offline, Verankern und
  Lösen, dazu Alarme zu Skyhooks, Souveränität, Zollämtern und Kontrolltürmen.

Benachrichtigungen zu lesen ist derselbe Scope wie die Kategorie **Notifications**, der verbindende
Charakter teilt also auch seine Benachrichtigungen wie jeder Pilot, der diese Kategorie teilt. Der Verbindungs-
bildschirm sagt das. Schaltet der Pilot diese Kategorie später ab, sagt die Karte, dass Angriffe nicht
gesehen werden.

**Discord-Alarme.** Bei einer verbundenen Corporation nimmt **Add Discord alerts** einen Webhook-Link
(Kanaleinstellungen → Integrationen → Webhooks); **Send a test** prüft ihn. Sovrel postet neue
Strukturbenachrichtigungen sowie Treibstoff unter 7 Tagen, 3 Tagen und 1 Tag (jeweils einmal bis zum Auftanken).
Alles, was älter als 6 Stunden ist, wird nicht gesendet, Verbinden oder einen Webhook hinzufügen spielt also keine alten
Alarme ab. Der Webhook wird mit dem Vault-Schlüssel verschlüsselt gespeichert. Angreifernamen in Alarmen sind Text anderer
Spieler und werden maskiert.

- Nur Leiter der Corporation und der Seiten darüber können sie sehen (404 für alle anderen).
- **Disconnect** stoppt das Lesen und löscht die gespeicherten Strukturen, Benachrichtigungen und den Webhook.
  Audit-Log: `structures.connected`, `structures.disconnected`, `structures.webhook_set`,
  `structures.webhook_removed`.
- Skyhooks und Souveränitäts-Hubs stehen nicht in EVEs Strukturliste, sie tauchen also nur über
  ihre Benachrichtigungen auf.

### Timer-Board

**Timer-Board** (unter Operationen) steht jedem Piloten offen. Es listet die Struktur- und
Souveränitätstimer, die für seine Corporation, Allianz und Koalition eingetragen wurden, mit der Zeit in EVE-
Zeit und einem Countdown, und hält vergangene Timer 48 Stunden lang.

**Reichweite.** Jeder Timer wird für eine Seite eingetragen. Mitglieder dieser Seite und der Seiten darunter
sehen ihn, ebenso Leiter darüber. Ein Timer, der für eine Corporation eingetragen wurde, bleibt in ihr.

**Timer hinzufügen.** Gib FCs die Berechtigung `ops.timers.manage` über eine Gruppe oder einen State (Admin →
Zugriffskontrolle). Sie fügen Timer für ihre eigene Corporation, Allianz oder Koalition hinzu; Leiter fügen
sie für die Seiten hinzu, die sie leiten. **Add timer** nimmt die Seite, wem die Struktur gehört (uns,
ihnen, Dritten), die Art, das System, die Struktur, den Besitzer, Notizen und wann sie
herauskommt: entweder die Restzeit, wie EVE sie zeigt (`1d 4h 30m`), oder die EVE-Zeit (`2026.12.10 14:30`).
Dieselben Leute bearbeiten und löschen sie.

**Unsere Strukturen**, die unter [Strukturen](#structures) verbunden sind, fügen eigene Timer hinzu: Wird eine
in Panzerung oder Hülle reinforced, verankert oder gelöst, erscheint ihr Timer auf dem Board für die
Allianz der Corporation direkt nach dem stündlichen Lesen der Strukturen. Eine Reparatur entfernt ihn.
Skyhooks, Souveränitäts-Hubs, Zollämter und Mercenary Dens stehen nicht in dieser Liste, also fügen stattdessen ihre
Reinforcement-Benachrichtigungen Timer hinzu. Leiter können diese Spiel-Timer auf eine andere
Seite verschieben und Notizen ergänzen, aber nicht löschen.

**Discord.** Leiter sehen unten auf dem Board **Discord reminders**: ein Webhook pro Seite,
die sie leiten, mit **Send a test**. Timer gehen an den Webhook der Seite, für die sie eingetragen wurden, und
nur an diesen, ein Allianzkanal bekommt also nie einen Timer nur für eine Corporation. Ist ein Webhook
gesetzt, wähle dafür:

- **Post new timers as they're added** (standardmäßig an).
- **Reminders before the timer:** beliebige von 24 h, 6 h, 3 h, 1 h, 30 min, 15 min und 5 min (standardmäßig
  1 h). Stufen, die beim Speichern schon hinter einem Timer liegen, werden nicht gesendet.
- **Ping:** keiner, `@here`, `@everyone` oder eine Rolle. Mit verbundenem [Discord](Configuration.md#discord) wählst du die
  Rolle aus der Liste des Servers; sonst gib ihre ID ein (schalte in Discord den Entwicklermodus ein,
  Rechtsklick auf die Rolle und **Rollen-ID kopieren**). Pings gehen an Erinnerungen und auch an neue Timer, wenn
  du das anhakst. Sovrel warnt, wenn die Rolle nicht erwähnbar ist: Schalte **Allen erlauben, diese Rolle zu
  @erwähnen** ein (Servereinstellungen → Rollen), damit der Ping benachrichtigt.

Der Webhook wird mit dem Vault-Schlüssel verschlüsselt gespeichert; Notizen und Namen werden maskiert, und nichts
außer dem gewählten Ping kann jemanden erwähnen.

- Audit-Log: `timers.created`, `timers.updated`, `timers.deleted`, `timers.webhook_set`,
  `timers.webhook_settings`, `timers.webhook_removed`.
- Kontrolltürme werden noch nicht gelesen; füge ihre Timer von Hand hinzu.

### Flotten und PAPs

**Operationen → Flotten & PAPs** hält fest, wer in einer Flotte war.

- **Wer Flotten anlegt:** Piloten mit `ops.fleets.manage` (gib sie einer FC-Gruppe unter **Admin →
  Zugriffskontrolle**) für ihre eigene Corporation, Allianz oder Koalition; Leiter für die Seiten,
  die sie leiten. Eine Flotte sehen Mitglieder ihrer Seite und jeder Seite darunter. Ihr Ersteller und
  die Leiter ihrer Seite sehen, wer dabei war; nur Leiter löschen sie.
- **Mit EVE verfolgen:** Wähle den FC-Charakter und hake **Track with EVE** an. Der Charakter
  teilt einmal **Fleet command** (`esi-fleets.read_fleet.v1`), von der Flottenseite aus, und muss
  im Spiel der Fleet Boss sein. Sovrel liest die Flotte alle 5 Minuten für bis zu 12 Stunden; **Record
  now** liest sofort. Füge `esi-fleets.read_fleet.v1` zu den Scopes der EVE-Anwendung hinzu.
- **PAP-Links:** Öffne einen für 15 Minuten bis 4 Stunden und füge ihn in den Flottenchat ein. Piloten, die
  die Flotte sehen können, haken an, welche ihrer Charaktere dabei waren. Der FC kann einen falschen PAP entfernen.
- **My PAPs** listet die eigenen PAPs eines Piloten. **Statistics** (Leiter) zeigt 30, 90 oder 365 Tage pro
  Pilot, Corporation und Flottenart, mit einem CSV-Export, der ins Audit-Log geschrieben wird.
- Flotten und PAPs werden ein Jahr aufbewahrt. Anlegen, Beenden und Löschen von Flotten, Links, entfernte PAPs und
  Exporte werden im Audit-Log protokolliert.

### Doktrinen und Fittings

**Operationen → Doktrinen** listet die Schiffe und Fits, die eure Gruppen fliegen.

- **Wer verwaltet:** Piloten mit `ops.doctrines.manage` (*Create and edit doctrines*, gib sie einer
  Fitting- oder FC-Gruppe unter **Admin → Zugriffskontrolle**) für ihre eigene Corporation, Allianz oder
  Koalition; Leiter für die Seiten, die sie leiten. Mitglieder einer Seite und jeder Seite darunter sehen
  ihre Doktrinen.
- **Ein Fit hinzufügen:** Füge es im EFT-Format ein (im Fitting-Fenster von EVE **Copy to clipboard**) oder
  lade eins deiner gespeicherten Fittings aus dem Spiel. Jedes Item muss zu EVEs Daten passen; falsch geschriebene Zeilen
  werden aufgelistet, und nichts wird gespeichert.
- **Ein Fit nutzen:** **Copy EFT**, um es in EVE einzufügen, oder **Save**, um es in die Fittings eines deiner
  Charaktere im Spiel zu speichern. Fittings laden und speichern braucht die Kategorie **Fittings**
  (`esi-fittings.read_fittings.v1`, `esi-fittings.write_fittings.v1`), geteilt von der Seite aus;
  füge beide Scopes zur EVE-Anwendung hinzu.
- **Kann ich es fliegen?** Jedes Fit zeigt, welche deiner Charaktere es fliegen können und welche Skills jedem
  fehlen, aus der Kategorie *Skills & clones*. Leiter der Seite sehen zusätzlich **Who can fly it**
  unter ihren Mitgliedern.
- **Schiffswerte:** Jedes Fit zeigt DPS und Volley, EHP und Resistenzen, Kondensator, Geschwindigkeit und Align-
  Zeit, Zielerfassung und Lock-Zeiten sowie die Fitting-Auslastung, berechnet von der Dogma-Engine von EVEShip.fit. Wähle *All skills V* oder einen deiner Charaktere, um
  das Fit mit dessen Skills zu sehen; alles, was er nicht fitten könnte (CPU, Powergrid, Slots), erscheint in Bernstein.
  Unter *Modules, ammo and drones* kannst du jedes Modul aus, an, aktiv oder überhitzt schalten,
  die Munition oder das Skript in jedem Modul wählen und festlegen, wie viele Drohnen oder Jägerstaffeln
  draußen sind, wie in EVEs eigener Simulation; die Werte folgen, und *Reset* geht zurück. Tank zeigt außerdem
  Schildboost, Panzerungs- und Hüllenreparatur und passive Schildregeneration in HP/s. Fits, die aus dem
  Spiel gelesen werden, laden die Munition in ihrem Frachtraum.
  Keine Implantate, Boosts oder Flottenboni. Der Server holt die Daten der Engine
  mit der SDE aus der npm-Registry; bis der erste Abruf fertig ist, sagt der Bereich das.
- Anlegen, Ändern und Löschen von Doktrinen und Fits werden im Audit-Log protokolliert.

### Schiffsersatz (SRP)

**Mein SRP** und **Verwaltung → SRP-Auszahlungen**.

- **Beantragen:** Piloten beantragen einen Verlust ihrer eigenen Charaktere aus den letzten 30 Tagen. Verluste von
  Charakteren, die *Kills* teilen, werden aufgelistet; jeden anderen Verlust kann man beantragen, indem man seinen ESI-
  Killmail-Link einfügt (im Spiel: *Copy External Kill Link*). Verknüpfe die Flotte, in der er verloren ging, oder wähle die
  Corporation, Allianz oder Koalition, die zahlen soll.
- **Genehmigen:** Leiter der Seite des Antrags und deren Mitglieder mit `ops.srp.approve` (gib sie
  einer SRP-Gruppe unter **Admin → Zugriffskontrolle**) genehmigen mit einem Betrag (der Wert der Killmail
  wird vorgeschlagen; gib `50m` oder `1.2b` ein) oder lehnen mit einem Grund ab, den der Pilot sieht. Niemand entscheidet
  über seinen eigenen Antrag. Die Warteschlange zeigt, ob der Charakter einen PAP in der verknüpften Flotte hat.
- **Auszahlen:** Zahl im Spiel aus, hake dann die genehmigten Anträge an und **Mark paid**. **Export CSV** im
  Tab Approved ist die Zahlungsliste.
- Anträge, Entscheidungen, Zahlungen und Exporte werden im Audit-Log protokolliert.
### Buyback

**Operationen → Buyback** kauft Piloten Items zu einem Anteil des Jita-Preises ab.
Programme werden unter **Verwaltung → Ankaufprogramme** geführt.

- **Wer Programme führt:** nur wer `ops.buyback.manage` (*Run buyback programs*) hat, für die
  Seiten, denen er angehört oder die er leitet. Eine Seite zu leiten reicht allein nicht: Vergib
  die Berechtigung über eine Gruppe (Superadmins haben sie immer).
- **Ein Programm starten:** Wähle unter **Ankaufprogramme** bei **Start a program** eine Seite
  und lege fest:
  - den **Buyback-Charakter**, an den Piloten Verträge schicken (einer deiner eigenen Charaktere, der
    *Contracts* teilt);
  - wo der Vertrag erstellt wird. Tippe den Namen oder suche: Teilt der Buyback-Charakter
    *Find stations and structures*, listet die Suchschaltfläche Stationen und die Strukturen, an
    denen er andocken kann;
  - den gezahlten Anteil am Jita-Kaufpreis;
  - wie lange Angebote gelten.
- **Die Seite eines Programms:** Klicke ein Programm an, um seine Zahlen zu sehen (in den letzten
  30 Tagen und insgesamt angekaufte ISK, offene Angebote, Probleme, ISK pro Tag, Top-Items und
  Top-Verkäufer), seine Angebote und seine Einstellungen.
- **Verkaufen:** Piloten fügen Items ein (EVEs Inventarkopie oder Zeilen wie `Tritanium x 1000`) und bekommen
  jedes zum Anteil des Programms am besten Kaufauftrag in Jita 4-4 bepreist. Bei einer langen Liste
  können einige Items noch auf ihren Preis warten: Drücke **Price it again**. Annehmen liefert einen
  Code. Der Pilot erstellt dann einen Item-Exchange-Vertrag an den Buyback-Charakter, der genau die
  Summe verlangt, mit dem Code in der Beschreibung.
- **Prüfen:** Alle 5 Minuten liest Sovrel die Verträge des Buyback-Charakters und markiert jedes
  Angebot als **matched** oder **problem** mit dem Grund (falscher Preis, fehlende oder zusätzliche Items, zu
  spät erstellt). **Check contracts now** auf der Seite des Programms liest sofort. Nimm den Vertrag
  wie gewohnt im Spiel an.
- Programmänderungen, Angebote, Stornierungen und Prüfungen werden im Audit-Log protokolliert.

### Holding-Corporations

Eine Corporation kann Holding-Corps außerhalb der Allianz für Strukturen, Assets oder ISK halten. Ihr
CEO, ihre Direktoren oder ihre Leitungsgruppe fügen sie auf der Seite der Corporation unter **Startseiten** bei **Holding
corps** hinzu: Suche die Corporation per Name und wähle sie. Keine Admin-Freigabe nötig; jede Änderung steht
im Audit-Log (`org.holding_added`, `org.holding_removed`).

- Nur die Leiter dieser Corporation (und CEO und Direktoren der Holding-Corp selbst) sehen eine Holding-
  Corp. Allianz- und Koalitionsleiter nicht, und Allianzseiten, Mitgliederzahlen und Zusammenfassungen
  lassen sie weg. Superadmins sehen alles.
- Ihre Seite funktioniert wie die jeder Corporation: Verbinde ihre Wallet unter **Corp-Wallets** und ihre
  Strukturen unter **Strukturen**. Timer ihrer Strukturen gehen an das Timer-Board der Corporation,
  nie an das der Allianz.
- In einer Holding-Corp zu sein gibt keinen Zugang: Piloten gehören dahin, wo ihr Main ist. Twinks in einer Holding-
  Corp zählen auf der Seite Mitglieder nicht als „außerhalb der Organisation“.
- Eine Corporation in einer Mitgliedsallianz oder eine, die bereits eine Seite hat, kann keine Holding-Corp sein.
  Eine Holding-Corp zu entfernen löscht ihre Seite und ihre Wallet- und Strukturverbindungen.

### Startseiten

**Startseiten** zeigt jedem Piloten seine Corporation, Allianz und Koalition als Tabs. Jede Seite hat
einen Infotext und einen Feed mit Neuigkeiten (angeheftete zuerst, dann die neuesten). Leiter einer Seite oder einer Seite
darüber sehen **New update**, können Neuigkeiten bearbeiten, anheften und löschen und den Infotext bearbeiten; Leiter
sehen außerdem die Seiten unter ihren und die Mitgliederliste. Neuigkeiten nutzen eine kleine Teilmenge von Markdown (fett,
kursiv, Links, Listen, Überschriften, Zitate, Code); rohes HTML wird nie dargestellt, und Links führen nur zu
`http(s)`, `mailto` oder dieser Seite. Jede Änderung wird im Audit-Log protokolliert (`home.*`).
