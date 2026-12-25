<!-- Übersetzung von Background.md. Entwurf, noch nicht von Muttersprachlern geprüft. -->

# Hintergrund und Einwilligung

Was Sovrel von selbst tut, die Anmelde-Limits und wie die Einwilligung der Piloten funktioniert.

## Hintergrundaufgaben

Was Sovrel von selbst tut, damit es dich in den Logs nicht überrascht:

| Aufgabe | Wann |
|---|---|
| CCPs statische Daten (SDE) importieren: Namen, Gruppen, Karte und die Skills, die jedes Item braucht | Beim Start, dann alle 6 Stunden, wenn CCP ein neues Release veröffentlicht hat; 15 Minuten nach einem fehlgeschlagenen Import |
| Abgelaufene Sitzungen löschen | Stündlich (Sitzungen halten 14 Tage) |
| Cloudflare-IP-Bereiche aktualisieren | Täglich, nur mit `TRUST_CLOUDFLARE_IPS=true` |
| Charakternamen, Corps, Allianzen nachschlagen | Wenn eine Seite sie braucht, 7 Tage zwischengespeichert |
| Corporation / Allianz jedes Charakters neu prüfen und States der Konten aktualisieren | Jeder Charakter alle `AFFILIATION_INTERVAL_MINUTES` (Standard 60; Durchlauf alle 5 Minuten, 1000 Charaktere pro ESI-Aufruf). CCP speichert diese Daten eine Stunde zwischen, ein Pilot, der die Corporation verlässt, verliert den Zugang also innerhalb des Intervalls plus bis zu einer Stunde, nicht sofort. Die IT-Seite zeigt den schlimmsten Fall. |
| ESI-Tokens erneuern | Jedes Token täglich, bis zu 100 pro Durchlauf, wodurch es auch auf den neuesten Vault-Schlüssel umzieht. Access-Tokens bleiben bis eine Minute vor Ablauf im Speicher, damit Jobs nicht bei jedem ESI-Aufruf ein Token erneuern. Ein Token, das CCP ablehnt, wird als **revoked** markiert; das eines übertragenen Charakters als **owner changed** (beides landet im Audit-Log). Der Pilot meldet sich mit dem Charakter erneut an, um das zu beheben. |
| Kontaktlisten für standingbasierte States lesen | Alle 30 Minuten pro Corp / Allianz, die in einer `standing_min`-Regel steht |
| Eine fehlgeschlagene Corporation-Abfrage aus der Anmeldung wiederholen | Innerhalb von Sekunden, mit Backoff |
| Den State jedes Piloten neu prüfen | Sekunden, nachdem ein Admin die Regeln oder die Priorität eines States ändert oder einen State löscht |
| Discord-Rollen und -Nicknames abgleichen | Sekunden, nachdem sich State oder Gruppen eines verknüpften Piloten ändern oder ein Admin eine Rollenzuordnung ändert; jedes verknüpfte Konto stündlich neu geprüft (nur mit eingerichtetem Discord) |
| Die Seitendaten jedes Charakters lesen (Skills, Standort, Wallet, Assets, Verträge, Mails, Kills, Kontakte, öffentlicher Werdegang) | Pro Bereich in eigenem Intervall: Standort alle 15 Minuten, Skills / Wallet / Verträge / Mails / Kills stündlich, Assets und Kontakte alle 6 Stunden, öffentlicher Werdegang täglich. Nur für Charaktere, deren Token diese Kategorie gewährt; bis zu 25 Charaktere pro Bereich pro Durchlauf (alle 5 Minuten). Bereiche, deren Kategorie abgeschaltet wurde oder deren Token verloren ging, werden beim nächsten Durchlauf gelöscht. |
| Verbundene Corporation-Wallets lesen (Salden der sieben Divisionen und ihr Journal) | Jede verbundene Corporation stündlich, bis zu 20 pro Durchlauf (alle 5 Minuten). Eine Corporation, deren Charakter sie verlassen, die Ingame-Rolle verloren oder seinen Login verloren hat, wird übersprungen, und der Grund steht auf der Seite Corp-Wallets. Journaleinträge werden 180 Tage aufbewahrt |
| Hintergrundprüfungen (siehe [Hintergrundprüfungen](Organisation.md#background-checks-reports-and-hr)) | Alle 30 Minuten über alle Konten, wobei nur seit dem letzten Lauf gespeicherte Zeilen gelesen werden; Admin → Hintergrundprüfungen → **Run now** startet sofort einen. Öffentliche Daten zu fremden Charakteren (Corporation, Werdegang) werden alle 5 Minuten in kleinen Paketen abgefragt. Die Blacklist-Tabelle der Allianz wird täglich gelesen (nach einem Fehler stündliche Wiederholung). Der Discord-Digest geht täglich oder wöchentlich raus, falls eingerichtet |
| CEOs, Allianz-Executors und Direktorrollen für den Organisationsbaum lesen | Jede Einheit stündlich (Durchlauf alle 5 Minuten); sofort eingereiht, nachdem ein Admin eine Allianz hinzufügt |
| Die Job-Warteschlange aufräumen | Jede Minute: Jobs freigeben, deren Worker abgestürzt ist; fehlgeschlagene Jobs nach 7 Tagen löschen |

All das läuft als Jobs in der Tabelle `background_jobs`. Ein Job, der immer wieder scheitert, hat am Ende
`failed_at` gesetzt und den Grund in `last_error`:

```sql
SELECT queue, attempts, failed_at, last_error FROM background_jobs ORDER BY id DESC LIMIT 20;
```

**Standingbasierte States brauchen einen Kontakte-Scope.** Die Kontaktliste einer Corporation wird mit
dem Token eines beliebigen Mitglieds gelesen, das `esi-corporations.read_contacts.v1` gewährt hat (für eine Allianz:
`esi-alliances.read_contacts.v1`). Schalte **Corp & alliance contacts** unter Admin →
Organisation ein oder lass ein Mitglied ihn gewähren. Bis dahin kann die Regel nicht greifen, und
`contact_sync_status.last_error` sagt, warum.

## Anmelde-Ratenbegrenzung

Jede Client-IP darf 30 Anfragen pro Minute an `/sso/*` und `/discord/*` stellen (eine Anmeldung braucht zwei).
Die OIDC-Endpunkte haben eigene Grenzen, eingestellt in
[Konfiguration](Configuration.md): `/oauth/authorize` (30 pro IP), `/oauth/token` und
`/oauth/revoke` (120 pro Client-ID und IP, und 60 pro IP) und `/oauth/jwks` (60 pro IP).
Mehr als das Kontingent bekommt für den Rest der Minute `429 Too Many Requests`. Das Log sagt
„Sign-in rate limit hit“ für `/sso/*` und `/discord/*`. Das ist immer aktiv, egal was vor Sovrel steht.
Hinter einem Proxy wirkt die Begrenzung nur pro Pilot, wenn `TRUSTED_PROXIES` stimmt: sonst scheinen
alle Piloten von der Adresse des Proxys zu kommen und teilen sich ein Kontingent.

## Einwilligung und Pilotendaten

- **Was die Anmeldung erfragt.** Die Anmeldung fragt EVE nur nach *Identity & corporation roles*,
  und die Anmeldeseite sagt das. Jede andere Kategorie wird pro Charakter geteilt, aus dem
  Bereich, der sie braucht (oder aus Charaktere): ein kurzer Bildschirm dazu, was geteilt wird, dann
  EVEs Seite, auf der der Pilot genau diesen Charakter wählen muss (jeder andere wird ignoriert). Die Anfrage
  behält, was der Charakter bereits teilt.
- **Geteilt, bis es ausgeschaltet wird.** Was ein Charakter teilt, muss er nie erneut teilen: nicht nach
  einem Update und nicht für eine App oder ein Add-on, das du später verbindest. Ein Pilot schaltet eine
  Kategorie unter **Charaktere & Tokens** aus oder eine einzelne App oder ein Add-on unter
  **Verbundene Dienste** (`sharing_off`), und das bleibt aus. Beendet EVE Sovrels Zugriff auf einen
  Charakter, fragt **Re-auth** bei EVE alles an, was er vorher geteilt hat.
- **Einen Charakter hinzufügen.** Der Bildschirm listet die Kategorien mit Stufe Requested und das, was die
  anderen Charaktere des Piloten teilen. **Add and share** erledigt alles mit einer EVE-Anmeldung;
  **Just add** teilt sonst nichts.
- **Mehrere auf einmal.** Auf **Charaktere & Tokens** hakt ein Pilot jede gewünschte Kategorie für einen Charakter an
  und drückt dann **Share N with one EVE sign-in**: ein Bildschirm listet sie alle, und eine EVE-Anmeldung
  fragt alle an (`POST /sso/start` mit `grant=skills,wallet`). **Turn all on** macht dasselbe
  für alles, was die Organisation nicht abgeschaltet hat, und **Turn all off** schaltet jede
  Kategorie außer Identity ab. Eine Charakterseite mit mehreren nicht geteilten Bereichen bietet
  ebenfalls **Share all** an. Gewährt EVE nur einen Teil, bleibt der gewährte Teil erhalten, und die Seite
  sagt, was fehlt. **I agree** hält die Zustimmung fest (Scopes, Richtlinienversion,
  Zeit, IP in `scope_consents`). Eine HR-Bewerbung fragt alle Kategorien auf einmal an.
- **Stufen.** Unter Admin → Organisation → **What Sovrel asks pilots for** ist jede Kategorie
  **Off** (nie angefragt, Bereiche ausgeblendet), **Optional** (Standard: Piloten können sie teilen) oder
  **Requested** (Piloten werden zusätzlich erinnert). **Set every category to** Off, Optional oder
  Requested ändert alle auf einmal (zum Übernehmen speichern). Scopes werden nicht pro State gesetzt. Ein Pilot kann
  in einem Bereich **Not now** antworten; Leiter sehen „chose not to share“.
- **Erinnerungen für Requested-Kategorien.** Startseite und Charaktere zeigen eine Karte, die pro
  Charakter jede Requested-Kategorie auflistet, die er nicht teilt, mit **Share** (eine EVE-Anmeldung für alle)
  und **Not now**. Ein Charakter mit verlorenem Token erscheint nicht; er braucht zuerst eine Anmeldung.
  Die Karte verschwindet, sobald jede Kategorie geteilt oder abgelehnt ist. Einem Piloten, der ablehnt,
  wird nichts weggenommen: Es gibt keine Stufe „Required“.
- **Was Leiter sehen.** Mitglieder & Compliance hat eine Spalte pro Requested-Kategorie: *Granted*
  (jeder Charakter teilt sie), *No answer*, *Declined*, *Switched off* oder *No token*, wobei der Wert
  angezeigt wird, der am meisten Aufmerksamkeit braucht. Öffnet man einen Piloten, steht dort die Antwort jedes Charakters, mit dem
  Datum einer Ablehnung. Ein Filter **No answer** pro Kategorie findet, wer nicht geantwortet hat, und der CSV-Export
  hat dieselben Spalten.
- **Eine spätere Anmeldung behält, was geteilt wurde.** Funktioniert das gespeicherte Token eines Charakters noch und
  enthält mehr als die neue Anmeldung, behält Sovrel es (es fragt vorher bei EVE nach).
- **Nachträglich einschränken.** Auf **Charaktere & Tokens** hat jeder Charakter einen Schalter pro Kategorie
  (Identity & corporation roles ist immer an). Eine abzuschalten schreibt eine Zeile in `scope_restrictions`
  (Zeit, IP) und `consent.category_restricted` ins Audit-Log; Sovrel nutzt diese
  Scopes sofort nicht mehr und löscht die gespeicherten Zeilen. Befunde der Hintergrundprüfung, die bereits aus dieser
  Kategorie entstanden sind, bleiben als Nachweis erhalten, bis die Aufbewahrungsfrist sie entfernt (siehe unten). Leiter sehen
  die Daten selbst nicht mehr. Die Kategorie bleibt auch bei späteren Anmeldungen aus, obwohl
  EVEs eigene Freigabe den Scope noch auflistet (`esi_tokens.ccp_scopes`). Wieder Einschalten
  stellt sie sofort wieder her, wenn EVE sie noch gewährt; sonst meldet sich der Pilot noch einmal an.
  Leiter sehen die abgeschalteten Kategorien jedes Mitglieds in der Mitgliederliste ihrer Startseite.
  Eine Kategorie abzuschalten markiert das Token nicht als ungültig. Charaktere listet Anmelde-Scopes,
  die EVE nicht gewährt hat und die eine weitere Anmeldung brauchen. Piloten können
  Sovrel auf CCPs Seite für Drittanbieter-Anwendungen vollständig entfernen.
- **Was gespeichert wird.** Die Charakterseite speichert Zusammenfassungen, keine Kopien: Summen, Anzahlen und die
  letzten paar Einträge (bei Mail: die 5 neuesten Betreffe und Absender, nie Inhalte; bei Assets:
  Anzahlen und die 5 größten Orte; bei der Wallet: nur den Saldo), eine Zeile pro Charakter und
  Bereich in `character_snapshots`.
- **Aufbewahrung.** Ein Bereich wird gelöscht, sobald seine Kategorie abgeschaltet wird, und beim nächsten
  Durchlauf (innerhalb von 5 Minuten), nachdem das Token verloren ging oder der Scope verschwindet. Befunde, die bereits
  aus diesem Bereich entstanden sind, bleiben, bis die Aufbewahrungsfrist sie entfernt. Das Konto
  oder den Charakter zu löschen löscht alles davon. Ein Pilot, der geht, bleibt nur für Leiter der Einheiten
  lesbar, in denen sein Main jetzt ist, denn die Sichtbarkeit folgt dem Main; für Daten von Piloten, die
  gegangen sind, aber ihr Token behalten, gibt es noch keine Frist.
- **Löschanfragen.** Widerrufe vor dem SQL-Delete die ESI-Freigaben dieses Piloten
  (**Admin → Notfall** oder `POST /api/v1/admin/users/<account id>/revoke-esi` mit der
  Bestätigungsphrase). Das Delete vernichtet den Geheimtext, und CCP kann danach nicht mehr benachrichtigt werden.
  Einen Piloten zu bannen führt denselben Widerruf aus, bevor das lokale Token gelöscht wird. Ein Konto zu löschen
  entfernt seine Charaktere, Tokens, Sitzungen, Einwilligungsnachweise
  und Gruppenmitgliedschaften (`DELETE FROM accounts WHERE id = '<account id>';`). Das Audit-Log
  ist nur erweiterbar und wird nicht gelöscht: Die Verknüpfung seiner Einträge mit dem Konto wird entfernt,
  aber die Einträge behalten die IDs, um die es ging, und manche behalten einen Namen in ihren Details (zum Beispiel ein
  Charakter, der zu einer Gruppe hinzugefügt wurde). Das ist so gewollt: Audit-Einträge werden aufbewahrt und pseudonymisiert,
  nicht gelöscht, weil sie festhalten, wer worauf Zugriff hatte. Sag das dem Piloten.
