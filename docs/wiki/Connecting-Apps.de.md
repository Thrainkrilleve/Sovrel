<!-- SPDX-FileCopyrightText: 2026 Thrainkrilleve -->
<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<!-- Übersetzung von Connecting-Apps.md (Entwurf, noch nicht von Muttersprachlern geprüft). Bei Änderungen an Connecting-Apps.md bitte hier nachziehen. -->

# Apps anbinden

Wie du eine andere App (ein Wiki, ein Forum, einen Mapper, einen Bot) Piloten mit Sovrel anmelden
lässt, lesen lässt, was sie teilen, und für sie EVE-Zugriff leihst. Sovrel ist ein OpenID Connect
Provider, also funktioniert jede OIDC-Bibliothek. Ein Admin registriert die App; das Registrieren
steht unter [Betrieb → OIDC-Clients](Access-Control.md#oidc-clients-sign-in-with-sovrel).

In den Beispielen läuft Sovrel unter `https://auth.example.com` (seine `PUBLIC_URL`) und die App
unter `https://app.example.com`.

## Was du vom Admin bekommst

| Einstellung | Wert |
|---|---|
| Issuer | `https://auth.example.com` |
| Client-ID | `svc_…` |
| Client-Secret | `svs_…`, wird einmal angezeigt. Öffentliche Clients (nur PKCE) haben keines |
| Redirect-URI | Genau das, was der Admin registriert hat, zum Beispiel `https://app.example.com/callback`. Nur `https`, außer `http://localhost` und `http://127.0.0.1` für die Entwicklung |
| Scopes | Was der Client anfragen darf. `openid` ist immer erlaubt |

Alles andere kommt aus der Discovery:

```sh
curl -s https://auth.example.com/.well-known/openid-configuration
```

Sie listet die Adressen für Authorize, Token, Userinfo, JWKS, Widerruf und Session-Ende. Sovrel
unterstützt nur den Authorization Code Flow mit PKCE (S256).

## Scopes und Claims

| Scope | Was die App bekommt |
|---|---|
| `openid` | `sub`: die Konto-ID in Sovrel (eine UUID), nie eine Charakter-ID |
| `profile` | `name` (der Main), `preferred_username`, IDs und Namen von Charakter, Corporation und Allianz des Mains, und `character_id` / `character_name` |
| `groups` | `groups` (Slugs der Gruppen) und `state` (der Slug des States) |
| `eve` | ein Objekt `eve` mit Charakter, Corporation und Allianz des Mains |
| `characters` | jeden Charakter des Kontos, Twinks eingeschlossen, aus Userinfo und der Lese-API |
| `offline_access` | ein Refresh-Token, wenn der Admin Refresh-Tokens eingeschaltet hat |

Userinfo enthält außerdem `app_access: true`. Sovrel antwortet nur, solange die Zugriffsregeln
der App den Piloten hineinlassen, also kann eine App, die einen Claim „darf diese App nutzen“
will, darauf zeigen.

## Einen Piloten anmelden

### 1. Den Piloten zu Sovrel schicken

Erzeuge einen PKCE-Verifier und eine Challenge, einen `state` und eine `nonce`, bewahre sie in
der Session des Piloten auf und leite den Browser zur Authorize-Adresse weiter. In Python:

```python
import base64, hashlib, secrets
from urllib.parse import urlencode

verifier = secrets.token_urlsafe(64)
challenge = base64.urlsafe_b64encode(
    hashlib.sha256(verifier.encode()).digest()
).rstrip(b"=").decode()
state, nonce = secrets.token_urlsafe(16), secrets.token_urlsafe(16)

url = "https://auth.example.com/oauth/authorize?" + urlencode({
    "response_type": "code",
    "client_id": "svc_…",
    "redirect_uri": "https://app.example.com/callback",
    "scope": "openid profile groups",
    "state": state,
    "nonce": nonce,
    "code_challenge": challenge,
    "code_challenge_method": "S256",
})
```

Nutze den Systembrowser, keine eingebettete Web-View. Der Pilot meldet sich bei Bedarf mit EVE
an und kommt direkt zu deiner App zurück. Sovrel zeigt nur dann einen Bildschirm, wenn der Pilot
deine App ausgeschaltet hat oder du `prompt=consent` sendest.

`prompt=login` oder `max_age` lässt den Piloten sich erneut mit EVE anmelden. `prompt=none`
zeigt nie einen Bildschirm und antwortet stattdessen mit `login_required` oder
`consent_required`.

### 2. Den Code eintauschen

Sovrel leitet zu `https://app.example.com/callback?code=…&state=…` weiter. Prüfe `state` und
tausche den Code dann innerhalb von 60 Sekunden ein. Ein Code funktioniert einmal.

Die Beispiele lesen Client-ID und Secret aus `$CLIENT_ID` und `$CLIENT_SECRET`; halte das Secret
aus deinem Code und deiner Shell-History heraus.

```sh
curl -s https://auth.example.com/oauth/token \
  -u "$CLIENT_ID:$CLIENT_SECRET" \
  -d grant_type=authorization_code \
  -d code="$CODE" \
  -d redirect_uri=https://app.example.com/callback \
  -d code_verifier="$VERIFIER"
```

Ein öffentlicher Client lässt `-u` weg und schickt stattdessen `-d client_id=$CLIENT_ID`. Ein
vertraulicher Client kann `client_id` und `client_secret` auch im Body schicken. Die Antwort:

```json
{
  "access_token": "…",
  "token_type": "Bearer",
  "expires_in": 600,
  "id_token": "eyJ…",
  "refresh_token": "…",
  "scope": "openid profile groups"
}
```

`refresh_token` ist nur mit `offline_access` und eingeschalteten Refresh-Tokens dabei.

### 3. Prüfen, wer es ist

Entweder prüfst du das ID-Token (ES256) gegen `https://auth.example.com/oauth/jwks`: `iss` ist
der Issuer, `aud` ist deine Client-ID, `nonce` ist die, die du geschickt hast. Oder du rufst
Userinfo auf:

```sh
curl -s https://auth.example.com/oauth/userinfo \
  -H "Authorization: Bearer $ACCESS_TOKEN"
```

```json
{
  "sub": "5f0c…",
  "name": "Pilot Name",
  "character_id": 2112345678,
  "character_name": "Pilot Name",
  "groups": ["capitals", "fc"],
  "state": "member",
  "app_access": true
}
```

Bilde `state` und `groups` bei jeder Anmeldung auf die Rollen deiner App ab. Ein Pilot, der den
State oder die Gruppe verliert oder auf der Sperrliste landet, bekommt kein neues Token.

### 4. Angemeldet halten

Access- und ID-Tokens gelten 10 Minuten. Mit einem Refresh-Token:

```sh
curl -s https://auth.example.com/oauth/token \
  -u "$CLIENT_ID:$CLIENT_SECRET" \
  -d grant_type=refresh_token \
  -d refresh_token="$REFRESH_TOKEN"
```

Jeder Refresh liefert ein neues Refresh-Token; speichere es und verwirf das alte.
Refresh-Tokens gelten 30 Tage. Wer ein schon benutztes erneut vorlegt, widerruft die ganze
Anmeldung, außer bei einer Wiederholung innerhalb von 30 Sekunden.

### 5. Abmelden

Um auch die Sovrel-Session des Piloten zu beenden, schick den Browser zur Session-Ende-Adresse:

```text
https://auth.example.com/oauth/end_session?id_token_hint=<id token>&post_logout_redirect_uri=https://app.example.com/callback&state=<state>
```

Der Pilot bestätigt und kehrt dann zu `post_logout_redirect_uri` zurück, die eine der
registrierten Redirect-URIs des Clients sein muss. Um nur die Tokens deiner App zu verwerfen:

```sh
curl -s https://auth.example.com/oauth/revoke \
  -u "$CLIENT_ID:$CLIENT_SECRET" \
  -d token="$REFRESH_TOKEN" \
  -d token_type_hint=refresh_token
```

## Lesen, was der Pilot teilt

Die Lese-API nimmt dasselbe Access-Token. Schick es im Header `Authorization`; ein Token im
Query-String wird abgelehnt.

| Route | Scope | Liefert |
|---|---|---|
| `GET /ext/v1/me` | `openid` | `account_id`, die gewährten `scopes`, den Main (mit `profile` oder `eve`), `state` und `groups` (mit `groups`) |
| `GET /ext/v1/me/groups` | `groups` | `state` (`{slug, name}` oder `null`) und `groups` (`[{slug, name}]`) |
| `GET /ext/v1/me/characters` | `characters` | Jeden Charakter des Kontos, den Main zuerst |

```sh
curl -s https://auth.example.com/ext/v1/me/characters \
  -H "Authorization: Bearer $ACCESS_TOKEN"
```

```json
{
  "characters": [
    {
      "character_id": 2112345678,
      "name": "Pilot Name",
      "is_main": true,
      "corporation": { "id": 98000001, "name": "Corp Name" },
      "alliance": { "id": 99000001, "name": "Alliance Name" }
    }
  ]
}
```

`corporation` und `alliance` sind `null`, wenn Sovrel sie nicht kennt. Fehler sehen so aus:
`{"error": "...", "error_description": "..."}`:

| Status | `error` | Wann |
|---|---|---|
| 400 | `invalid_request` | Das Token stand im Query-String |
| 401 | `invalid_token` | Kein Token, oder es ist unbekannt, abgelaufen, widerrufen oder nicht mehr erlaubt |
| 403 | `insufficient_scope` | Dem Token fehlt der Scope der Route |
| 429 | | Zu viele Anfragen |
| 503 | | Sovrel ist im Wartungsmodus |

Um zu prüfen, ob ein Token noch gilt, rufe `/ext/v1/me` auf.

Dieselben Routen als OpenAPI-3.1-Datei, um einen Client zu erzeugen:
[`openapi-read-api.yaml`](../openapi-read-api.yaml).

## Bei Änderungen benachrichtigt werden

Statt immer wieder nachzufragen, kann eine App sich von Sovrel sagen lassen, wenn sich State oder
Gruppen eines Piloten ändern. Ein Admin richtet das auf der Karte der App ein (**Live updates** unter
Admin → OIDC Clients): die Adresse, an die gepostet wird und die eine öffentliche `https`-Adresse sein
muss, und ein Signaturgeheimnis, das einmal angezeigt wird. Die App braucht den Scope `groups`. Die
Updates gelten für alle Piloten, die sich damit bei der App anmelden, und niemand wird erneut gefragt.

```json
{
  "type": "account.groups_changed",
  "timestamp": "2026-12-24T18:00:00Z",
  "data": {
    "sub": "5f0c…",
    "app_access": true,
    "state": "member",
    "groups": ["capitals", "fc"]
  }
}
```

| `type` | Gesendet, wenn |
|---|---|
| `account.state_changed` | sich der State des Piloten ändert oder ob er die App nutzen darf |
| `account.groups_changed` | sich die Gruppen des Piloten ändern |
| `webhook.test` | ein Admin **Send a test** gedrückt hat. `data` ist leer |

- `data` ist der Pilot, wie er jetzt ist, nicht nur die Änderung. `sub` ist die Id aus der Anmeldung,
  `state` und `groups` sind Slugs. Wenn Sovrel der App zum ersten Mal von einem Piloten erzählt, sendet
  es beide Ereignisse.
- **Ist `app_access` `false`, melde den Piloten ab.** Er hat die App ausgeschaltet, den State oder die
  Gruppe verloren, die ihn hereinließ, oder wurde gelöscht. `state` ist dann `null` und `groups` leer.
- Änderungen kommen innerhalb von etwa einer Minute an. Antworte innerhalb von 10 Sekunden mit einem
  beliebigen `2xx`. Alles andere wird nach 1, 2, 4 und so weiter bis 60 Minuten erneut versucht.
- Ein Ereignis kann zweimal kommen, mit derselben `webhook-id`. Es zweimal zu verarbeiten schadet nicht.

Prüfe die Signatur, bevor du einem Post vertraust. Sie folgt
[Standard Webhooks](https://www.standardwebhooks.com/), wofür es Bibliotheken für die meisten Sprachen
gibt. Von Hand, in Python:

```python
import base64, hashlib, hmac, time

def genuine(secret: str, headers, body: bytes) -> bool:
    msg_id, sent = headers["webhook-id"], headers["webhook-timestamp"]
    if abs(time.time() - int(sent)) > 300:
        return False
    key = base64.b64decode(secret.removeprefix("whsec_"))
    mac = hmac.new(key, f"{msg_id}.{sent}.".encode() + body, hashlib.sha256)
    return hmac.compare_digest(
        "v1," + base64.b64encode(mac.digest()).decode(), headers["webhook-signature"]
    )
```

`body` sind die Bytes, wie sie ankamen, vor jedem JSON-Parsen.

Eine Brücke zu einem Voice-Server in einem privaten Netz hat keine öffentliche Adresse. Gib ihr eine
hinter deinem Webserver, oder lass sie stattdessen `/ext/v1/me/groups` lesen.

## EVE-Zugriff leihen

Eine vertrauliche App kann sich für einen Charakter eines Piloten ein kurzlebiges
ESI-Access-Token leihen und braucht so keine eigene EVE-Anwendung. Der Admin hakt an seinem
Client die Kategorien an, die die App leihen darf, der Pilot muss sich bei der
App angemeldet haben, und der Charakter muss die Kategorie unter **Charaktere & Tokens**
teilen. Ruf es von deinem Server auf, nie aus einem Browser:

```sh
curl -s https://auth.example.com/ext/v1/esi-token \
  -u "$CLIENT_ID:$CLIENT_SECRET" \
  -H "Content-Type: application/json" \
  -d '{"character_id": 2112345678}'
```

```json
{
  "access_token": "eyJ…",
  "token_type": "Bearer",
  "expires_in": 1140,
  "scopes": ["esi-location.read_location.v1", "esi-location.read_online.v1"],
  "character_id": 2112345678
}
```

Ruf dann ESI damit auf und behalte es, bis `expires_in` abgelaufen ist:

```sh
curl -s https://esi.evetech.net/characters/2112345678/location \
  -H "Authorization: Bearer $ESI_TOKEN" \
  -H "X-Compatibility-Date: 2025-08-26"
```

Du bekommst nie ein Refresh-Token, und das Token deckt nur die verliehenen Scopes ab. Jeder
Grund, aus dem eine Leihe für einen Charakter abgelehnt werden kann (unbekannt,
ausgeschaltet, nicht erlaubt, nichts zu verleihen), liefert dasselbe `404 no_token`, damit eine App
nicht ausprobieren kann, welche Charaktere es gibt. Andere Antworten: `401 invalid_client`
(falsche ID oder falsches Secret), `403 unauthorized_client` (die App ist öffentlich,
deaktiviert oder leiht nichts), `429` und `503 temporarily_unavailable` (EVE SSO ist
ausgefallen; versuch es noch einmal). Der Pilot sieht jede Leihe unter **Verbundene Dienste**.

## Admins deine App in einem Schritt hinzufügen lassen

Stell ein Manifest unter `https://app.example.com/.well-known/sovrel-app.json` bereit, und ein
Admin tippt unter **Admin → OIDC-Clients → Add an app** nur noch die Adresse deiner App ein:

```json
{
  "name": "Wormhole mapper",
  "client_type": "confidential",
  "redirect_uris": ["https://app.example.com/callback"],
  "scopes": ["openid", "profile", "characters", "groups", "offline_access"],
  "refresh_tokens": true,
  "esi_categories": ["location"],
  "setup_uri": "https://app.example.com/sovrel/setup",
  "url": "https://app.example.com/"
}
```

`url` ist, wo Mitglieder die App aus dem Menü **Apps** von Sovrel öffnen. `setup_uri` ist
optional: Damit bekommt der Admin einen Button **Finish setup**, der
`https://app.example.com/sovrel/setup?issuer=https://auth.example.com&code=svsu_…` öffnet.
Prüfe, dass `issuer` ein Sovrel ist, das du erwartest, und hol dann die Zugangsdaten ab (der
Code funktioniert einmal, 15 Minuten lang):

```sh
curl -s https://auth.example.com/ext/v1/app-setup \
  -H "Content-Type: application/json" \
  -d '{"code": "svsu_…"}'
```

```json
{ "client_id": "svc_…", "client_secret": "svs_…", "issuer": "https://auth.example.com" }
```

Speichere beides und lies alles andere aus der Discovery.

## Gängige Tools einrichten

Für jedes gilt: Ein Admin legt die App von Hand unter **Admin → OIDC-Clients** an
([Schritte](Access-Control.md#oidc-clients-sign-in-with-sovrel)), als **vertraulichen** Client mit den Scopes `openid`, `profile`
und `groups`, und wählt, wer sich anmelden darf.

**Sovrel kennt keine E-Mail-Adressen** und schickt keine. Ein Tool, das eine braucht, muss den
Piloten fragen oder einen anderen Claim nehmen. Nimm `sub`: Er ändert sich nie, `name` dagegen
mit dem Main.

| Tool | Geht mit Sovrel |
|---|---|
| Discourse | Ja |
| Wiki.js 3 | Ja, mit `sub` statt der E-Mail-Adresse |
| Wiki.js 2 | Nein: Seine OpenID-Connect-Anmeldung nutzt kein PKCE, das Sovrel verlangt |
| BookStack | Nein: Es nimmt nur RS256-Signaturen an und braucht eine E-Mail-Adresse |
| Wanderer und Pathfinder | Nicht als Anmeldung. Sovrel kann aber die Tür davor bewachen |

Die Einstellungen stammen aus Dokumentation und Quellcode der Tools vom Dezember 2026. Probiere
sie mit einem Konto aus, bevor du sie ankündigst.

### Discourse

Redirect-URI: `https://forum.example.com/auth/oidc/callback`. Suche in den Einstellungen von
Discourse nach `openid_connect`:

| Einstellung | Wert |
|---|---|
| `openid_connect_enabled` | an |
| `openid_connect_discovery_document` | `https://auth.example.com/.well-known/openid-configuration` |
| `openid_connect_client_id`, `openid_connect_client_secret` | von Sovrel |
| `openid_connect_authorize_scope` | `openid profile groups` |
| `openid_connect_use_pkce` | an. Standard ist aus, und ohne PKCE lehnt Sovrel die Anmeldung ab |
| `openid_connect_groups_claim` | `groups` |

Discourse fragt jeden Piloten beim ersten Mal nach einer E-Mail-Adresse. Um eine
Discourse-Gruppe aus einer Sovrel-Gruppe zu füllen, wähle sie in den Mitgliedschaftseinstellungen
der Discourse-Gruppe aus, nachdem sich jemand aus ihr einmal angemeldet hat.

### Wiki.js

Nur Wiki.js 3. Füge die Strategie **OIDC / OpenID Connect** hinzu. Sie zeigt ihre Callback-URL,
etwa `https://wiki.example.com/_api/auth/<id>/callback`: Das ist die Redirect-URI.

| Einstellung | Wert |
|---|---|
| Client ID, Client Secret | von Sovrel |
| Issuer | `https://auth.example.com` |
| Use Discovery | an |
| Scopes | `openid profile groups`. Der Standard fragt nach `email`, das Sovrel ablehnt |
| Email Claim | `sub` |
| Require Verified Email | aus |
| Registration | an, sonst kommen nur Piloten hinein, die schon ein Konto haben |
| Map Groups | an, um Sovrels Gruppen zu nutzen |
| Unassign from groups no longer present in claim | an, damit ein Pilot, der eine Gruppe verliert, sie auch hier verliert |

Lege die Gruppen zuerst in Wiki.js an, benannt wie die Gruppen-Slugs in Sovrel. Das Wiki kann
diesen Konten keine Mails schicken, denn ihre „Adresse“ ist eine Konto-ID. Erlaube bei dieser
Strategie nicht nur bestimmte E-Mail-Adressen.

### BookStack

BookStack kann sich derzeit nicht über Sovrel anmelden. Es lehnt jedes ID-Token ab, das nicht mit
RS256 signiert ist, und Sovrel signiert mit ES256. Konten ohne E-Mail-Adresse lehnt es ebenfalls ab.

### Wanderer und Pathfinder

Beide melden Piloten direkt über EVE an und haben keine OpenID-Connect-Einstellung. Jedes behält
also seine eigene EVE-Anwendung und seine eigenen Zugriffslisten. Du kannst aber
[oauth2-proxy](https://oauth2-proxy.github.io/oauth2-proxy/) davorsetzen, sodass nur Piloten, die
Sovrel hereinlässt, den Mapper überhaupt erreichen. Dort melden sie sich wie bisher mit EVE an.

Redirect-URI: `https://map.example.com/oauth2/callback`. In `oauth2-proxy.cfg`, mit dem Mapper auf
Port 8000 derselben Maschine:

```ini
provider = "oidc"
oidc_issuer_url = "https://auth.example.com"
client_id = "svc_…"
client_secret = "svs_…"
redirect_url = "https://map.example.com/oauth2/callback"
scope = "openid profile groups"
code_challenge_method = "S256"
oidc_email_claim = "sub"
email_domains = ["*"]
upstreams = ["http://127.0.0.1:8000/"]
```

Setze außerdem `cookie_secret`; wie, steht in der Dokumentation von oauth2-proxy. Der Mapper selbst
darf nur über den Proxy erreichbar sein. Andere Programme, die die API des Mappers aufrufen,
bleiben ebenfalls am Proxy hängen, außer du nimmst diese Pfade dort aus. Sovrel wird erst wieder
gefragt, wenn die Sitzung des Proxys endet, standardmäßig nach einer Woche: Setze `cookie_expire`
kürzer, wenn ein Pilot, der geht, den Mapper früher verlieren soll.

Einfacher ist ein Mapper, der die Anmeldung mit Sovrel oder Alliance Auth selbst unterstützt:
siehe [Für Alliance Auth gebaute Apps](#apps-built-for-alliance-auth).

## Für Alliance Auth gebaute Apps

Userinfo enthält die Claims, die Apps im Mapper-Stil lesen, die für Alliance Auth geschrieben
wurden: `character_id` und `character_name` für den Main (mit `profile`), eine flache Liste
`characters` mit `character_id`, `character_name`, `is_main`, `corporation_id`,
`corporation_name`, `alliance_id` und `alliance_name` (mit `characters`), und `app_access`.
Lass den Issuer einer solchen App auf Sovrel zeigen und ihren Berechtigungs-Claim auf
`app_access`.
