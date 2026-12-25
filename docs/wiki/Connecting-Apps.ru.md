<!-- SPDX-FileCopyrightText: 2026 Thrainkrilleve -->
<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<!-- Перевод Connecting-Apps.md (черновик, ещё не проверен носителем языка). При изменении Connecting-Apps.md обнови и эту страницу. -->

# Подключение приложений

Как сделать так, чтобы другое приложение (вики, форум, маппер, бот) пускало пилотов через Sovrel, читало
то, чем они делятся, и брало для них взаймы доступ к EVE. Sovrel — провайдер OpenID Connect, так что подойдёт любая
библиотека OIDC. Приложение регистрирует админ; регистрация описана в
[Эксплуатация → OIDC-клиенты](Access-Control.md#oidc-clients-sign-in-with-sovrel).

В примерах Sovrel работает по адресу `https://auth.example.com` (его `PUBLIC_URL`), а приложение — по
`https://app.example.com`.

## Что ты получаешь от админа

| Параметр | Значение |
|---|---|
| Issuer | `https://auth.example.com` |
| Client id | `svc_…` |
| Client secret | `svs_…`, показывается один раз. У публичных клиентов (только PKCE) его нет |
| Redirect URI | Ровно то, что зарегистрировал админ, например `https://app.example.com/callback`. Только `https`, кроме `http://localhost` и `http://127.0.0.1` для разработки |
| Scopes | Что клиент может запрашивать. `openid` разрешён всегда |

Всё остальное берётся из discovery:

```sh
curl -s https://auth.example.com/.well-known/openid-configuration
```

Там перечислены адреса authorize, token, userinfo, JWKS, revocation и end-session. Sovrel
поддерживает только authorization code flow с PKCE (S256).

## Скоупы и claims

| Скоуп | Что получает приложение |
|---|---|
| `openid` | `sub`: ID аккаунта Sovrel (UUID), никогда не ID персонажа |
| `profile` | `name` (основной персонаж), `preferred_username`, ID и названия персонажа, корпорации и альянса мейна, а также `character_id` / `character_name` |
| `groups` | `groups` (slug-и групп) и `state` (slug State) |
| `eve` | один объект `eve` с персонажем, корпорацией и альянсом мейна |
| `characters` | все персонажи аккаунта, включая твинков, из userinfo и API чтения |
| `offline_access` | refresh-токен, если админ включил refresh-токены |

Userinfo также содержит `app_access: true`. Sovrel отвечает, только пока правила доступа приложения пускают
пилота, так что приложение, которому нужен claim «может пользоваться этим приложением», может опираться на него.

## Вход пилота

### 1. Отправь пилота в Sovrel

Создай PKCE verifier и challenge, `state` и `nonce`, сохрани их в сессии пилота
и перенаправь браузер на адрес authorize. На Python:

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

Используй системный браузер, а не встроенный web view. Пилот при необходимости входит через EVE
и сразу возвращается в твоё приложение. Sovrel показывает экран, только если пилот выключил
твоё приложение или ты отправляешь `prompt=consent`.

`prompt=login` или `max_age` заставляет пилота снова войти через EVE. `prompt=none` никогда не показывает
экран и вместо этого отвечает `login_required` или `consent_required`.

### 2. Обменяй код

Sovrel перенаправляет на `https://app.example.com/callback?code=…&state=…`. Проверь `state`, затем
обменяй код в течение 60 секунд. Код работает один раз.

Примеры читают client id и secret из `$CLIENT_ID` и `$CLIENT_SECRET`; не держи
секрет в коде и в истории оболочки.

```sh
curl -s https://auth.example.com/oauth/token \
  -u "$CLIENT_ID:$CLIENT_SECRET" \
  -d grant_type=authorization_code \
  -d code="$CODE" \
  -d redirect_uri=https://app.example.com/callback \
  -d code_verifier="$VERIFIER"
```

Публичный клиент не передаёт `-u`, а вместо этого отправляет `-d client_id=$CLIENT_ID`. Конфиденциальный
клиент может также отправить `client_id` и `client_secret` в теле запроса. Ответ:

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

`refresh_token` есть только с `offline_access` и включёнными refresh-токенами.

### 3. Проверь, кто это

Либо проверь ID-токен (ES256) по `https://auth.example.com/oauth/jwks`: `iss` — это
issuer, `aud` — твой client id, `nonce` — тот, что ты отправил. Либо вызови userinfo:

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

При каждом входе сопоставляй `state` и `groups` с ролями своего приложения. Пилот, потерявший State
или группу или попавший в чёрный список, не может получить новый токен.

### 4. Поддерживай вход

Access- и ID-токены живут 10 минут. С refresh-токеном:

```sh
curl -s https://auth.example.com/oauth/token \
  -u "$CLIENT_ID:$CLIENT_SECRET" \
  -d grant_type=refresh_token \
  -d refresh_token="$REFRESH_TOKEN"
```

Каждое обновление возвращает новый refresh-токен; сохрани его, а старый выброси. Refresh-токены живут
30 дней. Повторное предъявление уже использованного отзывает весь вход, кроме одного повтора в течение
30 секунд.

### 5. Выход

Чтобы завершить и сессию пилота в Sovrel, отправь браузер на адрес end-session:

```text
https://auth.example.com/oauth/end_session?id_token_hint=<id token>&post_logout_redirect_uri=https://app.example.com/callback&state=<state>
```

Пилот подтверждает и возвращается на `post_logout_redirect_uri`, который должен быть одним из
зарегистрированных redirect URI клиента. Чтобы сбросить только токены своего приложения:

```sh
curl -s https://auth.example.com/oauth/revoke \
  -u "$CLIENT_ID:$CLIENT_SECRET" \
  -d token="$REFRESH_TOKEN" \
  -d token_type_hint=refresh_token
```

## Читай то, чем делится пилот

API чтения принимает тот же access-токен. Передавай его в заголовке `Authorization`; токен в
строке запроса отклоняется.

| Маршрут | Скоуп | Возвращает |
|---|---|---|
| `GET /ext/v1/me` | `openid` | `account_id`, выданные `scopes`, мейна (с `profile` или `eve`), `state` и `groups` (с `groups`) |
| `GET /ext/v1/me/groups` | `groups` | `state` (`{slug, name}` или `null`) и `groups` (`[{slug, name}]`) |
| `GET /ext/v1/me/characters` | `characters` | Все персонажи аккаунта, мейн первым |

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

`corporation` и `alliance` равны `null`, когда Sovrel их не знает. Ошибки выглядят так:
`{"error": "...", "error_description": "..."}`:

| Статус | `error` | Когда |
|---|---|---|
| 400 | `invalid_request` | Токен был в строке запроса |
| 401 | `invalid_token` | Токена нет, или он неизвестен, истёк, отозван или больше не разрешён |
| 403 | `insufficient_scope` | У токена нет скоупа этого маршрута |
| 429 | | Слишком много запросов |
| 503 | | Sovrel на обслуживании |

Чтобы проверить, что токен ещё действителен, вызови `/ext/v1/me`.

Те же маршруты в файле OpenAPI 3.1, чтобы сгенерировать клиент:
[`openapi-read-api.yaml`](../openapi-read-api.yaml).

## Узнавай об изменениях сразу

Вместо постоянных запросов приложение может получать от Sovrel сообщение, когда меняются State или
группы пилота. Админ настраивает это на карточке приложения (**Live updates** в Admin → OIDC Clients):
адрес для отправки, обязательно публичный `https`, и секрет подписи, который показывается один раз.
Приложению нужен скоуп `groups`. Обновления охватывают всех пилотов, которые входят в приложение с
этим скоупом, и никого не спрашивают снова.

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

| `type` | Когда отправляется |
|---|---|
| `account.state_changed` | изменился State пилота или его право пользоваться приложением |
| `account.groups_changed` | изменились группы пилота |
| `webhook.test` | админ нажал **Send a test**. `data` пуст |

- `data` — это пилот в его нынешнем виде, а не только изменение. `sub` — id из входа, `state` и
  `groups` — slug-и. Когда Sovrel впервые сообщает приложению о пилоте, приходят оба события.
- **Если `app_access` равно `false`, заверши сеанс пилота.** Он выключил приложение, потерял State или
  группу, дававшие доступ, или был удалён. Тогда `state` равен `null`, а `groups` пуст.
- Изменения приходят примерно в течение минуты. Ответь любым `2xx` за 10 секунд. При другом ответе
  отправка повторится через 1, 2, 4 и так далее до 60 минут.
- Событие может прийти дважды с тем же `webhook-id`. Повторная обработка ничему не навредит.

Проверяй подпись, прежде чем доверять сообщению. Она соответствует
[Standard Webhooks](https://www.standardwebhooks.com/), для которого есть библиотеки на большинстве
языков. Вручную, на Python:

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

`body` — байты в том виде, в каком они пришли, до разбора JSON.

У моста к голосовому серверу в частной сети нет публичного адреса. Дай ему адрес за своим
веб-сервером или пусть он читает `/ext/v1/me/groups`.

## Взять доступ к EVE взаймы

Конфиденциальное приложение может взять взаймы короткоживущий access-токен ESI для одного из персонажей пилота,
и тогда ему не нужно собственное приложение EVE. Админ отмечает у клиента категории, которые приложение может брать
взаймы, пилот должен был войти в приложение, а персонаж должен делиться этой
категорией на странице **Персонажи и токены**. Вызывай это со своего сервера, никогда из браузера:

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

Затем обращайся с ним к ESI и храни его, пока не истечёт `expires_in`:

```sh
curl -s https://esi.evetech.net/characters/2112345678/location \
  -H "Authorization: Bearer $ESI_TOKEN" \
  -H "X-Compatibility-Date: 2025-08-26"
```

Refresh-токен ты никогда не получаешь, а токен покрывает только одолженные скоупы. Любая причина, по которой
для персонажа могут отказать (неизвестен, выключено, не разрешено, нечего одолжить), даёт один и тот же
ответ `404 no_token`, так что приложение не может выяснить, какие персонажи существуют. Другие ответы: `401
invalid_client` (неверный id или secret), `403 unauthorized_client` (приложение публичное, отключено или
ничего не берёт взаймы), `429` и `503 temporarily_unavailable` (EVE SSO недоступен; попробуй ещё раз).
Пилот видит каждую выдачу на странице **Подключённые сервисы**.

## Пусть админы добавляют твоё приложение за один шаг

Отдавай манифест по адресу `https://app.example.com/.well-known/sovrel-app.json`, и админу останется только
ввести адрес приложения на странице **Администрирование → OIDC-клиенты → Add an app**:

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

`url` — это адрес, по которому участники открывают приложение из меню **Приложения** в Sovrel. `setup_uri` необязателен: с
ним админ получает кнопку **Finish setup**, которая открывает
`https://app.example.com/sovrel/setup?issuer=https://auth.example.com&code=svsu_…`. Проверь,
что `issuer` — ожидаемый тобой Sovrel, затем забери учётные данные (код работает один раз, 15
минут):

```sh
curl -s https://auth.example.com/ext/v1/app-setup \
  -H "Content-Type: application/json" \
  -d '{"code": "svsu_…"}'
```

```json
{ "client_id": "svc_…", "client_secret": "svs_…", "issuer": "https://auth.example.com" }
```

Сохрани оба значения, а всё остальное читай из discovery.

## Настройка популярных инструментов

Для каждого: админ вручную добавляет приложение в **Администрирование → Клиенты OIDC**
([шаги](Access-Control.md#oidc-clients-sign-in-with-sovrel)) как **конфиденциальный** клиент со скоупами `openid`, `profile` и
`groups` и выбирает, кому можно входить.

**У Sovrel нет адресов электронной почты,** и он их не передаёт. Инструмент, которому нужен
адрес, должен спросить пилота или взять другой claim. Бери `sub`: он никогда не меняется, а
`name` меняется вместе с мейном.

| Инструмент | Работает с Sovrel |
|---|---|
| Discourse | Да |
| Wiki.js 3 | Да, с `sub` вместо адреса почты |
| Wiki.js 2 | Нет: его вход через OpenID Connect не использует PKCE, а Sovrel его требует |
| BookStack | Нет: он принимает только подписи RS256 и требует адрес почты |
| Wanderer и Pathfinder | Не как вход. Но Sovrel может охранять дверь перед ними |

Настройки взяты из документации и исходного кода инструментов за декабрь 2026 года. Проверь их на
одном аккаунте, прежде чем объявлять всем.

### Discourse

Redirect URI: `https://forum.example.com/auth/oidc/callback`. В настройках Discourse найди
`openid_connect`:

| Настройка | Значение |
|---|---|
| `openid_connect_enabled` | вкл. |
| `openid_connect_discovery_document` | `https://auth.example.com/.well-known/openid-configuration` |
| `openid_connect_client_id`, `openid_connect_client_secret` | из Sovrel |
| `openid_connect_authorize_scope` | `openid profile groups` |
| `openid_connect_use_pkce` | вкл. По умолчанию выключено, а без PKCE Sovrel отклонит вход |
| `openid_connect_groups_claim` | `groups` |

При первом входе Discourse спросит у пилота адрес почты. Чтобы наполнять группу Discourse из
группы Sovrel, выбери её в настройках членства группы Discourse, когда кто-нибудь из неё уже
один раз вошёл.

### Wiki.js

Только Wiki.js 3. Добавь стратегию **OIDC / OpenID Connect**. Она показывает свой callback URL
вида `https://wiki.example.com/_api/auth/<id>/callback`: это и есть redirect URI.

| Настройка | Значение |
|---|---|
| Client ID, Client Secret | из Sovrel |
| Issuer | `https://auth.example.com` |
| Use Discovery | вкл. |
| Scopes | `openid profile groups`. По умолчанию запрашивается `email`, который Sovrel отклоняет |
| Email Claim | `sub` |
| Require Verified Email | выкл. |
| Registration | вкл., иначе войдут только пилоты, у которых уже есть аккаунт |
| Map Groups | вкл., чтобы использовать группы Sovrel |
| Unassign from groups no longer present in claim | вкл., чтобы пилот, потерявший группу, терял её и здесь |

Сначала создай группы в Wiki.js с именами как у слагов групп в Sovrel. Вики не сможет слать письма
этим аккаунтам: их «адрес» — это id аккаунта. Не ограничивай эту стратегию определёнными адресами
почты.

### BookStack

Сейчас BookStack не может входить через Sovrel. Он отклоняет любой ID-токен, подписанный не RS256,
а Sovrel подписывает ES256. Аккаунты без адреса почты он тоже отклоняет.

### Wanderer и Pathfinder

Оба входят напрямую через EVE и не имеют настройки OpenID Connect, поэтому у каждого остаётся своё
приложение EVE и свои списки доступа. Зато можно поставить перед ними
[oauth2-proxy](https://oauth2-proxy.github.io/oauth2-proxy/), и до маппера дойдут только пилоты,
которых пускает Sovrel. В сам маппер они входят через EVE, как раньше.

Redirect URI: `https://map.example.com/oauth2/callback`. В `oauth2-proxy.cfg`, если маппер на порту
8000 той же машины:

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

Задай ещё `cookie_secret`: как его создать, написано в документации oauth2-proxy. Сам маппер должен
быть доступен только через прокси. Другие программы, которые обращаются к API маппера, тоже
остановятся на прокси, если не исключить эти пути. Sovrel спрашивают снова, только когда
заканчивается сессия прокси, по умолчанию через неделю: уменьши `cookie_expire`, если ушедший
пилот должен терять маппер раньше.

Проще с маппером, который сам поддерживает вход через Sovrel или Alliance Auth: см.
[Приложения, написанные для Alliance Auth](#apps-built-for-alliance-auth).

## Приложения, написанные для Alliance Auth

Userinfo содержит claims, которые читают приложения в стиле мапперов, написанные для Alliance Auth:
`character_id` и `character_name` для мейна (с `profile`), плоский список `characters`
с `character_id`, `character_name`, `is_main`, `corporation_id`, `corporation_name`,
`alliance_id` и `alliance_name` (с `characters`), а также `app_access`. Укажи issuer такого приложения
на Sovrel, а его claim разрешения — на `app_access`.
