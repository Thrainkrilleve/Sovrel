<!-- Перевод Getting-Help.md (черновик, ещё не проверен носителем языка). При изменении Getting-Help.md обнови и эту страницу. -->

# Помощь

## Прежде чем спрашивать

1. Поищи точный текст ошибки в [Устранении неполадок](Troubleshooting.md).
2. Поищи в [Discord Sovrel](https://discord.gg/SpJGhxCha2), в [issues на GitHub](https://github.com/Thrainkrilleve/Sovrel/issues?q=is%3Aissue) и в [обсуждениях GitHub](https://github.com/Thrainkrilleve/Sovrel/discussions). Возможно, кто-то уже решил эту проблему. Отдельного форума помощи нет.
3. Проверь <https://status.eveonline.com>. Если SSO или ESI у CCP лежат, Sovrel тут ничего не исправит.

## Спросить в Discord

Discord проекта: [Sovrel Discord](https://discord.gg/SpJGhxCha2).
Пиши туда, **одно сообщение на одну проблему**, по этому шаблону:

```
**What I was doing:**
(e.g. "first install, signing in for the first time")

**What happened:**
(exact error text or a screenshot — see "Never share" below)

**What I expected:**

**Setup:**
- Sovrel version: (shown on Admin → IT, or the release you installed)
- Image: (the `SOVREL_IMAGE` digest, if set)
- OS, and with or without Docker: (e.g. Ubuntu 24.04 with Docker Engine, Windows Server 2025 without Docker)
- In front of Sovrel: (Cloudflare Tunnel / built-in Caddy / my own proxy / nothing)

**IT page:** (screenshot of Admin → IT, if you can sign in)

**Log:** (the 20–30 lines around the error, see "Sharing logs safely")

**What I've tried:**
```

Когда проблема решится, ответь, что помогло, чтобы следующий человек нашёл ответ.

## Открыть issue на GitHub

Об ошибке или с предложением новой функции открой issue на
[GitHub](https://github.com/Thrainkrilleve/Sovrel/issues/new/choose). Заполни те же данные, что и в
шаблоне для Discord выше. Issues публичны, так что список «Никогда не публикуй» ниже действует и здесь.

Нашёл уязвимость? Не открывай issue. Сообщи о ней приватно, как описано в
[политике безопасности](https://github.com/Thrainkrilleve/Sovrel/security/policy).

## Никогда не публикуй

Это **секреты**. Любой, у кого они есть, может выдать себя за приложение твоего альянса или читать
данные пилотов:

- Файл `.env` или любую строку из него
- `VAULT_MASTER_KEYS`
- `EVE_CLIENT_SECRET`
- `POSTGRES_PASSWORD` и `POSTGRES_APP_PASSWORD`
- `CLOUDFLARE_TUNNEL_TOKEN`, API-токен Cloudflare и секреты `DISCORD_*`
- Cookie (`sovrel_session`) или что-либо, скопированное из инструментов разработчика в браузере
- Дампы базы данных или строки `esi_tokens`

**Client ID** и **публичный URL** публиковать можно.

Случайно вставил секрет? Удали сообщение, затем смени секрет: сгенерируй новый Secret Key EVE
на developers.eveonline.com, смени пароль базы данных или смени ключ хранилища
([Эксплуатация](Keys.md#rotating-the-vault-key)).

## Как безопасно делиться логами

Sovrel никогда не пишет в лог секреты или токены. Но он пишет **ID персонажей** и **IP-адреса**.
Для публичного канала замени IP на `x.x.x.x`.

```bash
docker compose logs --no-color --since 15m sovrel | sed -E 's/[0-9]+\.[0-9]+\.[0-9]+\.[0-9]+/x.x.x.x/g' > sovrel-log.txt
```

В Windows (PowerShell):

```powershell
docker compose logs --no-color --since 15m sovrel | ForEach-Object { $_ -replace '\d+\.\d+\.\d+\.\d+','x.x.x.x' } | Set-Content sovrel-log.txt
```

Без Docker используй `sudo sovrel logs -n 500` (Linux) или `sovrel logs -n 500` (Windows) вместо
`docker compose logs --no-color --since 15m sovrel`.

Для подробностей сначала включи отладочные логи ([Эксплуатация → Логи](Server-Health.md#logs)), воспроизведи
проблему, затем собери лог.

## Это ошибка в Sovrel?

| Скорее всего, дело в **настройке**, если… | Скорее всего, это **ошибка**, если… |
|---|---|
| На этой установке это никогда не работало | Работало, а после обновления без изменений настроек сломалось |
| Состояние системы показывает предупреждение | В логе `ERROR` с сообщением от базы данных или crash/panic |
| Ошибка есть в Устранении неполадок | Те же шаги не работают на чистой тестовой установке |

Сообщай об ошибках через issue в репозитории Sovrel на GitHub или в Discord, по тому же
шаблону. Сообщение о crash или panic — самое полезное, что можно приложить.

## Чего ждать от ответа

Помогают добровольцы. Понятный пост с заполненным шаблоном получает ответ первым. Если дело срочное
(«никто в альянсе не может войти»), напиши это в заголовке.
