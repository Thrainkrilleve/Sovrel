<!-- Перевод Upgrading.md. Черновик, носитель языка не вычитывал. -->

# Обновление

Перевод установки на новый релиз Sovrel.

## Обновление

Перед каждым обновлением:

1. Прочитай описание релиза на [странице релизов](https://github.com/Thrainkrilleve/Sovrel/releases)
   на предмет новых настроек.
2. Сделай резервную копию базы: `docker compose exec backup sh /usr/local/bin/backup.sh now`.

Затем переключись на новый релиз, чтобы compose-файл совпадал с образом:

```bash
cd Sovrel
git fetch --tags
git checkout <release>       # the tag you're moving to, from the releases page
```

Проверь новый тег через `cosign verify`, как в
[Установка, шаг 2](Installation.md#2-get-sovrel-and-check-the-image), впиши новый дайджест в
`SOVREL_IMAGE` в `.env`, затем:

```bash
docker compose pull
docker compose up -d
```

Добавь `--profile caddy` к обеим командам, если используешь встроенный Caddy. `docker compose up -d` также
пересобирает маленький образ `cloudflared`, когда меняется его версия.

Изменения базы данных применяются автоматически при запуске новой версии («migrations verified» в
`docker compose logs sovrel`).

Чтобы откатиться, восстанови резервную копию, сделанную перед обновлением, и вернись к предыдущему релизу
(его тег и его дайджест в `SOVREL_IMAGE`). Новые изменения базы не откатываются
автоматически, так что резервная копия — единственный путь назад.

Релиз, который запускает `cloudflared` в отдельном контейнере, использует `172.31.250.0/24` для пограничной
сети. Установка, у которой всё ещё есть старая сеть `<project>_sovrel` в этой подсети, ломает
`docker compose up` с `Pool overlaps with other one on this address space`. Выполни
`docker compose down`, затем `docker network rm <project>_sovrel`, затем `docker compose up -d`.
С именем проекта из этого compose-файла сеть называется `sovrel_sovrel`. Служба публичного
имени хоста должна быть `http://sovrel:8080`; см.
[Установка, вариант A](Installation.md#option-a-cloudflare-tunnel-no-open-ports).

> **Никогда не правь файлы в `migrations/`.** Sovrel сверяет каждый байт за байтом с тем, что он
> уже применил. Релизный образ несёт собственную копию, так что это касается только образа,
> собранного из изменённой копии репозитория. См.
> [Устранение неполадок → migration was modified](Troubleshooting.md#migration--was-previously-applied-but-has-been-modified).
