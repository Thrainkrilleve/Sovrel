<!-- Перевод Operations.md (черновик, ещё не проверен носителем языка). При изменении Operations.md обнови и эту страницу. -->

# Эксплуатация

Повседневная работа установки Sovrel. Здоровая установка — это подписанный релиз, PostgreSQL, ночная зашифрованная копия и страница IT без предупреждений. Обновления, смена ключей и восстановление — команды на сервере. Веб-страница только читает; она их не выполняет.

Каждый заголовок говорит, для чего эта часть. Шаги на странице по ссылке. Заголовки остаются, чтобы старые ссылки открывались. `<release>` в команде обновления — тег на [странице релизов](https://github.com/Thrainkrilleve/Sovrel/releases). Эти страницы описывают `main`; пометка показывает то, чего ещё нет в последнем релизе.

## Без Docker

На многих страницах здесь показаны команды Docker. В установке без Docker используй вместо них эти. На
Windows запускай их в PowerShell, открытом от имени администратора. Файлы лежат в `/etc/sovrel/` на Linux
и в `C:\ProgramData\Sovrel\` на Windows.

| С Docker | На Linux | На Windows |
|---|---|---|
| Изменить настройку в `.env`, затем `docker compose up -d` | Изменить её в `sovrel.env`, затем `sudo systemctl restart sovrel` | Изменить её в `sovrel.env`, затем `Restart-Service Sovrel` |
| Изменить секрет в `.env`, например ключ хранилища | Изменить его файл в `credentials/`, затем перезапустить так же | Изменить его файл в `credentials\sovrel\`, затем перезапустить так же |
| `BACKUP_S3_*` и `OPS_DISCORD_WEBHOOK` в `.env` | В `backup.env` | В `backup.env`, затем `Restart-Service SovrelBackup` |
| `docker compose exec sovrel core-api …` | `sudo sovrel …` | `sovrel …` |
| `docker compose ps` | `sudo sovrel status` | `sovrel status` |
| `docker compose logs sovrel` | `sudo sovrel logs` | `sovrel logs` |
| `docker compose logs backup` или `cloudflared` | `sudo sovrel logs --backup` или `--tunnel` | `sovrel logs --backup` или `--tunnel` |
| `docker compose exec backup backup.sh now` | `sudo sovrel backup` | `sovrel backup` |
| `docker compose restart cloudflared` | `sudo systemctl restart sovrel-cloudflared` | `Restart-Service SovrelTunnel` |
| Команды установщика `update`, `rollback`, `restore` и `doctor` | `sudo sovrel update` и так далее | `sovrel update` и так далее |

Публичный адрес, HTTPS, порт и приложение EVE меняй командой `sovrel setup`, а не в файле: тогда
обновится и всё, что от них зависит: [Linux](Linux.md#changing-a-setting),
[Windows](Windows.md#changing-a-setting).

## Обновление

Теперь на отдельной странице: [Обновление](Upgrading.md#upgrading).

## Резервные копии

Теперь на отдельной странице: [Резервные копии](Backups.md#what-a-backup-is).

## Смена ключа хранилища

Теперь на отдельной странице: [Смена ключа хранилища](Keys.md#rotating-the-vault-key).

## Смена секрета EVE

Теперь на отдельной странице: [Смена секрета EVE](Keys.md#rotating-the-eve-secret).

## Логи

Теперь на отдельной странице: [Логи](Server-Health.md#logs).

## Проверки состояния

Теперь на отдельной странице: [Проверки состояния](Server-Health.md#health-checks).

### Страница ИТ

Теперь на отдельной странице: [Страница ИТ](Server-Health.md#the-it-page).

## Фоновая работа

Теперь на отдельной странице: [Фоновая работа](Background.md#background-behaviour).

## Лимит частоты входов

Теперь на отдельной странице: [Лимит частоты входов](Background.md#sign-in-rate-limit).

## Согласие и данные пилотов

Теперь на отдельной странице: [Согласие и данные пилотов](Background.md#consent-and-pilot-data).

## Организация (коалиция, альянсы, корпорации)

Теперь на отдельной странице: [Организация (коалиция, альянсы, корпорации)](Organisation.md#organisation-coalition-alliances-corporations).

### Обзор аккаунта

Теперь на отдельной странице: [Обзор аккаунта](Organisation.md#account-overview).

### Страницы персонажей

Теперь на отдельной странице: [Страницы персонажей](Organisation.md#character-pages).

### Участники и соответствие требованиям

Теперь на отдельной странице: [Участники и соответствие требованиям](Organisation.md#members-and-compliance).

### Вознёсшиеся

Теперь на отдельной странице: [Вознёсшиеся](Organisation.md#ascended).

### Проверки, отчёты и HR

Отчёты для лидеров и HR. В публичной сборке нет включённых правил, поэтому отчёты пустые, пока админ не соберёт правила или не добавит необязательный стартовый пакет в Администрирование → Проверки → Правила. Стартовый пакет остаётся выключенным, пока ты его не включишь. Пакеты импортируются и экспортируются как JSON. [Проверки, отчёты и HR](Organisation.md#background-checks-reports-and-hr).

### Набор и заявки

Теперь на отдельной странице: [Набор и заявки](Organisation.md#recruitment-and-applications).

### Кошельки корпораций

Теперь на отдельной странице: [Кошельки корпораций](Organisation.md#corporation-wallets).

### Структуры

Теперь на отдельной странице: [Структуры](Organisation.md#structures).

### Таймеры

Теперь на отдельной странице: [Таймеры](Organisation.md#timer-board).

### Флоты и PAP

Теперь на отдельной странице: [Флоты и PAP](Organisation.md#fleets-and-paps).

### Доктрины и фиты

Теперь на отдельной странице: [Доктрины и фиты](Organisation.md#doctrines-and-fittings).

### Возмещение потерь (SRP)

Теперь на отдельной странице: [Возмещение потерь (SRP)](Organisation.md#ship-replacement-srp).

### Buyback

Теперь на отдельной странице: [Buyback](Organisation.md#buyback).

### Холдинговые корпорации

Теперь на отдельной странице: [Холдинговые корпорации](Organisation.md#holding-corporations).

### Главные страницы

Теперь на отдельной странице: [Главные страницы](Organisation.md#home-pages).

## Импорт из Alliance Auth

Теперь на отдельной странице: [Импорт из Alliance Auth](Alliance-Auth.md).

## Гости

Теперь на отдельной странице: [Гости](Access-Control.md#guests).

## Умные группы

Теперь на отдельной странице: [Умные группы](Access-Control.md#smart-groups).

## OIDC-клиенты (вход через Sovrel)

Теперь на отдельной странице: [OIDC-клиенты (вход через Sovrel)](Access-Control.md#oidc-clients-sign-in-with-sovrel).

## Дополнения

Теперь на отдельной странице: [Дополнения](Add-ons.md#add-ons).

### Установка

Теперь на отдельной странице: [Установка](Add-ons.md#installing).

### Работа

Теперь на отдельной странице: [Работа](Add-ons.md#running).

### Как написать своё

Теперь на отдельной странице: [Как написать своё](Add-ons.md#writing-one).

## Управление доступом

Теперь на отдельной странице: [Управление доступом](Access-Control.md#access-control).

## Пользователи

Теперь на отдельной странице: [Пользователи](Access-Control.md#users).

## Журнал аудита

Теперь на отдельной странице: [Журнал аудита](Access-Control.md#audit-log).

## MFA для админов (ключи доступа и приложение-аутентификатор)

Теперь на отдельной странице: [MFA для админов (ключи доступа и приложение-аутентификатор)](Admin-MFA.md#admin-mfa-passkeys-and-authenticator-app).

## Локальная учётная запись админа

Теперь на отдельной странице: [Локальная учётная запись админа](Local-Admin.md#local-admin-account).

## Туннель

Теперь на отдельной странице: [Туннель](Tunnel.md#tunnel).

## Экстренный отзыв

Теперь на отдельной странице: [Экстренный отзыв](Emergency.md#emergency-revoke).
