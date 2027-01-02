<!-- Перевод Development.md (черновик, ещё не проверен носителем языка). При изменении Development.md обнови и эту страницу. -->

# Разработка

Для тех, кто работает над самим Sovrel. Сборка из исходников здесь нужна только для разработки. Как
установить и запустить Sovrel, см. [Установку](Installation.md).

## Структура

```
crates/
  core-api/       Axum server: SSO, sessions, state engine, vault, admin and leader APIs,
                  account overview, Discord, Cloudflare tunnel setup (Admin → Tunnel),
                  add-on host, embedded web app
  esi-engine/     ESI client (ETag cache, rate limits, error budget), job queue, SDE importer,
                  name resolution
  shared-models/  Shared SQLx / serde types
  addon-kit/      The sovrel-addon kit: templates, build, pack, sign, dev
  installer/      The installer (the sovrel-installer image): setup, update, backups, doctor
  setup/          The setup questions and generated secrets, shared by both kinds of install
  backup/         Encrypted backups and restores: the backup image's program, and `sovrel backup`
  winsvc/         Sovrel's Windows services
  release-verify/ Checks that a file was signed by the release workflow (Sigstore, offline)
migrations/       SQLx migrations, applied by `core-api migrate`
web/              React 19 + Vite + Tailwind 4 (built into core-api)
addons/           Add-ons that come with Sovrel: R3V-Coin, Fleet Activity, Structure Fuel
examples/addons/  Example add-ons (starter, hello, zkill-feed)
integrations/     The Alliance Auth exporter (MIT)
docs/             The docs site (wiki/), plus design notes, decisions and threat
                  model, which are kept on GitHub and not published on the site
```

## Сборка

Linux:

```bash
(cd web && npm install && npm run build)   # first: core-api embeds web/dist
cargo build --release -p core-api
```

Windows:

```powershell
cd web; npm install; npm run build; cd ..   # first: core-api embeds web/dist
cargo build --release -p core-api
```

Системные библиотеки не нужны: TLS и криптография ключей доступа написаны на чистом Rust (rustls,
RustCrypto), так что OpenSSL не нужно ставить ни в Linux, ни в Windows. Достаточно компилятора C
(`build-essential` в Debian или Ubuntu; Visual Studio Build Tools в Windows).

Релизный бинарник сам отдаёт веб-приложение. Настройки он читает из окружения или
из файла `.env` в папке, из которой запущен (или в любой родительской папке).

## Локальный образ

Чтобы проверить изменение так, как Sovrel запускают операторы, собери образ и укажи его Compose:

```bash
docker build -t sovrel:dev .
```

Затем задай `SOVREL_IMAGE=sovrel:dev` в `.env` и выполни `docker compose up -d`. Релизы так никогда не
делаются: `.github/workflows/release.yml` собирает, подписывает и публикует образ из тега `v*`.

## Тесты

```powershell
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Тесты, которым нужен PostgreSQL, пропускаются, если не задан `DATABASE_URL`. Тесты базы для
MFA — исключение в CI: при `CI=true` они падают, если `DATABASE_URL` не задан, а не
пропускаются. Направь его на
**одноразовую** базу: тесты сами применяют миграции, а тест очереди очищает
`background_jobs`. `SDE_LIVE=1` дополнительно запускает живой импорт текущего SDE от CCP.

Linux:

```bash
docker run -d --name sovrel-pg -e POSTGRES_USER=sovrel_owner -e POSTGRES_PASSWORD=devpass -e POSTGRES_DB=sovrel -p 127.0.0.1:55432:5432 postgres:18-alpine
at='@'
export DATABASE_URL="postgres://sovrel_owner:devpass${at}127.0.0.1:55432/sovrel"
cargo test --workspace
```

Windows:

```powershell
docker run -d --name sovrel-pg -e POSTGRES_USER=sovrel_owner -e POSTGRES_PASSWORD=devpass -e POSTGRES_DB=sovrel -p 127.0.0.1:55432:5432 postgres:18-alpine
$at = '@'
$env:DATABASE_URL = "postgres://sovrel_owner:devpass$($at)127.0.0.1:55432/sovrel"
cargo test --workspace
```

### Права на маршрутах

`crates/core-api/src/routes/scan.rs` читает каждый `.route(` в исходном коде и вызывает его от имени
участника без единого права. Каждый маршрут должен быть одним из этих, иначе `cargo test` упадёт:

- за `rbac::require_perm` (или `require_superadmin`) на своём роутере: он отвечает 403 до запуска
  обработчика. 403 из самого обработчика не считается.
- в `PUBLIC_ROUTES` (сессия не нужна), `MEMBER_SELF_ROUTES` (то, что принадлежит самому участнику)
  или `OWNED_ROUTES` (то, что кому-то принадлежит, проверяет обработчик) в `routes.rs`, с причиной.
  Для `OWNED_ROUTES` проверка также запрашивает настоящие данные другого пилота: ответ должен быть
  403 или 404, и ничего не должно измениться.

## Локальный запуск

- **Сервер:** `cargo run -p core-api` с `.env` в папке репозитория. Он слушает
  `:8080`. Минимальный вариант с тестовой базой выше и приложением EVE, у которого callback
  `http://localhost:8080/sso/callback`:

    ```ini
    DATABASE_URL=postgres://sovrel_owner:devpass@127.0.0.1:55432/sovrel
    SOVREL_DEV_SINGLE_ROLE=true
    VAULT_MASTER_KEYS=1:<64 hex characters, from: openssl rand -hex 32>
    EVE_CLIENT_ID=<your EVE application's client id>
    EVE_CLIENT_SECRET=<its secret key>
    PUBLIC_URL=http://localhost:8080
    ```

    С `SOVREL_DEV_SINGLE_ROLE=true` одна роль может и мигрировать, и обслуживать, и Sovrel
    мигрирует при запуске. Используй это только на базе для разработки. Иначе сначала выполни
    миграции (`cargo run -p core-api -- migrate` с заданной `DATABASE_MIGRATE_URL`); на схеме,
    которая не совпадает со сборкой, Sovrel не запустится и скажет, в какую сторону она отличается.

- **Веб-приложение с горячей перезагрузкой:** запусти `npm run dev` в `web/` (порт 5173). Он проксирует `/api`,
  `/sso`, `/discord`, `/.well-known` и конечные точки OIDC (`/oauth/authorize`, `/token`,
  `/revoke`, `/jwks`, `/userinfo`, `/end_session`) на `:8080`. `/oauth/consent` и
  `/oauth/logout` — страницы веб-приложения, их отдаёт Vite.
  - На это время задай `PUBLIC_URL=http://localhost:5173`.
  - Иначе callback SSO попадёт на 8080, а проверка same-origin отклонит изменения, сделанные
    с 5173.
- Открывай `localhost`, а не `127.0.0.1`: браузеры считают их разными сайтами.

## Названия EVE

ID превращаются в названия на сервере.

- **Из SDE от CCP:** типы, группы, категории, системы, созвездия, регионы и фракции.
  SDE импортируется при запуске и перепроверяется каждые 6 часов. Новая установка показывает голые ID, пока
  не закончится первый импорт; это занимает около 10 секунд.
- **Из ESI `/universe/names`:** персонажи, корпорации, альянсы. Они кешируются в
  `eve_entity_names` на 7 дней.
- **Станции:** `GET /universe/stations/{id}/` (публично). Кешируются так же.
- **Структуры игроков:** сначала имя из списка структур корпорации, иначе
  `GET /universe/structures/{id}/`. Первый вход не запрашивает
  `esi-universe.read_structures.v1` (только личность). Скоуп запрашивается при выдаче Skills &
  clones, Location & ship, Assets, Contracts, Market orders или Find stations and structures.
  Старый токен по-прежнему открывает страницу. Имена появляются после ещё одного входа этим
  персонажем. Сначала токен владельца, затем до трёх других членов. Имя кешируется на 7 дней
  для всех. 403 кешируется на сутки только для этого персонажа. Иначе страница показывает
  «Неизвестная структура в &lt;системе&gt;», ID — во всплывающей подсказке.
- **Для веб-приложения:** вошедшие клиенты могут вызывать `GET /api/v1/universe/names?ids=…` и
  `GET /api/v1/universe/types?ids=…`, до 1000 ID за раз.

## Проверки фона

В публичной сборке нет включённых правил, поэтому отчёты пустые, пока админ их не добавит.
Собирай правила или добавь необязательный стартовый пакет в Администрирование → Проверки →
Правила. Стартовый пакет остаётся выключенным, пока ты его не включишь. Пакеты импортируются и
экспортируются как JSON. Reporter — внутреннее имя этого кода
(`crates/core-api/src/reporter/checks.rs`).

У правила есть имя, описание, серьёзность (low, medium или high), область (applicant, member
или both) и флаг включения. Оно срабатывает, когда срабатывают его условия. Условия
соединяются через И или ИЛИ. Одну группу вложить можно. Выбери тип условия и заполни поля.
Сумма или окно — это число с единицей или один из порогов на той же странице.

Типы условий: перевод ISK, почта, смены корпораций, время в корпорации или альянсе из списка,
стендинг контакта, персонажи в одной внешней корпорации, членство в группе из чёрного списка
или враждебной группе, контракт, стоимость имущества если строки имущества есть, возраст
персонажа если день рождения сохранён, очки навыков если навыки сохранены, отслеживаемый
контакт и киллмейл.

Сохранение записывает правило. Переключатель включает его. Проверка гоняет его по одному
персонажу и не пишет находку. Экспорт скачивает версионированный JSON-пакет. Импорт сначала
проверяет весь файл. Неизвестный тип условия или значение вне диапазона отклоняет файл, и из
него ничего не сохраняется.

Со страницы можно добавить стартовый пакет. Правила общие, не для одного альянса, и остаются
выключенными, пока ты их не включишь.

Правила хранятся как данные в твоей базе. Они не компилируются в бинарник, и публиковать их
не нужно. Экспорт — это файл, который ты оставляешь у себя. Импорт на другую установку
необязателен.

`SOVREL_REPORTER_CHECKS` больше не вкомпилируется. Если переменная ещё задана, сборка
предупреждает, а Sovrel при старте пишет ошибку в журнал и продолжает работу. Убери её, когда
сможешь. Пороги задаются на той же странице:
[Настройка](Configuration.md#background-check-thresholds).

Запуск читает данные, которые Sovrel уже сохранил. Он не вызывает ESI и не тратит бюджет
ошибок ESI. Отдельный запрос публичной истории корпораций по-прежнему останавливается, когда
бюджет низок. API требует `reporter.manage`. Без сессии ответ 401. Без права ответ 403.

## Соглашения

- **Страницы:** новые модули используют токены дизайна из `web/src/index.css` (`bg-surface`,
  `border-line`, `text-accent`…), никогда не hex-цвета. Списки разбиты на страницы по 50, и страница
  никогда не должна показывать демонстрационные данные.
- **Сервер:** каждое изменение, сделанное админом или лидером, записывается в `audit_logs`, и каждая запись
  проверяет origin запроса.
- **Коммиты:** вики меняется в том же коммите, что и любое изменение установки или поведения.
- **CI:** что запускается на каждом пулл-реквесте и как приватный форк может использовать self-hosted
  runner, описано в
  [CI and branch protection](https://github.com/Thrainkrilleve/Sovrel/blob/main/docs/security/ci.md).
