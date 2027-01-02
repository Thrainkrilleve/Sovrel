<!-- SPDX-FileCopyrightText: 2026 Thrainkrilleve -->
<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<!-- Linux.md 的简体中文译文（草稿，尚未经母语者审校）。修改 Linux.md 时请同步更新此页。 -->

# 不用 Docker 的 Linux（预览版）

Sovrel 也可以作为系统服务直接运行在 Linux 服务器上，完全不用 Docker。一条命令就会安装 Sovrel、PostgreSQL 18、每日加密备份和 HTTPS（Caddy 或 Cloudflare Tunnel），最后得到一个可用的登录页面。

**这是预览版。** Docker Compose（[安装](Installation.md)）仍然是默认、测试最充分的运行方式。如果你不想在服务器上装 Docker，或者想在小型 VPS 上少一些组件，可以选择不用 Docker 的 Linux。两种方式使用相同的数据库、备份和密钥，所以可以[从一种迁移到另一种](#moving-from-docker)。

## 开始之前

- **测试过的系统：** `amd64` 上的 Debian 12 或 13，或 Ubuntu 24.04 或 26.04。在 `arm64` 上，只完整测试过 Debian 13。其他基于 Debian、带 glibc 2.36 或更新版本的系统也许可用；setup 会提示它们未经测试（[我们测试过什么](Requirements.md#what-we-have-tested)）。Ubuntu 22.04、Debian 11 和 Alpine 无法使用。[要求](Requirements.md)中的其余部分（内存、磁盘、网络）与 Docker 相同。
- **虚拟机或真实服务器，** 不能是容器。在大多数容器里，systemd 无法把密钥交给 Sovrel；setup 会检查这一点，并在做任何改动之前停止。
- **`sudo`（root）。** setup 会添加软件包、用户和服务。
- **不能是已经在 Docker 中运行 Sovrel 的服务器。** 迁移这样的服务器请参见[从 Docker 迁移](#moving-from-docker)。
- **一个 EVE 应用，** 按[安装，第 1 步](Installation.md#1-register-an-eve-application)创建。准备好它的 Client ID 和 Secret Key。
- **飞行员如何访问 Sovrel：** Cloudflare Tunnel（Cloudflare 上的域名，无需开放端口）、Caddy（开放 80 和 443 端口，DNS 指向服务器）、你已在运行的反向代理，或者不设地址，只在服务器上试用。

## 安装

在服务器上运行：

```bash
curl -fsSL https://github.com/Thrainkrilleve/Sovrel/releases/latest/download/install.sh | sudo sh
```

想先阅读脚本：

```bash
curl -fsSLO https://github.com/Thrainkrilleve/Sovrel/releases/latest/download/install.sh
less install.sh
sudo sh install.sh
```

脚本会检查服务器，下载适合它的最新版本，并用版本的签名文件列表进行核对。如果装有 [`cosign`](https://docs.sigstore.dev/cosign/system_config/installation/)，它还会检查签名；设置 `SOVREL_REQUIRE_SIGNATURE=1` 后，没有 `cosign` 时脚本会停止。然后它启动 `sovrel setup`，setup 会：

1. **提出问题，** 在终端中询问：公开地址、EVE 应用，以及飞行员如何访问 Sovrel。`sudo sovrel setup --web` 改为在网页上提问（在服务器的 `127.0.0.1` 上；从你自己的电脑访问时，先运行 `ssh -L 9000:127.0.0.1:9000 <server>`）。
2. **展示计划：** 它将添加的每个软件包、用户、文件和服务。你同意之前不会有任何改动。
3. **安装并启动** 所有组件，做第一次备份并检查结果。
4. **只显示一次备份私钥。** 备份用它加密，服务器不保存它。请现在把它存进密码管理器或服务器以外的地方：没有它，任何备份都无法恢复。
5. **显示设置链接。** 打开它并用 EVE 登录：这个角色会成为超级管理员。链接只能用一次。

脚本化安装只需一行。每个问题都有对应的选项（`sovrel setup --help`）：

```bash
curl -fsSL https://github.com/Thrainkrilleve/Sovrel/releases/latest/download/install.sh \
  | sudo EVE_CLIENT_ID=... EVE_CLIENT_SECRET=... sh -s -- \
    --public-url https://auth.example.com --https caddy --yes
```

之后再次运行 `sudo sovrel setup` 会修复安装：它会恢复缺失或被改动的服务、目录和权限，不会提问。

## 文件位置

| | |
|---|---|
| `/opt/sovrel/releases/<version>` | 磁盘上的版本（正在运行的和上一个） |
| `/opt/sovrel/current` | 指向正在运行的版本；`/usr/local/bin/sovrel` 是指向它的链接 |
| `/etc/sovrel/sovrel.env` | 设置（[配置](Configuration.md)） |
| `/etc/sovrel/credentials/` | 密钥：保险库密钥、EVE Secret Key、设置链接的令牌（仅 root 可读） |
| `/etc/sovrel/backup.env` | 备份设置，包括异地副本 |
| `/var/lib/sovrel/backups` | 每日备份，已加密 |
| `/var/lib/sovrel/state` | 更新记录和日志 |
| `sovrel.service` | Sovrel，以 `sovrel` 用户运行，由 systemd 隔离 |
| `sovrel-backup.timer` | 每日备份 |
| `postgresql@18-main` | PostgreSQL 18（或你换到的版本，见下文），只能通过本地套接字访问，无需密码 |
| `caddy.service` 或 `sovrel-cloudflared.service` | HTTPS（如果你选择了） |

## 日常命令

IT 页面（Admin → IT，**Host commands**）也会显示这些命令，并带有复制按钮。

| 要… | 运行 |
|---|---|
| 查看正在运行的内容 | `sudo sovrel status` |
| 检查整个安装 | `sudo sovrel doctor` |
| 阅读 Sovrel 的日志 | `sudo sovrel logs -n 200`（持续跟踪：`-f`） |
| 阅读其他日志 | `sudo sovrel logs --backup`、`--update`、`--tunnel` 或 `--caddy` |
| 立即备份 | `sudo sovrel backup` |
| 列出备份 | `sudo sovrel restore` |
| 查看本地管理员账号 | `sudo sovrel admin status`（[本地管理员](Local-Admin.md)） |
| 清除某个管理员的第二因素 | `sudo sovrel mfa-reset "Character Name"` |

每个命令都可以用 `--help` 查看说明。

## 更新

```bash
sudo sovrel update
```

它会找到最新版本，检查签名，并在开始前询问你。然后它会备份、停止 Sovrel、更新数据库、切换到新版本并等待它响应。如果新版本无法启动，它会在同一次运行中自动恢复数据库和旧版本，并说明原因。`sudo sovrel update --check` 会显示更新将做什么，但不做任何改动。

**如果更新因重启或终端关闭而中断**，请再次运行 `sudo sovrel update`，它会完成更新；`sudo sovrel rollback` 则会撤销更新。

**撤销更新：** `sudo sovrel rollback`。如果那次更新没有改动数据库，旧版本会直接重新启动，不会丢失任何东西。如果改动了，会恢复更新前刚做的那份备份，之后写入的内容都会丢失；在询问你之前，它会告诉你那是多久以前。它需要备份私钥：用 `--key-file` 提供，或者按提示粘贴。

**自动更新：**

```bash
sudo sovrel update policy patch --window 03:00-05:00
```

`patch` 只接受补丁版本（0.7.0 到 0.7.1），`all` 接受所有版本，`off` 关闭自动更新。时间窗口使用 UTC。一个每小时运行的定时器负责检查，从你第一次手动更新之后开始。需要手动步骤的版本永远不会自动安装；Sovrel 会改为通知你的 Discord 频道（`/etc/sovrel/backup.env` 中的 `OPS_DISCORD_WEBHOOK`）。

在此安装上更新失败的版本，或你已回滚的版本，不会再次自动安装。下一个版本会照常安装，你也可以手动运行更新。

设置好之后，可以在 **系统管理 → IT 运维** 中关闭和重新开启（[方法](Server-Health.md#automatic-updates)）。

## 备份

每天运行一次备份（除非你选了别的时间，否则在 UTC 03:00），用你的备份密钥加密，最近 14 天的备份保存在 `/var/lib/sovrel/backups`。IT 页面会显示最新的一份。

**服务器以外的副本：** 填写 `/etc/sovrel/backup.env` 中的四行 `BACKUP_S3_*`（任何兼容 S3 的存储：Cloudflare R2、Backblaze B2、MinIO、AWS S3），然后运行 `sudo sovrel backup` 并查看 `sudo sovrel logs --backup`。

**恢复备份：**

```bash
sudo sovrel restore                       # list them
sudo sovrel restore <file>.dump.age --key-file /path/to/backup.key
```

它会先备份当前的数据库，再用备份替换它，把它更新到正在运行的版本，然后重新启动 Sovrel。关于密钥的更多内容：[密钥](Keys.md)。

## PostgreSQL 版本

新安装使用 PostgreSQL 18。要换到 Sovrel 支持的更新版本（19）：

```bash
sudo sovrel upgrade postgres --check   # 显示将要做什么
sudo sovrel upgrade postgres
```

复制期间 Sovrel 无法访问，大多数站点约一分钟。它先备份，再把数据库复制到旧版本旁边的新版本中，
在切换之前逐行比较每张表。只要有任何不同，或 Sovrel 在新版本上不健康，它就会在旧版本上重新启动，
一切照旧。旧版本 `conf.d` 文件夹中的设置会被带过去；对其 `postgresql.conf` 的其他修改会列出来，
供你重新添加。

旧版本会保留并停止运行，以便回退：

| 要… | 运行 |
|---|---|
| 回到旧版本，并保留此后写入的所有内容 | `sudo sovrel upgrade postgres --rollback` |
| 删除旧版本并释放其磁盘空间 | `sudo sovrel upgrade postgres --forget-old` |
| 完成一次被中断的运行 | `sudo sovrel upgrade postgres --resume` |
| 撤销一次被中断的运行 | `sudo sovrel upgrade postgres --abort` |

在被中断的运行完成或撤销之前，`update`、`rollback`、`restore`、`backup` 和 `setup` 不会启动。

## 修改设置

地址、飞行员通过 HTTPS 访问的方式、本地端口或 EVE 应用，都可以在已安装的 Sovrel 上用一条命令修改：

```bash
sudo sovrel setup --public-url https://auth.example.com
```

选项与安装时相同（`--https`、`--port`、`--eve-client-id` 等）。所有依赖该设置的内容都会随之更改：Sovrel 的监听端口、Caddy 或隧道及其 DNS 记录，以及各项服务。Setup 会先显示将要更改的内容并征求确认，最后列出只有你能做的事，例如 EVE 应用的回调 URL。

其他设置：编辑 `/etc/sovrel/sovrel.env`（设置项见[配置](Configuration.md)），然后运行 `sudo systemctl restart sovrel`。密钥是 `/etc/sovrel/credentials/` 中的文件，每个密钥一个文件；修改后同样重启。如果你选择了 Cloudflare Tunnel 但没有提供令牌，之后可以用 `sudo sovrel setup --tunnel-token <token>` 提供。隐私政策页面上的网站运营者及其联系方式是同一文件中的 `SITE_OPERATOR` 和 `SITE_CONTACT`。

## 从 Docker 迁移

两种安装使用相同的数据库、备份格式和保险库密钥，所以迁移就是一次备份加一次恢复。迁移目标必须是新服务器：setup 会拒绝在已经用 Docker 运行 Sovrel 的服务器上安装。

**我们还没有测试过完整的迁移，** 只在每种安装上分别测试过备份和恢复。在新服务器正常运行之前，请保留 Docker 服务器和它的备份。

在 Docker 服务器上，进入安装目录：

1. 停止 Sovrel，确保备份之后不再写入数据：`docker compose stop sovrel`。
2. 备份：`docker compose exec backup sh /usr/local/bin/backup.sh now`。`./backups` 中最新的文件就是这份备份。
3. 把这个文件复制到新服务器，并记下 `.env` 中的 `VAULT_MASTER_KEYS` 一行。你还需要安装时保存的备份私钥。

在新服务器上：

4. 用[上面的命令](#install)安装，使用相同的公开地址、相同的 EVE 应用和相同的访问方式。如果用 Cloudflare Tunnel，先不要给 setup 令牌（见第 7 步）。
5. 用旧的保险库密钥替换新的，这样备份中的 ESI 令牌才能被读取：

    ```bash
    sudo systemctl stop sovrel
    sudo sh -c 'umask 077; printf "%s" "<the VAULT_MASTER_KEYS value>" > /etc/sovrel/credentials/vault-master-keys'
    ```

6. 恢复备份。这会重新启动 Sovrel：

    ```bash
    sudo cp <file>.dump.age /var/lib/sovrel/backups/
    sudo sovrel restore <file>.dump.age --key-file /path/to/backup.key
    ```

7. 把 DNS 指向新服务器。如果用 Cloudflare Tunnel，先停止旧的连接器（`docker compose stop cloudflared`），然后在新服务器上用同一个连接器令牌运行 `sudo sovrel setup --tunnel-token <token>`。
8. 登录并检查 Admin → IT。在确认一切正常之前，保留已停止的 Docker 安装。

## 出问题时

先运行 `sudo sovrel doctor`：它会检查服务、设置及其权限、健康状态、最新备份、时钟和剩余磁盘空间，并为每个问题说明该怎么做。然后查看日志（`sudo sovrel logs`）和[故障排除](Troubleshooting.md)。寻求帮助时，请说明这是不用 Docker 的 Linux 安装，并附上 `sudo sovrel status` 的输出。
