<!-- Перевод Installation.md. Черновик, носитель языка не вычитывал. При изменениях Installation.md обнови и этот файл. -->

# Установка

Запустить Sovrel можно тремя способами. Каждый раз это один и тот же Sovrel, с PostgreSQL 18,
ежедневными зашифрованными резервными копиями и, если нужно, HTTPS через Caddy или Cloudflare Tunnel.

| | Выбирай, если | Руководство |
|---|---|---|
| **Docker** | У тебя есть Docker или ты не уверен. Это вариант по умолчанию, и он лучше всего проверен. | Эта страница |
| **Linux без Docker** (предварительная версия) | У тебя сервер на Debian или Ubuntu, и Docker на нём не нужен, например небольшой VPS. | [Linux без Docker](Linux.md) |
| **Windows без Docker** (предварительная версия) | Твой сервер работает на Windows Server 2022 или 2025, и Docker на нём не нужен. | [Windows без Docker](Windows.md) |

*Предварительная версия* значит, что этот способ появился в v0.7.0 и им пользовались меньше, чем
Docker. Программы для Windows пока не имеют цифровой подписи. Какие системы мы проверили, указано в
[требованиях](Requirements.md#what-we-have-tested).

**Дальше эта страница — про Docker.** Установщик пишет оба файла, которые нужны Compose, так что
ничего не нужно клонировать и вручную создавать ключи. Заложи около 20 минут и сначала проверь
[требования](Requirements.md): Docker с Compose 2.24 или новее.

1. [Зарегистрируй приложение EVE](#1-register-an-eve-application)
2. [Запусти установщик](#2-run-the-installer)
3. [Первый запуск](#3-first-start)
4. [Спрячь за HTTPS](#4-put-it-behind-https)
5. [Стань суперадмином по ссылке настройки](#5-become-superadmin-with-the-setup-link)
6. [Финальные проверки](#6-final-checks)

Перед началом реши, как пилоты будут попадать в Sovrel. EVE возвращает их на `PUBLIC_URL`,
поэтому вход через EVE работает только тогда, когда этот адрес ведёт на сервер.

| Путь | Что нужно | `PUBLIC_URL` |
|---|---|---|
| Попробовать на своём ПК | Ничего | `http://localhost:8080` |
| [Cloudflare Tunnel](#option-a-cloudflare-tunnel-no-open-ports) | Домен в Cloudflare. Без открытых портов. | `https://auth.example.com` |
| [Встроенный Caddy](#option-b-caddy-built-in-automatic-certificates) | Порты 80 и 443 и DNS, указывающий сюда | `https://auth.example.com` |
| [Твой собственный прокси](#option-c-a-reverse-proxy-you-already-run) | Этот прокси, пересылающий на `127.0.0.1:8080` | `https://auth.example.com` |

## 1. Зарегистрируй приложение EVE

1. Зайди на <https://developers.eveonline.com>, войди, открой **Applications** и выбери **Create new application**.
2. **Connection type:** *Authentication & API Access*.
3. **Permissions (scopes):** добавь все скоупы, которые Sovrel может запросить. Вход запрашивает identity и
   роли в корпорации; остальными категориями пилоты делятся позже, и EVE отклоняет любой запрос, который
   приложение не разрешает. Категории, которые ты выключишь на странице **Администрирование → Организация → What Sovrel
   asks pilots for**, никогда не запрашиваются. Полный список (на той странице видно точный используемый набор):

    ```text
    publicData esi-characters.read_corporation_roles.v1 esi-skills.read_skills.v1 esi-skills.read_skillqueue.v1 esi-clones.read_clones.v1 esi-clones.read_implants.v1 esi-universe.read_structures.v1 esi-location.read_location.v1 esi-location.read_ship_type.v1 esi-location.read_online.v1 esi-characters.read_contacts.v1 esi-characters.read_standings.v1 esi-killmails.read_killmails.v1 esi-corporations.read_contacts.v1 esi-alliances.read_contacts.v1 esi-wallet.read_character_wallet.v1 esi-assets.read_assets.v1 esi-contracts.read_character_contracts.v1 esi-search.search_structures.v1 esi-mail.read_mail.v1 esi-markets.read_character_orders.v1 esi-characters.read_notifications.v1 esi-fleets.read_fleet.v1 esi-fittings.read_fittings.v1 esi-fittings.write_fittings.v1
    ```

    Также добавь `esi-wallet.read_corporation_wallets.v1`, если лидеры будут подключать кошельки корпораций
    (Управление → Кошельки корпорации), и `esi-corporations.read_structures.v1`, если они будут подключать
    структуры (Операции → Структуры). Их запрашивают только эти входы для подключения.

    Добавить скоупы можно и позже; пилоты получат новые при следующем входе.

4. **Callback URL:** твой публичный адрес плюс `/sso/callback`. Он должен в точности совпадать с `PUBLIC_URL`,
   включая `https://` и без слеша в конце:
    - Рабочая установка: `https://auth.example.com/sso/callback`
    - Локальное тестирование: `http://localhost:8080/sso/callback`
5. Сохрани. Скопируй **Client ID** и **Secret Key**.

**Secret Key** — это **секрет**. Храни его в менеджере паролей. Если он утечёт, сгенерируй новый на той же
странице и обнови `EVE_CLIENT_SECRET`.

## 2. Запусти установщик

Создай пустую папку для Sovrel и запусти в ней установщик. Это одна строка, одинаковая в bash
и PowerShell:

```bash
mkdir sovrel && cd sovrel
docker run --rm -it --pull always -p 127.0.0.1:9000:9000 -v "${PWD}:/work" -v /var/run/docker.sock:/var/run/docker.sock ghcr.io/thrainkrilleve/sovrel-installer:latest
```

В Linux добавь `sudo` в начало, если твоя учётная запись не в группе `docker`.

Откроется меню в терминале (стрелки и Enter). Выбери, что удобнее:

- **Использовать страницу в браузере.** Установщик напечатает ссылку. Открой её в браузере на
  этом компьютере, в Windows или на рабочем столе Linux. На сервере без экрана сначала выполни
  на своём ПК `ssh -L 9000:localhost:9000 ты@сервер`, затем открой ссылку там. Страница
  работает только с этого компьютера и только по этой ссылке. Если порт 9000 уже чем-то занят,
  измени первое число в `-p 127.0.0.1:9000:9000` (например, `9009:9000`); напечатанная ссылка
  подстроится.
- **Установить Sovrel в эту папку** прямо в терминале.

В обоих случаях он спросит:

- **Client ID** и **Secret Key** приложения EVE (шаг 1),
- адрес, который используют пилоты (`PUBLIC_URL`),
- как обеспечивается HTTPS: Cloudflare Tunnel, встроенный Caddy, свой прокси или ничего для
  теста на своём ПК,
- для туннеля — токен коннектора, если он уже есть (оставь пустым, чтобы создать туннель из
  Sovrel позже),
- по желанию — кто управляет сайтом и как пилоты могут связаться с ними по поводу своих данных,
  для политики конфиденциальности (`SITE_OPERATOR`, `SITE_CONTACT`; можно добавить в `.env` позже).

Он записывает в папку три вещи: `docker-compose.yml`, `.env` и пустую `backups/`. В `.env`
попадают случайные пароли базы данных, ключ хранилища, открытая половина нового ключа
резервных копий и одноразовый токен настройки. С Caddy он также задаёт
`COMPOSE_PROFILES=caddy`. С туннелем — `TRUST_CLOUDFLARE_IPS=true`. Файлы принадлежат тебе, а
не root, и `.env` можешь читать только ты.

Затем он **один раз** показывает два секрета:

- **секретный ключ резервных копий** (`AGE-SECRET-KEY-PQ-1…`) — единственное, что может
  расшифровать твои копии. Он не записывается ни в один файл.
- **ключ хранилища** (`VAULT_MASTER_KEYS`, также в `.env`). Если он потерян, каждому пилоту
  придётся войти заново.

Сохрани оба в менеджере паролей, не на самом сервере, и подтверди. Это разные ключи, и для
восстановления нужны оба ([Backups](Backups.md)).

**Вторая, тестовая установка на том же компьютере** («Тестовая установка рядом с другой» на
странице или `-e INSTALL_NAME=test` с `init`) получает свои контейнеры,
базу данных, порт и диапазон сети и не затрагивает первую. Используй для неё отдельную папку.
Установщик сам выбирает свободный порт от 8091, если ты его не указал (`-e INSTALL_PORT=8093`),
отказывается от порта, который уже занят другим контейнером, и переводит адрес
`http://localhost` на этот порт. Если на этом Docker уже работает другая установка, установка
без имени отклоняется, а меню в терминале спрашивает имя и порт.

**Без меню и страницы** тот же образ принимает команды. С ответами через `-e` он работает без
вопросов:

| Команда | Что делает |
|---|---|
| `init` | Новая установка в этой папке (спрашивает или читает `-e EVE_CLIENT_ID=… -e EVE_CLIENT_SECRET=… -e PUBLIC_URL=… -e HTTPS=…`) |
| `start` | Загружает образы, запускает Sovrel и ждёт, пока он станет здоровым |
| `status` | Что запущено и последняя резервная копия |
| `update [--check] [--yes]` | Обновление до версии этого установщика ([Upgrading](Upgrading.md)) |
| `backup` | Резервная копия сейчас, с копией на внешнем хранилище |
| `backup-key` | Пара ключей резервных копий для установки без неё. Нужен `-it`: секретный ключ показывается один раз и только в терминале |
| `restore [<name>] [--yes]` | Без имени: резервные копии в папке копий. С именем: сначала сохраняет базу как есть, затем заменяет её этой копией ([Резервные копии](Backups.md#restore)) |
| `logs [--tail N]` | Журнал Sovrel |
| `ui` | Страница в браузере |
| `menu` | Меню |

Например: `docker run --rm -v "${PWD}:/work" -v /var/run/docker.sock:/var/run/docker.sock ghcr.io/thrainkrilleve/sovrel-installer:latest status`.

`.env` — место для любых последующих изменений. [Configuration](Configuration.md) объясняет
каждую настройку.

## 3. Первый запуск

Когда установка записана, установщик предлагает запустить Sovrel (**Запустить Sovrel** на
странице или вопрос в меню). Он загружает подписанные образы, запускает их и ждёт, пока каждый
сервис станет здоровым. Вручную это так:

```bash
docker compose up -d
docker compose logs -f sovrel
```

Служба `migrate` создаёт таблицы от имени владельца схемы и завершается; затем запускается Sovrel. Здоровый первый
запуск пишет по порядку:

```text
EVE SSO configured client_id=…
PostgreSQL connected; the schema is current migration=…
No superadmin yet. Open this setup link and sign in with EVE to become superadmin: …
Sovrel core-api listening bind=0.0.0.0:8080 public_url=https://auth.example.com
New CCP SDE release detected; importing …
SDE import committed release=… types=… systems=…
```

Импорт статических данных занимает 10–60 секунд. Пока он не закончится, предметы и системы
показываются числами. Sovrel теперь работает на `http://localhost:8080`, только на самом сервере.
Сервис резервного копирования сразу делает первую копию. `docker compose ps` показывает его как
`healthy`, когда он запущен.

Если вместо этого он останавливается с ошибкой, установщик показывает её. Найди её в
[Troubleshooting](Troubleshooting.md#server-wont-start). Чаще всего это занятый порт: задай
`SOVREL_PORT` в `.env` и запусти снова.

## 4. Спрячь за HTTPS

Sovrel говорит по обычному HTTP, а Compose публикует его только на `127.0.0.1`. HTTPS должен
обеспечивать кто-то перед ним. Для проверки на своём ПК этот шаг пропусти.

### Вариант A: Cloudflare Tunnel (без открытых портов)

`cloudflared` работает отдельной службой Compose и знает только токен коннектора: ни ключа
хранилища, ни пароля базы, ни пути к PostgreSQL. Нужен домен, чей DNS находится в Cloudflare.
Порты на роутере открывать не нужно: коннектор сам подключается к Cloudflare.

**С токеном коннектора из панели Cloudflare** (Zero Trust → Networks → Tunnels → Create a
tunnel, Cloudflared): дай туннелю публичное имя хоста (`auth.example.com`) со службой
`http://sovrel:8080`. Токен — это длинная строка `eyJ…` в команде установки из панели, а не
идентификатор туннеля. Если ты передал его установщику, всё готово. Иначе впиши его в
`CLOUDFLARE_TUNNEL_TOKEN` в `.env` и выполни `docker compose up -d`.

**Или пусть Sovrel создаст туннель.** Sovrel умеет создать туннель, его публичное имя хоста и
DNS-запись. Пока туннеля нет, EVE не может вернуть тебя на `https://auth.example.com`, поэтому
входи на сервере через [локальную учётную запись администратора](Local-Admin.md), а не через EVE.

1. Создай API-токен Cloudflare на <https://dash.cloudflare.com/profile/api-tokens>
   (**Create Token → Create Custom Token**) с этими тремя разрешениями и ограничь
   **Zone Resources** доменом, который будет использовать Sovrel:
    - Account › **Cloudflare Tunnel** › Edit (также называется **Cloudflare One Connector: cloudflared** › Write)
    - Zone › **DNS** › Edit
    - Zone › **Zone** › Read
2. Создай локальную учётную запись администратора: `docker compose exec sovrel core-api admin init`.
3. На сервере открой `http://localhost:8080/admin-login`, войди и открой
   **Администрирование → Tunnel**. Введи имя хоста (`auth.example.com`), вставь API-токен и нажми
   **Create the tunnel**. Если у этого имени уже есть DNS-запись, Sovrel остановится и скажет об
   этом. Выбирай **Replace the record**, только если старую запись можно удалить.
4. Страница **один раз** показывает токен коннектора. Впиши его в `CLOUDFLARE_TUNNEL_TOKEN` в
   `.env` и выполни `docker compose up -d`.

Sovrel хранит API-токен зашифрованным ключом хранилища, поэтому для смены имени хоста или
удаления туннеля он больше не нужен. **Remove** удаляет туннель и его DNS-запись в Cloudflare.
Пока `PUBLIC_URL` указывает на туннель, `http://localhost:8080` продолжает работать на самом
сервере, так что сломанный туннель тебя не запрёт. Подробнее на странице [Tunnel](Tunnel.md).

### Вариант B: Caddy (встроенный, автоматические сертификаты)

Направь DNS домена на сервер и открой к нему порты 80 и 443. Если в установщике ты выбрал
`caddy`, в `.env` уже есть `COMPOSE_PROFILES=caddy`, и `docker compose up -d` запустил Caddy.
Сертификат для адреса из `PUBLIC_URL` он получит сам. Иначе задай `COMPOSE_PROFILES=caddy` в `.env` и выполни
`docker compose up -d`.

### Вариант C: обратный прокси, который у тебя уже есть

Прокси на том же сервере (nginx, твой собственный Caddy, Traefik) может перенаправлять на
`http://127.0.0.1:8080` (`SOVREL_PORT` в `.env` меняет порт). Он должен передавать
`X-Forwarded-For` и `X-Forwarded-Proto`, например в nginx:

```nginx
location / {
    proxy_pass http://127.0.0.1:8080;
    proxy_set_header Host $host;
    proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
    proxy_set_header X-Forwarded-Proto $scheme;
}
```

Соединения с опубликованным портом приходят в Sovrel со шлюза сети Docker, которому
Compose по умолчанию не доверяет, так что Sovrel игнорирует эти заголовки, пока ты его не перечислишь. Войди
и открой **Администрирование → ИТ**: там этот адрес показан как «Connecting peer». Впиши его в
`.env` и выполни `docker compose up -d`:

```ini
TRUSTED_PROXIES_EXTRA=<connecting peer>
```

Caddy (вариант B) обходится без этого шага.

**Что бы ты ни выбрал:** `PUBLIC_URL` должен быть ровно тем адресом, который набирают пилоты, а callback
приложения EVE должен быть `PUBLIC_URL/sso/callback`. Когда войдёшь (следующий
шаг), открой **Администрирование → ИТ**. Там должно быть `Detected protocol: https` и никаких предупреждений.

## 5. Стань суперадмином по ссылке настройки

Открой ссылку настройки, которую показал установщик: `PUBLIC_URL/sso/setup?token=…`. Она есть и
в `docker compose logs sovrel`, пока ею не воспользовались. Затем нажми **Sign in with EVE
Online** и войди своим основным персонажем. Эта учётная запись становится суперадмином, и
Sovrel отправляет тебя в **Security**, чтобы добавить passkey или ключ безопасности. Действия
администратора будут его спрашивать ([MFA администратора](Admin-MFA.md)).

Ссылка работает **один раз**. После этого, или пока хоть одна учётная запись — суперадмин, она
ничего не делает, и `SOVREL_SETUP_TOKEN` можно убрать из `.env`. Открывай её в том браузере, в
котором будешь входить. Она работает только через `PUBLIC_URL`, поэтому сначала закончи шаг 4.

Суперадмин обходит любую проверку прав. Другим это право выдают в
**Администрирование → Users**, и там спросят этот passkey. Без ссылки (установка, сделанная до
установщика) сначала войди через EVE, а потом выполни на сервере, с точным именем основного
персонажа:

```bash
docker compose exec sovrel core-api superadmin grant "Your Main Name"
```

## 6. Финальные проверки

- [ ] `https://auth.example.com` открывается, и **Sign in with EVE Online** работает с телефона через мобильную сеть (вне твоей сети).
- [ ] **Администрирование → ИТ** показывает Status `ok`, Database `connected`, релиз SDE, протокол `https` и никаких предупреждений.
- [ ] Привязка альта работает: **Characters & Tokens → + Link Alt Character**.
- [ ] Секретный ключ резервных копий, ключ хранилища и секрет EVE лежат в менеджере паролей.
- [ ] `docker compose ps` показывает службу `backup` как `healthy`, а в `backups/` есть файл `sovrel-….dump.age`. Внешняя копия настроена, или у тебя есть другая копия этого зашифрованного файла вне сервера ([Резервные копии](Backups.md#off-site-copy)).
- [ ] Sovrel поднимается после перезагрузки. У каждой службы `restart: unless-stopped`, так что нужно только, чтобы сам Docker запускался при загрузке (в Docker Desktop включи запуск при входе в систему).

Готово. Пилоты теперь могут входить по твоему публичному адресу. Обновление — это та же
одна строка установщика ([Обновление](Upgrading.md)).

## Дополнительно

### Проверь образы

Каждый образ релиза собирает и подписывает рабочий процесс релиза репозитория с помощью
[cosign](https://docs.sigstore.dev/). cosign спрашивает публичный журнал, собрал ли этот
процесс образ из тега `v*` или кнопкой Release на `main`. Нужен cosign 3 или новее: cosign 2
не находит эти подписи («no signatures found»). Скачивать ключ не нужно. Проверка установщика покрывает файл Compose
внутри него, который закрепляет образы Sovrel, резервного копирования и коннектора по digest:

```bash
cosign verify ghcr.io/thrainkrilleve/sovrel-installer:<release> \
  --certificate-oidc-issuer https://token.actions.githubusercontent.com \
  --certificate-identity-regexp '^https://github.com/Thrainkrilleve/Sovrel/\.github/workflows/release\.yml@refs/(heads/main|tags/v[0-9][^/]*)$'
```

Та же команда проверяет `sovrel`, `sovrel-backup` и `sovrel-cloudflared`. Хороший результат
перечисляет подпись и сообщает, что утверждения проверены. Любая ошибка значит, что образ собран
не рабочим процессом релиза: не запускай его. Каждый образ также несёт SBOM и аттестацию
происхождения сборки (`docker buildx imagetools inspect <image> --format '{{ json .Provenance }}'`).

### Установка без установщика

К каждому релизу приложены `docker-compose.yml`, его пакет cosign
`docker-compose.yml.sigstore.json` и `env.example`. Проверь файл Compose перед использованием:

```bash
cosign verify-blob docker-compose.yml --bundle docker-compose.yml.sigstore.json \
  --certificate-oidc-issuer https://token.actions.githubusercontent.com \
  --certificate-identity-regexp '^https://github.com/Thrainkrilleve/Sovrel/\.github/workflows/release\.yml@refs/(heads/main|tags/v[0-9][^/]*)$'
```

Сохрани `env.example` как `.env` и заполни то, что в нём отмечено как обязательное. Пароли базы
данных — только буквы и цифры. Ключ хранилища — это `1:` и 64 случайных шестнадцатеричных
символа:

```bash
python3 -c "import secrets;print('1:'+secrets.token_hex(32))"
```

В Windows без Python, в PowerShell:

```powershell
$b = New-Object byte[] 32; [Security.Cryptography.RandomNumberGenerator]::Create().GetBytes($b); '1:' + -join ($b | % { $_.ToString('x2') })
```

Сохрани ключ хранилища вне сервера. Ключ резервных копий создай, как описано в
[Резервных копиях](Backups.md#a-new-backup-key). Оставь `SOVREL_SETUP_TOKEN` пустым и для шага 5
используй `core-api superadmin grant`, или задай 32 или больше случайных букв и цифр.

### Из git-клона

`docker-compose.yml` в репозитории рассчитан на клон: образы резервного копирования и
коннектора он собирает из клона, а не скачивает, чтобы `main` работал и между релизами.
Скопируй `.env.example` в `.env`, заполни, как выше, и выполни `docker compose up -d --build`.
Обновляйся через `git pull` и ту же команду. Не запускай `upgrade` установщика в клоне: он
откажется, потому что перезапись отслеживаемого файла Compose сломает следующий `git pull`.

### Собрать Sovrel самому

`docker-compose.override.yml` рядом с файлом Compose может собирать Sovrel из твоего исходного
кода. Дай сборке собственное имя `image:`. Файл Compose релиза закрепляет Sovrel по digest, а
Compose не может пометить локальную сборку digest-ом:

```yaml
services:
  sovrel:
    build: /path/to/your/Sovrel
    image: sovrel-local:latest
  migrate:
    image: sovrel-local:latest
    pull_policy: never
```

`migrate` выполняет миграции базы из того же образа до запуска Sovrel, поэтому должен указывать
ту же сборку; иначе выполнятся миграции релиза, и Sovrel откажется работать со схемой, которая
ему не соответствует.

См. [Разработку](Development.md).
