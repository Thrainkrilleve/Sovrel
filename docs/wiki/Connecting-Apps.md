<!-- SPDX-FileCopyrightText: 2026 Thrainkrilleve -->
<!-- SPDX-License-Identifier: AGPL-3.0-only -->

# Connecting apps

How to make another app (a wiki, a forum, a mapper, a bot) sign pilots in with Sovrel, read
what they share, and borrow EVE access for them. Sovrel is an OpenID Connect provider, so any
OIDC library works. An admin registers the app; registering is covered in
[Operations → OIDC clients](Access-Control.md#oidc-clients-sign-in-with-sovrel).

In the examples, Sovrel runs at `https://auth.example.com` (its `PUBLIC_URL`) and the app at
`https://app.example.com`.

## What you get from the admin

| Setting | Value |
|---|---|
| Issuer | `https://auth.example.com` |
| Client id | `svc_…` |
| Client secret | `svs_…`, shown once. Public clients (PKCE only) have none |
| Redirect URI | Exactly what the admin registered, such as `https://app.example.com/callback`. `https` only, except `http://localhost` and `http://127.0.0.1` for development |
| Scopes | What the client may ask for. `openid` is always allowed |

Everything else comes from discovery:

```sh
curl -s https://auth.example.com/.well-known/openid-configuration
```

It lists the authorize, token, userinfo, JWKS, revocation and end-session addresses. Sovrel
supports the authorization code flow with PKCE (S256) only.

## Scopes and claims

| Scope | What the app gets |
|---|---|
| `openid` | `sub`: the Sovrel account id (a UUID), never a character id |
| `profile` | `name` (the main character), `preferred_username`, the main's character, corporation and alliance ids and names, and `character_id` / `character_name` |
| `groups` | `groups` (group slugs) and `state` (the State's slug) |
| `eve` | one `eve` object with the main's character, corporation and alliance |
| `characters` | every character on the account, alts included, from userinfo and the read API |
| `offline_access` | a refresh token, if the admin turned refresh tokens on |

Userinfo also carries `app_access: true`. Sovrel only answers while the app's access rules let
the pilot in, so an app that wants a "may use this app" claim can point at it.

## Sign a pilot in

### 1. Send the pilot to Sovrel

Make a PKCE verifier and challenge, a `state` and a `nonce`, keep them in the pilot's session,
and redirect the browser to the authorize address. In Python:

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

Use the system browser, not an embedded web view. The pilot signs in with EVE if they need to,
and comes straight back to your app. Sovrel shows a screen only when the pilot turned your app off
earlier, or when you send `prompt=consent`.

`prompt=login` or `max_age` makes the pilot sign in with EVE again. `prompt=none` never shows
a screen, and answers `login_required` or `consent_required` instead.

### 2. Exchange the code

Sovrel redirects to `https://app.example.com/callback?code=…&state=…`. Check `state`, then
swap the code within 60 seconds. A code works once.

The examples read the client id and secret from `$CLIENT_ID` and `$CLIENT_SECRET`; keep the
secret out of your code and your shell history.

```sh
curl -s https://auth.example.com/oauth/token \
  -u "$CLIENT_ID:$CLIENT_SECRET" \
  -d grant_type=authorization_code \
  -d code="$CODE" \
  -d redirect_uri=https://app.example.com/callback \
  -d code_verifier="$VERIFIER"
```

A public client leaves out `-u` and sends `-d client_id=$CLIENT_ID` instead. A confidential
client can also send `client_id` and `client_secret` in the body. The answer:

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

`refresh_token` is there only with `offline_access` and refresh tokens turned on.

### 3. Check who it is

Either validate the ID token (ES256) against `https://auth.example.com/oauth/jwks`: `iss` is the
issuer, `aud` is your client id, `nonce` is the one you sent. Or call userinfo:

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

Map `state` and `groups` onto your app's roles on every sign-in. A pilot who loses the State
or group, or is blacklisted, can't get a new token.

### 4. Keep them signed in

Access and ID tokens last 10 minutes. With a refresh token:

```sh
curl -s https://auth.example.com/oauth/token \
  -u "$CLIENT_ID:$CLIENT_SECRET" \
  -d grant_type=refresh_token \
  -d refresh_token="$REFRESH_TOKEN"
```

Each refresh returns a new refresh token; store it and drop the old one. Refresh tokens last
30 days. Presenting a used one again revokes the whole sign-in, except for one retry within
30 seconds.

### 5. Sign out

To end the pilot's Sovrel session too, send the browser to the end-session address:

```text
https://auth.example.com/oauth/end_session?id_token_hint=<id token>&post_logout_redirect_uri=https://app.example.com/callback&state=<state>
```

The pilot confirms, then returns to `post_logout_redirect_uri`, which must be one of the
client's registered redirect URIs. To drop only your app's tokens:

```sh
curl -s https://auth.example.com/oauth/revoke \
  -u "$CLIENT_ID:$CLIENT_SECRET" \
  -d token="$REFRESH_TOKEN" \
  -d token_type_hint=refresh_token
```

## Read what the pilot shares

The read API takes the same access token. Send it in the `Authorization` header; a token in
the query string is refused.

| Route | Scope | Returns |
|---|---|---|
| `GET /ext/v1/me` | `openid` | `account_id`, the granted `scopes`, the main (with `profile` or `eve`), `state` and `groups` (with `groups`) |
| `GET /ext/v1/me/groups` | `groups` | `state` (`{slug, name}` or `null`) and `groups` (`[{slug, name}]`) |
| `GET /ext/v1/me/characters` | `characters` | Every character on the account, main first |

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

`corporation` and `alliance` are `null` when Sovrel doesn't know them. Errors look like
`{"error": "...", "error_description": "..."}`:

| Status | `error` | When |
|---|---|---|
| 400 | `invalid_request` | The token was in the query string |
| 401 | `invalid_token` | No token, or it's unknown, expired, revoked or no longer allowed |
| 403 | `insufficient_scope` | The token lacks the route's scope |
| 429 | | Too many requests |
| 503 | | Sovrel is in maintenance |

To check that a token is still good, call `/ext/v1/me`.

The same routes as an OpenAPI 3.1 file, for generating a client:
[`openapi-read-api.yaml`](../openapi-read-api.yaml).

## Get told when something changes

Instead of asking again and again, an app can have Sovrel tell it when a pilot's State or groups
change. An admin sets this up on the app's card (**Live updates** on Admin → OIDC Clients): the
address to post to, which has to be a public `https` one, and a signing secret, shown once. The app
needs the `groups` scope. Updates cover every pilot who signs in to the app with it, and nobody is
asked again.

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

| `type` | Sent when |
|---|---|
| `account.state_changed` | The pilot's State changed, or whether they may use the app |
| `account.groups_changed` | The pilot's groups changed |
| `webhook.test` | An admin pressed **Send a test**. `data` is empty |

- `data` is the pilot as they are now, not only what changed. `sub` is the id from sign-in, `state`
  and `groups` are slugs. The first time Sovrel tells the app about a pilot, it sends both events.
- **When `app_access` is `false`, sign the pilot out.** They turned the app off, lost the State or group
  that let them in, or were deleted. `state` is then `null` and `groups` is empty.
- Changes arrive within about a minute. Answer with any `2xx` within 10 seconds. Anything else is
  tried again after 1, 2, 4 and so on up to 60 minutes.
- An event can come twice, with the same `webhook-id`. Handling it twice does no harm.

Check the signature before you trust a post. It follows
[Standard Webhooks](https://www.standardwebhooks.com/), which has libraries for most languages. By
hand, in Python:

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

`body` is the bytes as they arrived, before any JSON parsing.

A bridge to a voice server on a private network has no public address to post to. Give it one behind
your web server, or have it read `/ext/v1/me/groups` instead.

## Borrow EVE access

A confidential app can borrow a short-lived ESI access token for one of a pilot's characters,
so it needs no EVE application of its own. The admin ticks the categories the app may borrow
on its client, the pilot must have signed in to the app, and the character must share the
category on **Characters & Tokens**. Call it from your server, never from a browser:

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

Then call ESI with it, and keep it until `expires_in` runs out:

```sh
curl -s https://esi.evetech.net/characters/2112345678/location \
  -H "Authorization: Bearer $ESI_TOKEN" \
  -H "X-Compatibility-Date: 2025-08-26"
```

You never get a refresh token, and the token covers only the lent scopes. Every reason a loan
can be refused for a character (unknown, turned off, not allowed, nothing to lend) answers the
same `404 no_token`, so an app can't probe which characters exist. Other answers: `401
invalid_client` (wrong id or secret), `403 unauthorized_client` (the app is public, disabled or
borrows nothing), `429` and `503 temporarily_unavailable` (EVE SSO is down; try again). The
pilot sees every loan on **Connected Services**.

## Let admins add your app in one step

Serve a manifest at `https://app.example.com/.well-known/sovrel-app.json`, and an admin only
types your app's address on **Admin → OIDC Clients → Add an app**:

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

`url` is where members open the app from Sovrel's **Apps** menu. `setup_uri` is optional: with
it, the admin gets a **Finish setup** button that opens
`https://app.example.com/sovrel/setup?issuer=https://auth.example.com&code=svsu_…`. Check
that `issuer` is a Sovrel you expect, then claim the credentials (the code works once, for 15
minutes):

```sh
curl -s https://auth.example.com/ext/v1/app-setup \
  -H "Content-Type: application/json" \
  -d '{"code": "svsu_…"}'
```

```json
{ "client_id": "svc_…", "client_secret": "svs_…", "issuer": "https://auth.example.com" }
```

Store both, and read everything else from discovery.

## Set up common tools

For each: an admin adds the app by hand on **Admin → OIDC Clients**
([steps](Access-Control.md#oidc-clients-sign-in-with-sovrel)) as a **confidential** client with
the scopes `openid`, `profile` and `groups`, and picks who may sign in.

**Sovrel has no email addresses,** and sends none. A tool that needs one has to ask the pilot or
use another claim. Use `sub`: it never changes, while `name` changes with the main character.

| Tool | Works with Sovrel |
|---|---|
| [Discourse](#discourse) | Yes |
| [Wiki.js 3](#wikijs) | Yes, with `sub` in place of the email address |
| Wiki.js 2 | No: its OpenID Connect sign-in doesn't use PKCE, which Sovrel requires |
| [BookStack](#bookstack) | No: it only accepts RS256 signatures and needs an email address |
| [Wanderer and Pathfinder](#wanderer-and-pathfinder) | Not as a sign-in. Sovrel can guard the door in front of them |

These settings come from each tool's documentation and source code in December 2026. Try them
with one account before you announce them.

### Discourse

Redirect URI: `https://forum.example.com/auth/oidc/callback`. In Discourse, open the settings
and search for `openid_connect`:

| Setting | Value |
|---|---|
| `openid_connect_enabled` | on |
| `openid_connect_discovery_document` | `https://auth.example.com/.well-known/openid-configuration` |
| `openid_connect_client_id`, `openid_connect_client_secret` | from Sovrel |
| `openid_connect_authorize_scope` | `openid profile groups` |
| `openid_connect_use_pkce` | on. It is off by default, and Sovrel refuses the sign-in without it |
| `openid_connect_groups_claim` | `groups` |

Discourse asks each pilot for an email address the first time. To fill a Discourse group from a
Sovrel group, pick it in the Discourse group's membership settings, after someone in it has
signed in once.

### Wiki.js

Wiki.js 3 only. Add the **OIDC / OpenID Connect** strategy. It shows its callback URL, like
`https://wiki.example.com/_api/auth/<id>/callback`: that is the redirect URI.

| Setting | Value |
|---|---|
| Client ID, Client Secret | from Sovrel |
| Issuer | `https://auth.example.com` |
| Use Discovery | on |
| Scopes | `openid profile groups`. The default asks for `email`, which Sovrel refuses |
| Email Claim | `sub` |
| Require Verified Email | off |
| Registration | on, or only pilots who already have an account get in |
| Map Groups | on, to use Sovrel's groups |
| Unassign from groups no longer present in claim | on, so a pilot who loses a group loses it here too |

Make the groups in Wiki.js first, named like the group slugs in Sovrel. The wiki can't send mail
to these accounts, because their "address" is an account id. Don't allow only certain email
addresses on this strategy.

### BookStack

BookStack can't sign in with Sovrel today. It refuses any ID token not signed with RS256, and
Sovrel signs with ES256. It also refuses accounts without an email address.

### Wanderer and Pathfinder

Both sign pilots in with EVE directly and have no OpenID Connect setting, so each keeps its own
EVE application and its own access lists. What you can do is put
[oauth2-proxy](https://oauth2-proxy.github.io/oauth2-proxy/) in front, so only pilots Sovrel lets
in reach the mapper at all. They then sign in to the mapper with EVE as before.

Redirect URI: `https://map.example.com/oauth2/callback`. In `oauth2-proxy.cfg`, with the mapper
on port 8000 of the same machine:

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

Also set `cookie_secret`; oauth2-proxy's documentation shows how to make one. The mapper itself
must not be reachable except through the proxy. If other programs call the mapper's API, they
stop at the proxy too, unless you exempt those paths there. Sovrel is asked again only when the
proxy's session ends, a week by default: set `cookie_expire` shorter if a pilot who leaves should
lose the mapper sooner.

A mapper that supports Sign in with Sovrel or Alliance Auth itself is simpler: see
[Apps built for Alliance Auth](#apps-built-for-alliance-auth).

## Apps built for Alliance Auth

Userinfo carries the claims mapper-style apps written for Alliance Auth read:
`character_id` and `character_name` for the main (with `profile`), a flat `characters` list
with `character_id`, `character_name`, `is_main`, `corporation_id`, `corporation_name`,
`alliance_id` and `alliance_name` (with `characters`), and `app_access`. Point such an app's
issuer at Sovrel and its permission claim at `app_access`.
