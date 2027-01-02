<!-- Übersetzung von Access-Control.md. Entwurf, noch nicht von Muttersprachlern geprüft. -->

# Zugriffskontrolle

Gäste, Gruppen, States, wer sich bei anderen Apps anmelden darf, das Benutzerverzeichnis und das Audit-Log.

## Gäste

Ein Pilot im Standard-State (Guest oder noch kein State) sieht nur seine eigenen Seiten und die
Rekrutierung: **Übersicht, Charaktere, Dienste, Sicherheit und Rekrutierung**. Jede andere Seite ist
ausgeblendet, und der Server verweigert den Rest der API mit „Not available to guests“ (403). Das
dient der Opsec: Jemand außerhalb der Organisation kann Gruppen, Timer, Flotten, Doktrinen,
SRP, Buyback und den News-Feed nicht sehen und nicht beantragen, Gruppen beizutreten.

- Gäste haben **keine Berechtigungen**, auch nicht aus einer Gruppe, in der sie sind.
- Superadmins werden nie als Gäste behandelt.
- Mit Sovrel anmelden (OIDC-Apps) bleibt unverändert: Die State-Regeln jeder App entscheiden.
- Sobald der State eines Piloten zu einem Mitglieds-State wechselt, sieht die nächste Anfrage alles, was sein
  State und seine Gruppen erlauben.

## Intelligente Gruppen

Eine Gruppe kann Regeln folgen (**Zugriffskontrolle → Gruppen → Rules**): ein Charakter in einer Corporation,
Allianz oder Fraktion, jeder Charakter vollständig geteilt, in oder nicht in einer anderen Gruppe, in einem State, eine
Anzahl PAPs in den letzten Tagen oder Discord verknüpft. Wähle *all of* oder *any of* und *must not*
für jede Bedingung. **Preview** zeigt vor dem Speichern, wer hinzugefügt, entfernt oder mit Schonfrist versehen würde.

- **Automatische** Gruppen („How pilots join“ → Automatic): Sovrel fügt jeden Piloten hinzu, der die Regeln erfüllt und
  dessen State berechtigt ist, und entfernt die, die sie nicht mehr erfüllen. Niemand kann beitreten oder anfragen.
- **Offene, beantragbare und versteckte** Gruppen mit Regeln: Piloten müssen die Regeln erfüllen, um beizutreten oder genehmigt zu werden,
  und werden entfernt, wenn sie sie nicht mehr erfüllen.
- **Schonfrist** (0 bis 30 Tage): Ein Mitglied, das die Regeln nicht mehr erfüllt, sieht einen Hinweis auf der Seite Gruppen und
  verlässt die Gruppe, wenn sie abläuft.
- Mitglieder, die ein Verwalter **von Hand hinzugefügt** hat, bleiben, egal was die Regeln sagen; die Mitgliederliste markiert sie.

Regeln werden geprüft, wenn du sie speicherst, wenn der State eines Piloten neu geprüft wird (Anmeldung, Zugehörigkeits-
oder Scope-Änderungen) und etwa stündlich für jede Gruppe. Änderungen werden im Audit-Log als
`group.member_added`, `group.member_removed` und `group.rules_grace_started` mit dem Grund
`rules` protokolliert, Regeländerungen als `group.rules_updated`.

## OIDC-Clients (Mit Sovrel anmelden)

Eine andere App (ein Wiki, ein Forum, ein Mapper) kann Piloten hierher schicken, statt eine eigene EVE-
Anwendung zu betreiben. Du brauchst `admin.oidc.manage` (Superadmins haben es). Öffne **Admin → OIDC-Clients**.

**Eine App mit Manifest hinzufügen (der einfache Weg).** Klicke **Add an app** und gib die Adresse der App
ein. Sovrel liest dort `/.well-known/sovrel-app.json` und füllt Name, Rücksprung-
URLs, Scopes, Refresh-Tokens und die EVE-Kategorien aus, die sie ausleiht. Wähle, wer sich anmelden darf, dann
speichere. Nennt das Manifest eine Einrichtungsseite, bekommst du einen Knopf **Finish setup in …**: Er öffnet die
App einmal und übergibt ihr Client-ID und Secret, sodass nichts von Hand kopiert wird (der Link funktioniert
einmal, 15 Minuten lang). **Update from app** beim Client liest das Manifest erneut und zeigt vor dem Speichern, was sich
geändert hat. Es werden nur öffentliche `https`-Adressen gelesen.

App-Autoren: Wie man ein Manifest und eine Einrichtungsseite schreibt, steht unter
[Apps anbinden](Connecting-Apps.md#let-admins-add-your-app-in-one-step).

**Das Menü Apps.** Jede aktivierte App erscheint in einem Bereich **Apps** im Menü der Mitglieder,
für die Piloten, die sich laut ihren Zugriffsregeln anmelden dürfen (Superadmins sehen jede App). Sie öffnet sich in einem neuen Tab,
unter der eigenen Adresse der App oder, falls keine gesetzt ist, unter der Seite hinter ihrer ersten Redirect-URI
(`https://map.example.com/`). Gäste sehen keine Apps. Entferne den Haken bei **Show in members' Apps menu** für eine
App, die Mitglieder nicht direkt öffnen sollen, etwa einen Bot oder einen Hintergrunddienst; sie kann sich trotzdem
anmelden.

**Das Menü anordnen.** Unter Admin → Organisation legt **Default menu** das Menü fest, mit dem jeder Pilot
beginnt: die Reihenfolge der Bereiche und Seiten, in welchem Bereich eine Seite oder App steht, ausgeblendete Seiten
und oben angeheftete Favoriten. Jeder Pilot kann sein eigenes mit **Customize menu** unten im Menü ändern
und mit **Use the default menu** zu deinem zurückkehren. Ein Layout ändert nie den
Zugriff: Eine Seite, die ein Pilot nicht öffnen darf, erscheint nicht, wo immer sie platziert ist.

**Eine App von Hand hinzufügen:**

1. **New client by hand.** Gib ihr einen Namen, wähle vertraulich (sie hat ein Secret) oder öffentlich (nur PKCE).
2. Füge die Redirect-URL der App ein, eine pro Zeile. Sie muss exakt passen. Nur `https`, außer
   `http://localhost` und `http://127.0.0.1` für einen Entwicklungsrechner. Keine Platzhalter.
3. Hake die Scopes an, die die App anfragen darf. `openid` ist immer an. Refresh-Tokens bleiben aus, außer
   du schaltest sie ein und nimmst `offline_access` dazu.
4. Wähle, welche States oder Gruppen sich anmelden dürfen. Ist nichts gewählt, können das nur Superadmins. Das ist
   der Standard, damit ein neuer Client nicht für alle offen ist.
5. Speichern. Kopiere die Client-ID und, bei einem vertraulichen Client, das Secret. Das Secret wird
   einmal angezeigt. Es zu rotieren ersetzt das alte sofort und meldet Piloten von dieser App ab,
   außer du hakst **Keep current sign-ins** an.
6. Piloten kommen direkt zur App: Deine Zugriffsregel entscheidet, wer hineinkommt, und niemand wird
   erneut gefragt, wenn die App mehr will. Ein Pilot kann eine App unter **Verbundene Dienste**
   ausschalten. Sie bleibt dann aus, bis er sie öffnet und auf dem Bildschirm von Sovrel erlaubt.
7. Optional, nur vertrauliche Clients: Hake Kategorien für **ESI token loan** an. Die App kann dann
   kurzlebigen EVE-Zugriff für die Charaktere von Piloten ausleihen (`POST /ext/v1/esi-token` mit ihrer
   Client-ID und ihrem Secret), beschränkt auf diese Kategorien und auf das, was
   jeder Charakter teilt, für Piloten, die sich bei der App angemeldet und sie nicht ausgeschaltet haben. Piloten sehen unter
   **Verbundene Dienste**, welche Apps was ausgeliehen haben. Siehe [EVE-Zugriff ausleihen](Connecting-Apps.md#borrow-eve-access).

8. Optional, Apps mit dem Scope `groups`: Drücke auf der Karte der App neben **Live updates** auf
   **Set up** und trage ihre Webhook-Adresse ein. Sovrel sagt der App dann, wenn sich State oder
   Gruppen eines Piloten ändern oder er den Zugang verliert. Dafür brauchst du deinen Passkey, und ein
   Signaturgeheimnis für die App wird einmal angezeigt. Piloten werden nicht
   erneut gefragt. **Send a test** prüft die Adresse, und die Karte zeigt die letzte Zustellung oder was schiefging. Siehe
   [Bei Änderungen benachrichtigt werden](Connecting-Apps.md#get-told-when-something-changes).

**Beispiel Wormies** (der Wurmloch-Mapper unter `https://map.example.com`): ein vertraulicher
Client mit Redirect `https://map.example.com/auth/allianceauth/callback`, Scopes
`openid profile groups characters offline_access`, Refresh-Tokens an, die Gruppen, die den
Mapper nutzen dürfen, und die Leihkategorie **Location**. Wormies liest `character_id`,
`character_name`, `characters`, `groups` und `state` aus userinfo; setze seinen Berechtigungs-Claim auf
`app_access`.

Der Issuer, den andere Apps nutzen, ist deine `PUBLIC_URL`. Wie eine App Piloten anmeldet, die Lese-API nutzt
und ESI ausleiht, mit Code, steht unter [Apps anbinden](Connecting-Apps.md).

## Zugriffskontrolle

States, ihre Regeln und Berechtigungen sowie Gruppen werden unter
**Admin → Zugriffskontrolle** verwaltet (braucht `admin.states.manage`). Nach welchen ESI-Kategorien Piloten gefragt werden,
wird unter **Admin → Organisation** festgelegt (die Stufe jeder Kategorie), nicht an einem State. Regelziele werden über ihren exakten
Ingame-Namen gefunden (zum Beispiel `Example Alliance.`, mit dem Punkt). Jede Änderung wird ins Audit-Log geschrieben,
mit wer sie gemacht hat und von welcher IP, und Piloten wechseln innerhalb von Sekunden in ihren neuen State.

Piloten treten Gruppen unter **Gruppen & SIGs** bei:

| Art | Wie Piloten hineinkommen |
|---|---|
| Offen | Direkt beitreten, wenn ihr State berechtigt ist |
| Auf Anfrage | Anfragen; ein Gruppenverwalter genehmigt oder lehnt in **Manage** ab |
| Nur auf Einladung | Für Nichtmitglieder verborgen; Verwalter fügen Piloten per Charaktername hinzu |

Nur Admins (`admin.states.manage`) machen jemanden zum Gruppenverwalter oder entziehen das. `groups.members.manage`
kann Mitglieder jeder Gruppe hinzufügen und entfernen; ein Gruppenverwalter kann das für seine eigene Gruppe.
Keiner von beiden kann eine Gruppe vergeben, die eine Berechtigung trägt, die er selbst nicht hat. Nur ein Superadmin kann
die Mitgliedschaft eines Superadmins ändern oder die einer Gruppe, die `admin.states.manage` gewährt.

Ein **Mitglieds-State** hat eine Corporation- oder Allianzregel. Guest (der Standard) und Blue (ein State,
dessen Regeln nur Standings oder eine Fraktion sind) sind Nicht-Mitglieds-States.

Die Mitgliedschaft folgt drei Regeln:

- Eine **manuelle Aufnahme** (aus Manage oder aus dem Kontobereich, einschließlich „add anyway“, wenn der
  State des Piloten nicht berechtigt ist) bleibt, wenn der Pilot von einem Mitglieds-State in einen anderen wechselt
  und wenn jemand die erlaubten States der Gruppe ändert. Sie wird entfernt, wenn der Pilot aus einem
  Mitglieds-State in einen Nicht-Mitglieds-State fällt. Jede dieser Entfernungen wird im Audit-Log mit dem Grund
  `left organization` protokolliert, und der Discord-Rollenabgleich wird in derselben Änderung eingereiht.
- Eine **automatische** Mitgliedschaft (ein offener Beitritt, eine genehmigte Anfrage oder eine Zeile aus der Zeit vor der
  manuellen Mitgliedschaft) wird entfernt, wenn der State des Piloten nicht mehr berechtigt ist. Diese Entfernung wird
  im Audit-Log mit dem Grund `state_not_eligible` protokolliert.
- Eine **manuelle Entfernung** sperrt den Piloten für einen erneuten Beitritt oder die Genehmigung einer Anfrage,
  bis ein Verwalter ihn wieder hinzufügt. Die Organisation zu verlassen schreibt diese Sperre nicht.

`states.members.manage` (und `admin.states.manage`) kann den State eines Piloten erzwingen, mit optionalem
Grund und optionalem Ablauf. Die Neuprüfung der Zugehörigkeit behält diesen State. Fällt die Zugehörigkeit selbst
in einen Nicht-Mitglieds-State, wird eine Nicht-Mitglieds-Übersteuerung vorzeitig aufgehoben und mit dem Grund
`left organization` protokolliert. Eine Übersteuerung, die einen Mitglieds-State erzwingt, bleibt, und eine Audit-Zeile markiert,
dass sie den Piloten hält, nachdem er gegangen ist. Die Übersteuerung aufzuheben oder ablaufen zu lassen bringt
den Piloten zurück in die automatische Auswertung.
Dieselbe Vergaberegel gilt: Du kannst keinen State erzwingen, der eine Berechtigung trägt, die du nicht hast,
und nur ein Superadmin kann einen State erzwingen, der `admin.states.manage` gewährt, oder den State eines
Superadmins ändern. Der erzwungene State wird auf der State-Seite und im Kontobereich angezeigt.

- **Superadmin** umgeht alles. Beschränke das auf zwei oder drei vertrauenswürdige Personen. Ein Superadmin ernennt
  oder entzieht andere unter **Admin → Benutzer**; niemand kann dort seinen eigenen Superadmin entfernen.
- Der allererste Superadmin kommt über den einmaligen Setup-Link des Installers
  ([Installation, Schritt 5](Installation.md#5-become-superadmin-with-the-setup-link)), oder auf dem
  Server, nachdem sich dieser Charakter angemeldet hat:
  `docker compose exec sovrel core-api superadmin grant "Main Name"`
  (ohne Docker: `sudo sovrel superadmin grant "Main Name"`, unter Windows ohne `sudo`)
  (`revoke` mit demselben Namen nimmt es wieder weg). Ein Apostroph im Namen ist ungefährlich.
- Jede Statusänderung wird in die Tabelle `audit_logs` geschrieben. Ein Datenbank-Trigger blockiert Änderungen und
  Löschungen bestehender Zeilen, das Log kann also nur wachsen. Lies es unter **Admin → Audit-Log**.

## Benutzer

**Admin → Benutzer** listet jedes Konto, durchsuchbar nach jedem seiner Charaktere (auch Twinks), mit
Filtern für State, Gruppe, Token-Probleme, Standard-State, kein Discord und Superadmins. 50 Konten
pro Seite.

| Berechtigung | Gibt |
|---|---|
| `admin.users.view` | Das Verzeichnis und jeden Kontobereich, nur lesend |
| `admin.users.manage` | Die Aktionen unten (und die Ansicht) |
| `admin.audit.view` | **Admin → Audit-Log** |
| `groups.members.manage` | Mitglieder jeder Gruppe hinzufügen und entfernen |
| `states.members.manage` | Den State eines Piloten erzwingen oder aufheben |

Ein Kontobereich zeigt:
- seine Charaktere, mit Token-Status, Organisations-Scopes, die EVE nicht gewährt hat, und abgeschalteten Kategorien
- seinen State und die Regel, die ihn vergeben hat
- seine Gruppen und offenen Anfragen
- seine Discord-Verknüpfung und den letzten Abgleichfehler
- aktive Sitzungen und die letzte Anmeldung
- seinen Verlauf aus dem Audit-Log

**Aktionen**, jeweils mit dem Ausführenden ins Audit-Log geschrieben:
- den Main ändern (State, Gruppen und Startseiten folgen)
- zu einer Gruppe hinzufügen oder daraus entfernen (nur Gruppen, denen sein State beitreten darf; eine manuelle Aufnahme bleibt, wenn sich der State später ändert)
- einen State erzwingen oder diese Übersteuerung aufheben, wenn das Konto auch `states.members.manage` oder `admin.states.manage` hat
- den State jetzt neu prüfen
- Discord neu abgleichen
- überall abmelden
- einen Charakter entfernen (nicht den Main): CCP wird gebeten, seinen ESI-Zugriff zu beenden,
  und was Sovrel für ihn gespeichert hat, wird gelöscht. Befunde aus Hintergrundprüfungen
  bleiben für ihre Aufbewahrungsfrist. Der Pilot kann ihn wieder hinzufügen, indem er sich mit
  ihm anmeldet; um ihn fernzuhalten, setze ihn auf die Blacklist.
- einen Charakter in ein anderes Konto verschieben (Token und Daten bleiben erhalten)
- das Konto mit einem anderen zusammenführen, wenn eine Person zwei Konten hat: Charaktere,
  Gruppen, Bewerbungen und der Rest wandern hinüber, und dieses Konto wird gelöscht. Das
  Audit-Log behält seine Einträge unter der alten Konto-ID; der Merge-Eintrag verbindet beide.
- das Konto sperren, mit Grund und optionalem Enddatum: Es wird abgemeldet, kann sich nicht
  anmelden und verliert seine Discord-Rollen. Nichts wird gelöscht; das Aufheben der Sperre
  oder das Enddatum stellt alles wieder her.
- das Konto löschen, so wie das eigene Löschen des Piloten

Die letzten fünf verlangen eine frische MFA-Bestätigung. Nur ein Superadmin wendet sie auf das
Konto eines Superadmins an, und niemand führt hier sein eigenes Konto zusammen, sperrt oder
löscht es oder verschiebt einen Charakter hinein. Ein Superadmin kann im Panel außerdem **die Zwei-Schritt-Anmeldung zurücksetzen**
(alle Passkeys und Authenticator-Apps), bestätigt mit einem Passkey.

Piloten können ihren Main auch selbst unter **Charaktere → Make main** ändern und dort einen
Twink mit **Remove** entfernen.

Die Blacklist liegt unter **Admin → Sperrliste**: Charaktere auf der Blacklist können sich nicht anmelden.

## Audit-Log

**Admin → Audit-Log** zeigt jeden Eintrag, neueste zuerst, 50 pro Seite. Filtere nach Aktion (oder jeder
Aktion einer Art, etwa allen Gruppenaktionen), nach Datum, nach Text in den IDs und Details oder nach
Konto. Aus einem Kontobereich öffnet **Full history** das Log gefiltert auf dieses Konto. Dieser
Filter umfasst, was mit ihm gemacht wurde, was es getan hat, seine Charaktere und Gruppenänderungen, die es betreffen.
Einträge, deren Akteur als „Sovrel“ erscheint, stammen von Sovrel selbst oder von einem Konto, das inzwischen
gelöscht wurde.
