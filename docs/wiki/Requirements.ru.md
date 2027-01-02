<!-- Перевод Requirements.md (черновик, ещё не проверен носителем языка). При изменении Requirements.md обнови и эту страницу. -->

# Требования

## Сервер

Sovrel работает в Docker или без него, на Linux или Windows. Docker — вариант по умолчанию
([что выбрать](Installation.md)).

| | Docker | [Linux без Docker](Linux.md) (предварительная версия) | [Windows без Docker](Windows.md) (предварительная версия) |
|---|---|---|---|
| Система | 64-битный Linux с Docker Engine или Docker Desktop; Windows 10/11 с Docker Desktop (WSL 2). Рекомендуется Debian или Ubuntu LTS | Debian 12 или 13, Ubuntu 24.04 или 26.04, в виртуальной машине или на настоящем сервере | Windows Server 2022 или 2025, Windows 11, Windows 10 22H2 |
| Процессор | `amd64` или `arm64` | `amd64` или `arm64` | x64 |
| Установить заранее | Docker с Compose v2.24 или новее (`docker compose version`). Версии старше 2.23.1 не читают встроенную запись `configs:` в compose-файле. | Ничего | Ничего |
| Что добавит установка | Ничего вне Docker: Sovrel, PostgreSQL 18, служба резервного копирования и HTTPS — это контейнеры | PostgreSQL 18, а также Caddy или `cloudflared`, если ты их выбрал, из репозиториев их разработчиков | PostgreSQL 18, а также Caddy или `cloudflared`, если ты их выбрал |

Размер одинаков для всех трёх:

| | Минимум | Рекомендуется |
|---|---|---|
| CPU / RAM | 1 vCPU / 1 ГБ (плюс то, что нужно PostgreSQL) | 2 vCPU / 4 ГБ |
| Диск | 2 ГБ свободного места, или 3 ГБ на Windows без Docker (после импорта статических данных база занимает около 20 МБ и растёт с числом пилотов), плюс место под ежедневные резервные копии | 20 ГБ SSD |

С Docker каждый образ, который запускает Compose, опубликован и подписан: Sovrel, служба резервного копирования
(инструменты PostgreSQL плюс `age` и собственная программа резервного копирования) и коннектор `cloudflared`. На сервере ничего не
компилируется и не собирается. Копия git-репозитория вместо этого собирает образы копирования и
коннектора локально ([Установка → Из копии git-репозитория](Installation.md#from-a-git-checkout)). Чтобы собрать Sovrel самому для работы
с кодом, см. [Разработка](Development.md).

## Сеть

**Входящие:** один HTTPS-адрес, доступный пилотам, например `https://auth.example.com`.
Сам Sovrel слушает обычный HTTP (по умолчанию порт 8080) за обратным прокси или туннелем, который
занимается HTTPS. См. [Установка, шаг 4](Installation.md#4-put-it-behind-https).

**Исходящие** (HTTPS, порт 443) с сервера на:

| Хост | Для чего |
|---|---|
| `login.eveonline.com` | Вход через EVE SSO и ключи подписи |
| `esi.evetech.net` | Всё, что Sovrel читает из EVE: имена, корпорации и то, чем делятся пилоты |
| `sde.evetech.net` | Статические данные CCP (предметы, системы, регионы) при запуске и каждые 6 часов |
| `www.cloudflare.com` | Только если `TRUST_CLOUDFLARE_IPS=true`: ежедневное обновление диапазонов IP Cloudflare |
| `discord.com` | Только с интеграцией Discord: привязка аккаунтов, роли и ники |
| Сеть туннелей Cloudflare | Только с Cloudflare Tunnel (служба `cloudflared`; исходящий порт 7844 или 443 как запасной) |
| `ghcr.io` | С Docker: чтобы скачать подписанные образы: установщик, Sovrel, службу копирования и коннектор |
| Docker Hub (`registry-1.docker.io`) | С Docker: чтобы скачать образы PostgreSQL и Caddy |
| `github.com` | Без Docker: чтобы скачать релизы Sovrel. На Windows также Caddy и `cloudflared` |
| `apt.postgresql.org`, `dl.cloudsmith.io`, `pkg.cloudflare.com` | Linux без Docker: пакеты PostgreSQL, Caddy и `cloudflared` |
| `get.enterprisedb.com` | Windows без Docker: установщик PostgreSQL |
| `api.cloudflare.com` | Только при создании, изменении или удалении туннеля на странице Администрирование → Туннель |
| `api.github.com` | Проверка нового релиза Sovrel каждые шесть часов, если не задано `UPDATE_CHECK=off` (см. [Телеметрия](Telemetry.md#update-check)) |
| Приёмник телеметрии | Только если суперадмин включит ежедневный отчёт об использовании (см. [Телеметрия](Telemetry.md)) |

Браузеры пилотов также загружают портреты и логотипы с `images.evetech.net`.

## Какие аккаунты нужны

- **Приложение разработчика EVE Online** на <https://developers.eveonline.com> (бесплатно; создать
  его может любой аккаунт EVE). См. [Установка, шаг 1](Installation.md#1-register-an-eve-application).
- **Доменное имя** для публичного адреса (рекомендуется; обязательно для HTTPS).
