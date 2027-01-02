<!-- Перевод Troubleshooting.md (черновик, ещё не проверен носителем языка). При изменении Troubleshooting.md обнови и эту страницу. -->

# Устранение неполадок

Найди свой симптом и следуй исправлению. Сообщения об ошибках приведены ровно так, как их показывает Sovrel или CCP,
поэтому их можно искать на этой странице (Ctrl+F). Всё ещё не получается? См. [Помощь](Getting-Help.md).

**Сначала, всегда:** посмотри лог сервера (`docker compose logs --since 15m sovrel`) на строки
`WARN`/`ERROR` и, если можешь войти, открой **Администрирование → ИТ**.

**Без Docker?** На этой странице команды для Docker. [Что запускать без него](Operations.md#without-docker).

- [Сервер не запускается](#server-wont-start)
- [Проблемы со входом](#sign-in-problems)
- [Вошёл, но…](#signed-in-but)
- [Названия и данные](#names-and-data)
- [Предупреждения страницы ИТ](#it-page-warnings)

---

## Сервер не запускается

`docker compose ps` показывает, что `sovrel` перезапускается, а последняя строка
`docker compose logs sovrel` начинается с `Error:`.

### `required variable POSTGRES_PASSWORD is missing a value: Set POSTGRES_PASSWORD in .env …`
Compose остановился, ничего не запустив: настройка, нужная любой установке, пуста или написана с ошибкой
в `.env`. Сообщение называет её. Запускай `docker compose` из папки, где лежат `.env` и
`docker-compose.yml`. То же относится к `POSTGRES_APP_PASSWORD`, `VAULT_MASTER_KEYS`,
`EVE_CLIENT_ID`, `EVE_CLIENT_SECRET` и `PUBLIC_URL`.

### `VAULT_MASTER_KEYS is missing or malformed`
Значение должно быть `<version>:<64 hex characters>`, например `1:3fa9…` (всего 66 символов для
одного ключа). Частые причины: нет `1:`, скопировался пробел или кавычка, ключ слишком короткий или один и тот же
номер версии использован дважды. Сгенерируй новый ключ ([Установка → Установка без установщика](Installation.md#install-without-the-installer)),
если только у пилотов ещё нет сохранённых токенов: в этом случае восстанови исходный ключ из резервной копии.

### `error communicating with database` / `Connection refused` / `password authentication failed`
- Работает ли PostgreSQL и здоров ли он? `docker compose ps postgres`, затем
  `docker compose logs postgres`.
- `POSTGRES_PASSWORD` и `POSTGRES_APP_PASSWORD` должны состоять только из букв и цифр: Compose вставляет
  их в URL подключения.
- Менял пароль в `.env` после первого запуска? PostgreSQL хранит пароли, с которыми был
  создан; значения из `.env` действуют только на новом томе базы данных. Верни старые
  пароли или смени их и в базе тоже
  (`docker compose exec postgres psql -U sovrel_owner -d sovrel -c "ALTER ROLE sovrel_app PASSWORD '…'"`).

### `migration … was previously applied but has been modified`
Миграция в образе отличается от уже применённой копии. Подписанные релизные образы
никогда не меняют применённую миграцию, так что это значит, что образ не релизный (проверь
`SOVREL_IMAGE`) или база была мигрирована изменённой сборкой. Вернись к подписанному образу
релиза, который у тебя работал до этого. Никогда не «чини» это правкой таблицы `_sqlx_migrations`.

### Sovrel не запускается: «The database is at migration …» или «updated by a newer Sovrel»
При запуске Sovrel проверяет, что схема базы — та, для которой собран его релиз, и не работает
ни на какой другой. Сообщение говорит, в какую сторону она отличается:

- **«needs … more»:** миграции не выполнились. `docker compose up -d` выполняет их через службу
  `migrate`; `docker compose logs migrate` покажет, почему это не удалось.
  `docker-compose.override.yml`, который собирает или закрепляет Sovrel, должен задать тот же
  образ для `migrate`.
- **«updated by a newer Sovrel»:** более старый релиз запускается на базе, которую уже
  мигрировал более новый. Запусти снова новый релиз или восстанови резервную копию, сделанную
  до того обновления (это делает `rollback` установщика).
- **«failed part-way»:** миграция остановилась на середине. Восстанови резервную копию, сделанную до неё.

### `Bind for 127.0.0.1:8080 failed: port is already allocated`
Порт 8080 на этой машине занят чем-то другим, часто второй копией Sovrel. Останови её или задай
в `.env` свободный порт в `SOVREL_PORT` (и направь туда свой прокси). С Caddy порты 80 и
443 тоже должны быть свободны.

### `Pool overlaps with other one on this address space`

У установки, сделанной до того, как коннектор получил свой контейнер, ещё есть старая сеть
`<project>_sovrel` в `172.31.250.0/24` — подсети, которую теперь использует пограничная сеть.
Выполни `docker compose down`, затем `docker network rm sovrel_sovrel` (имя проекта — `sovrel`,
если ты его не переопределил), затем `docker compose up -d`.

### Compose rejects the `configs` entry or its `content`

Docker Compose старше 2.23.1, где появилось встроенное содержимое `configs:`. Обнови Docker
(Compose 2.24 или новее, как в [Требованиях](Requirements.md)).

### The setup link says it is not valid

Токен в ссылке должен в точности совпадать с `SOVREL_SETUP_TOKEN` в `.env`. Скопируй ссылку ещё
раз из вывода установщика или из `docker compose logs sovrel`. Уже использованная ссылка, как и
любая ссылка, пока есть суперадмин, отправляет на главную страницу и ничего не делает. Вместо неё
используй `docker compose exec sovrel core-api superadmin grant "Your Main Name"`.

### `jsonwebtoken has no crypto backend`
Образ собран с изменёнными зависимостями. Используй подписанный релизный образ.

### Сайт показывает только «Sovrel Core API is running. Build web/dist…»
Образ собран без веб-интерфейса, а релизные образы такими никогда не бывают. Используй
подписанный релизный образ (проверь `SOVREL_IMAGE`).

---

## Проблемы со входом

### Страница CCP говорит, что redirect/callback неверный
Callback, зарегистрированный на developers.eveonline.com, должен **в точности** совпадать с `PUBLIC_URL` + `/sso/callback`:
тот же `http`/`https`, тот же хост, тот же порт, без слеша в конце. Страница ИТ показывает
callback, который использует Sovrel.

### `EVE SSO rejected the sign-in`
CCP отклонил код входа. Обычно это неверный `EVE_CLIENT_ID` или `EVE_CLIENT_SECRET`, либо
секрет перегенерировали на сайте CCP, не обновив `.env`. Скопируй оба заново, выполни
`docker compose up -d` и попробуй снова.

### `EVE SSO token was issued to a different application`
`EVE_CLIENT_ID` не совпадает с приложением, которое выдало вход. Проверь, нет ли второго приложения EVE
с похожим названием.

### `Sign-in session expired; please try again`
Браузер вернулся от CCP без короткоживущей cookie входа или с cookie, которую Sovrel больше не
может прочитать. Причины, от самых частых:
- Ты начал на `http://127.0.0.1:8080`, а `PUBLIC_URL` — `http://localhost:8080` (или
  наоборот), и CCP вернул тебя на другой сайт. Всегда используй ровно адрес из `PUBLIC_URL`.
- Между нажатием кнопки входа и возвращением от CCP прошло больше 10 минут.
- Посреди входа изменился `VAULT_MASTER_KEYS` или Sovrel перезапустился с другим ключом.
- Браузер блокирует cookie для этого сайта.

### `Sign-in session invalid; please try again`
Cookie входа удалось прочитать, но она повреждена. Редко. Очисти cookie сайта и попробуй снова.

### `SSO state mismatch (CSRF check failed)`
В разных вкладках начато два входа, или ссылка использована повторно. Закрой лишние вкладки и начни
снова со страницы Sovrel.

### Страница показывает `?sso_error=cancelled`
Пилот нажал «отмена» на странице CCP, или у входа CCP возникла проблема. Попробуй снова. Если повторяется,
проверь <https://status.eveonline.com>.

### `Could not reach EVE SSO`
Сервер не может достучаться до `login.eveonline.com`. Проверь исходящий HTTPS, DNS и правила файрвола
([Требования → Сеть](Requirements.md#network)).

### `Character is already linked to another account`
Этот персонаж принадлежит другому аккаунту Sovrel. Так задумано: одного персонажа нельзя
присвоить дважды. Ошибка появляется только при *привязке* (кнопка **+ Link Alt Character**); обычный
**вход** этим персонажем вместо этого переключает на его собственный аккаунт. Пилоту нужно войти
исходным аккаунтом этого персонажа и привязывать оттуда. Если владелец действительно сменился (персонажа
продали), админ должен перенести или удалить его в базе данных.

### `You were signed out during alt linking; please sign in and try again`
Сессия завершилась во время привязки твинка (выход в другой вкладке или истёк срок). Войди
основным персонажем, затем привяжи твинка снова.

### `Sign-in from this address only accepts publicData`
Кто-то открыл старую ссылку входа, которая напрямую запрашивает почту, кошелёк, имущество или контракты.
Входи кнопкой на главной странице Sovrel (или **Link Alt Character**): они делятся только тем,
что написано на странице, и записывают согласие пилота.

### Страница входа EVE говорит, что скоуп неверный
Приложение EVE не разрешает скоуп, который запрашивает Sovrel. Открой **Администрирование → Организация → What
Sovrel asks pilots for**, выбери **Show the … scopes your EVE application must allow** и добавь их все в приложение на
developers.eveonline.com (или сними галочки с ненужных категорий).

### `What Sovrel asks for has changed; please review it again and continue`
`CONSENT_POLICY_VERSION` изменился, пока страница была открыта. Обнови её и попробуй ещё раз.

---

## Вошёл, но…

### Сразу после входа меня отправляет обратно на страницу входа
Cookie сессии не сохраняется:
- `PUBLIC_URL` начинается с `https://`, а ты открываешь сайт по обычному `http://`. Защищённые cookie
  по HTTP отбрасываются. Открывай через HTTPS или исправь `PUBLIC_URL` для локального тестирования.
- Прокси вырезает заголовок `Set-Cookie` или отдаёт другое имя хоста, чем `PUBLIC_URL`.

### `Cross-origin request rejected` при выходе или выдаче согласия
Адрес в браузере не совпадает с `PUBLIC_URL` (другая схема, хост или порт). Частые случаи:
dev-сервер на порту 5173 или обращение к серверу по IP. Используй адрес из `PUBLIC_URL`, а для
dev-сервера Vite задай `PUBLIC_URL=http://localhost:5173`.

### Я не вижу меню администрирования
Аккаунт не суперадмин и не имеет разрешений админа. См.
[Установка, шаг 5](Installation.md#5-become-superadmin-with-the-setup-link).

### `Missing required permission`
Странице или API нужно разрешение, которого у аккаунта нет. Для обычных пилотов это ожидаемо.

---

## Названия и данные

### Предметы, системы или регионы показываются числами (`#30000142`)
Статические данные CCP не импортированы. Страница ИТ показывает «not imported yet». Проверь лог:
- `SDE import committed` значит, что всё получилось; перезагрузи страницу.
- `SDE sync failed; will retry at the next interval` значит, что сервер не может достучаться до `sde.evetech.net`
  или база отклонила импорт. Текст ошибки говорит, что именно. Повтор каждые 6 часов или при
  следующем перезапуске.

### Корпорация или альянс показываются числом или как «syncing…»
- **Число:** ESI был недоступен при загрузке страницы. Повтор при следующей загрузке страницы.
- **«syncing…»:** корпорация ещё не заполнена. Вход ставит задачу affiliation, которая заполняет
  её за секунды и при ошибке ESI повторяет с нарастающей паузой
  ([Фоновое поведение](Background.md#background-behaviour)). Повторный вход ставит задачу ещё раз.
  Если так и остаётся, смотри **Failed jobs** на Администрирование → ИТ.

### У структур игроков (цитадели, Fortizar…) нет названий
Сначала берётся имя из списка структур корпорации, затем ESI.
`esi-universe.read_structures.v1` не запрашивается при первом входе, а при выдаче Skills &
clones, Location & ship, Assets, Contracts, Market orders или Find stations and structures.
Старый токен открывает страницу, имена появятся после ещё одного входа этим персонажем.
Персонаж должен иметь право стыковки, либо спрашивается другой член со скоупом, который может
стыковаться. Иначе показано «Неизвестная структура в &lt;системе&gt;», ID — в подсказке.
Станции NPC называются без этого скоупа. Если в приложении EVE на developers.eveonline.com
скоупа нет, добавь его там, затем войди снова.

### `ESI /universe/names failed; showing raw IDs` в логе
ESI на мгновение лёг или упёрся в лимит запросов. Страницы откатываются к ID и повторяют позже. Если это
не проходит, проверь <https://status.eveonline.com> и исходящий доступ к `esi.evetech.net`.

---

## Предупреждения страницы ИТ

### "PUBLIC_URL uses HTTPS but no trusted proxy reported X-Forwarded-Proto: https…"
Sovrel не может подтвердить, что соединение идёт по HTTPS. Либо прокси не отправляет `X-Forwarded-Proto`
(добавь `proxy_set_header X-Forwarded-Proto $scheme;` в nginx), либо IP прокси нет в
`TRUSTED_PROXIES`. Сравни «Connecting peer» на странице ИТ с `TRUSTED_PROXIES`.
Compose доверяет только своему Caddy и `cloudflared`; собственный прокси добавляется в
`TRUSTED_PROXIES_EXTRA` ([Установка, вариант C](Installation.md#option-c-a-reverse-proxy-you-already-run)).

### "Cloudflare traffic detected (CF-Ray present) while TRUST_CLOUDFLARE_IPS=false…"
Трафик идёт через Cloudflare, но Sovrel записывает IP Cloudflare вместо IP пилота. Задай
`TRUST_CLOUDFLARE_IPS=true` в `.env` и выполни `docker compose up -d`.

### "X-Forwarded-For was sent by an untrusted peer and ignored…"
Что-то перед Sovrel отправляет заголовки пересылки, но его адреса нет в `TRUSTED_PROXIES`.
Если это твой прокси, добавь его IP (показан как «Connecting peer»), как в
[Установка, вариант C](Installation.md#option-c-a-reverse-proxy-you-already-run). Если прокси у тебя нет, кто-то
пытается подделать свой IP, и Sovrel правильно это проигнорировал.

### "EVE_CLIENT_ID is not set; EVE SSO login will fail."
Добавь `EVE_CLIENT_ID` в `.env` и выполни `docker compose up -d`.

### "The EVE static data (SDE) has not been imported yet…"
См. [Предметы, системы или регионы показываются числами](#items-systems-or-regions-show-as-numbers-30000142).
