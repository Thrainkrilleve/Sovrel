<!-- Перевод Backups.md. Черновик, носитель языка не вычитывал. -->

# Резервные копии

Что копировать с сервера и как снять и восстановить дамп базы в Linux и Windows.

## Резервные копии

Копировать нужно две вещи, и **раздельно**:

| Что | Как часто | Где |
|---|---|---|
| База данных PostgreSQL | Ежедневно, плюс перед обновлениями | Не на сервере |
| `VAULT_MASTER_KEYS` (и остальной `.env`) | Один раз, потом при каждом изменении | Менеджер паролей |

Резервная копия базы без ключа хранилища не может расшифровать сохранённые токены. Если хранить их раздельно,
украденная копия сама по себе бесполезна для атакующего. Копия всё равно содержит то, чем делятся пилоты
(кошельки, контакты, заголовки писем), так что держи копии в тайне.

**Автоматические резервные копии (Docker Compose).** Служба `backup` каждый день в
03:00 UTC делает копию базы в `./backups` на сервере, а также один раз при запуске, если нет копии новее
суток. Каждая копия проверяется обратным чтением, прежде чем засчитывается. Копии старше 14 дней
удаляются после удачного запуска, но три самые новые остаются всегда, так что серия неудач никогда
не удалит последние хорошие копии. Неудачная копия повторяется каждый час. Папку,
час и число дней меняют через `BACKUP_DIR`, `BACKUP_HOUR` и `BACKUP_KEEP_DAYS` в `.env`.

- **Состояние системы** показывает последнюю хорошую копию и предупреждает, если последний запуск не удался или
  хорошей копии не было 36 часов. Подробности — в логе службы:
  `docker compose logs backup`.
- **Резервные копии лежат на том же сервере, что и база.** Копируй папку ещё куда-нибудь,
  например ночным `rsync` или `rclone` после 03:00. Файлы доступны для чтения
  только root.
- **Перед обновлением** сделай копию вручную: `docker compose exec backup sh /usr/local/bin/backup.sh now`.

При обновлении существующей установки `docker compose up -d` запускает новую службу; первая
копия делается в течение минуты.

**Копия вручную:**

```bash
docker compose exec -T postgres pg_dump -U sovrel_owner -Fc sovrel > sovrel-$(date +%F).dump
```

**Восстановление** в пустую базу при остановленном Sovrel (`docker compose stop sovrel`):

```bash
docker compose exec -T postgres pg_restore -U sovrel_owner -d sovrel --clean --if-exists < sovrel-2026-12-03.dump
```

`>` и `<` выше — для bash. В PowerShell они портят двоичный дамп
(`>` переписывает его как текст, а `<` не является перенаправлением). Пиши файл внутри контейнера
и копируй его наружу:

```powershell
$day = Get-Date -Format 'yyyy-MM-dd'
docker compose exec -T postgres pg_dump -U sovrel_owner -Fc -f "/tmp/sovrel-$day.dump" sovrel
docker compose cp "postgres:/tmp/sovrel-$day.dump" "sovrel-$day.dump"
docker compose exec -T postgres rm -f "/tmp/sovrel-$day.dump"
```

Восстановление при остановленном Sovrel:

```powershell
docker compose cp sovrel-2026-12-03.dump "postgres:/tmp/sovrel.dump"
docker compose exec -T postgres pg_restore -U sovrel_owner -d sovrel --clean --if-exists /tmp/sovrel.dump
docker compose exec -T postgres rm -f /tmp/sovrel.dump
```

`docker compose exec backup sh /usr/local/bin/backup.sh now` обходится без перенаправления и
работает в обеих оболочках. Автоматическая копия восстанавливается так же:
`< backups/sovrel-2026-12-03T030000Z.dump` (от root, так как файлы принадлежат root).

Хотя бы раз проверь восстановление на запасной базе.
