<!-- SPDX-FileCopyrightText: 2026 Thrainkrilleve -->
<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<!-- Windows.md 的简体中文译文（草稿，尚未经母语者审校）。修改 Windows.md 时请同步更新此页。 -->

# 不用 Docker 的 Windows（预览版）

Sovrel 也可以作为服务直接运行在 Windows 上，完全不用 Docker。一条命令就会安装 Sovrel、PostgreSQL 18、每日加密备份和 HTTPS（Caddy 或 Cloudflare Tunnel），最后得到一个可用的登录页面。

**这是预览版。** Docker Compose（[安装](Installation.md)）仍然是默认、测试最充分的运行方式。如果你的服务器运行 Windows，又不想在上面装 Docker，可以选择不用 Docker 的 Windows。两种方式使用相同的数据库、备份和密钥，所以可以[从一种迁移到另一种](#moving-from-docker)。

## 开始之前

- **64 位（x64）的 Windows Server 2022 或 2025。** 我们只测试过这两种。安装程序也能在 Windows 11 和 Windows 10 22H2 上运行，但没有人在上面测试过 Sovrel，所以不要依赖它。ARM 版 Windows 不能用。其余[要求](Requirements.md)（内存、网络）与 Docker 相同。setup 需要系统盘有 3 GB 可用空间；考虑到数据库和备份，最好从 20 GB 起步。
- **管理员账户。** setup 会添加程序、服务，使用 Caddy 时还会添加防火墙规则。
- **不能是已经在 Docker 中运行 Sovrel 的电脑。** 要迁移，请参见[从 Docker 迁移](#moving-from-docker)。
- **一个 EVE 应用，** 按[安装，第 1 步](Installation.md#1-register-an-eve-application)创建。准备好它的 Client ID 和 Secret Key。
- **飞行员如何访问：** Cloudflare Tunnel（域名在 Cloudflare 上，不用开放端口）、Caddy（开放 80 和 443 端口，DNS 指向服务器）、你已有的代理，或者不设地址，只在服务器上试用。
- **一台一直开着的服务器。** 只有 Windows 在运行时才能访问 Sovrel，所以不要让它进入睡眠。

## 安装

右键点击“开始”，选择**终端（管理员）**或 **Windows PowerShell（管理员）**，然后运行：

```powershell
irm https://github.com/Thrainkrilleve/Sovrel/releases/latest/download/install.ps1 | iex
```

想先阅读脚本：

```powershell
irm https://github.com/Thrainkrilleve/Sovrel/releases/latest/download/install.ps1 -OutFile install.ps1
notepad install.ps1
powershell -ExecutionPolicy Bypass -File install.ps1
```

脚本会检查这台电脑，下载适合它的最新版本，并与该版本已签名的文件列表核对。如果装有 [`cosign`](https://docs.sigstore.dev/cosign/system_config/installation/)，还会检查签名；设置 `$env:SOVREL_REQUIRE_SIGNATURE = '1'` 后，没有 `cosign` 就会停止。然后它会启动 `sovrel setup`，后者会：

1. **在终端里提问：** 公开地址、EVE 应用，以及飞行员如何访问 Sovrel。`sovrel setup --web` 则改为在服务器自己的浏览器页面上提问。
2. **显示计划：** 将要添加的每个程序、文件、服务和防火墙规则。在你同意之前不会改动任何东西。
3. **安装并启动**所有组件，进行第一次备份，并检查结果。PostgreSQL 耗时最长，需要几分钟。
4. **显示备份私钥，仅一次。** 备份用它加密，服务器不会保留它。请现在就把它存入密码管理器或服务器以外的地方：没有它，任何备份都无法恢复。
5. **显示设置链接。** 打开它并用 EVE 登录：该角色将成为超级管理员。链接只能使用一次。

脚本化安装不需要回答问题。每个问题都有对应的选项（`sovrel setup --help`）：

```powershell
$env:EVE_CLIENT_ID = '...'
$env:EVE_CLIENT_SECRET = '...'
irm https://github.com/Thrainkrilleve/Sovrel/releases/latest/download/install.ps1 -OutFile install.ps1
powershell -ExecutionPolicy Bypass -File install.ps1 --public-url https://auth.example.com --https caddy --yes
```

**服务器上已经有 PostgreSQL 18？** setup 可以把 Sovrel 的数据库加进去。请先把它的 `postgres` 用户的密码放进 `$env:SOVREL_POSTGRES_PASSWORD`。这个服务器的更新仍由你负责。

以后再次运行 `sovrel setup` 会修复安装：它会恢复缺失或被改动的服务、文件夹和权限，并且不提任何问题。

### 如果 Windows 对 Sovrel 发出警告

Sovrel 的 Windows 程序目前还没有代码签名。如果你在浏览器里下载 zip 并自己启动 `sovrel.exe`，SmartScreen 可能会显示 **Windows 已保护你的电脑**，一些杀毒软件也会怀疑新的、未签名的程序。使用上面的安装命令时，通常不会出现 SmartScreen 警告。

这个警告表示 Windows 不认识发布者，而不是发现了什么问题。能证明文件确实来自我们的，是该版本的 `SHA256SUMS`，它由 Sovrel 的发布流程签名。安装脚本会用它核对下载的文件。要自己检查 zip：

```powershell
Get-FileHash sovrel-<release>-windows-x64.zip
```

得到的哈希必须与[发布页面](https://github.com/Thrainkrilleve/Sovrel/releases)上 `SHA256SUMS` 中该文件的哈希一致。如果一致，选择**更多信息**，再选择**仍要运行**。如果不一致，请删除文件并[告诉我们](Getting-Help.md)。不要为了 Sovrel 关闭 SmartScreen 或杀毒软件。

## 各部分的位置

| | |
|---|---|
| `C:\Program Files\Sovrel\releases\<version>` | 磁盘上的版本（正在运行的和前一个） |
| `C:\Program Files\Sovrel\current` | 指向正在运行的版本，并在系统 `PATH` 中 |
| `C:\Program Files\Sovrel\components` | Caddy 或 `cloudflared`（如果你选择了） |
| `C:\ProgramData\Sovrel\sovrel.env` | 设置（[配置](Configuration.md)） |
| `C:\ProgramData\Sovrel\credentials\` | 机密：保管库密钥、EVE Secret Key、数据库密码、设置链接的令牌 |
| `C:\ProgramData\Sovrel\backup.env` | 备份的设置，包括站外副本 |
| `C:\ProgramData\Sovrel\backups` | 每日备份，已加密 |
| `C:\ProgramData\Sovrel\logs` | 最近 14 天的日志 |
| `C:\ProgramData\Sovrel\state` | 更新记录 |
| `Sovrel` | 运行 Sovrel 的服务，以权限很少的 `LocalService` 身份运行 |
| `SovrelBackup` | 进行每日备份的服务 |
| `postgresql-x64-18` | PostgreSQL 18（或你升级到的版本，见下文），只能从本机访问 |
| `SovrelCaddy` 或 `SovrelTunnel` | 提供 HTTPS 的服务（如果你选择了） |

只有管理员、Windows 本身，以及需要某个文件的那个服务，才能读取设置、机密、备份和日志。

## 日常命令

请在**以管理员身份**打开的 PowerShell 中运行。IT 页面（Admin → IT，**Host commands**）也会显示这些命令，并带有复制按钮。

| 目的 | 运行 |
|---|---|
| 查看正在运行什么 | `sovrel status` |
| 检查整个安装 | `sovrel doctor` |
| 查看 Sovrel 的日志 | `sovrel logs -n 200`（持续跟踪：`-f`） |
| 查看其他日志 | `sovrel logs --backup`、`--update`、`--tunnel` 或 `--caddy` |
| 立即备份 | `sovrel backup` |
| 列出备份 | `sovrel restore` |
| 重启 Sovrel | `Restart-Service Sovrel` |
| 查看本地管理员账户 | `sovrel admin status`（[本地管理员](Local-Admin.md)） |
| 清除管理员的第二因素 | `sovrel mfa-reset "Character Name"` |
| 查看 PostgreSQL、Caddy 和 `cloudflared` 的版本 | `sovrel components`（[见下文](#postgresql-caddy-and-cloudflared)） |
| 升级到更新的 PostgreSQL | `sovrel upgrade postgres`（[见下文](#postgresql-versions)） |

每条命令都可以用 `--help` 查看说明。如果 PowerShell 不认识 `sovrel`，请打开一个新窗口：`PATH` 是在打开窗口时读取的。

## 更新

```powershell
sovrel update
```

它会找到最新版本，检查签名，并在开始前询问。然后备份、停止 Sovrel、更新数据库、切换到新版本，并等待它响应。如果新版本无法启动，它会在同一次运行中自动恢复数据库和旧版本，并说明原因。`sovrel update --check` 显示更新会做什么，不改动任何东西。

**如果更新因重启或终端关闭而中断**，请再次运行 `sovrel update`，它会完成更新；`sovrel rollback` 则会撤销更新。

**撤销更新：** `sovrel rollback`。如果更新没有改动数据库，只需重新启动旧版本，不会丢失任何内容。如果改动了，就会恢复更新前刚做的备份，此后写入的内容都会丢失；它会在询问之前告诉你那是多久以前。它需要备份私钥：用 `--key-file` 指定，或按提示粘贴。

**自动更新：**

```powershell
sovrel update policy patch --window 03:00-05:00
```

`patch` 只安装补丁版本（0.7.0 到 0.7.1），`all` 安装每个版本，`off` 关闭自动更新。时间段使用 UTC。任务计划程序中的一个任务（`\Sovrel\Update`）每小时检查一次，从你第一次手动更新之后开始。需要手动步骤的版本绝不会自动安装；Sovrel 会改为通知你的 Discord 频道（`C:\ProgramData\Sovrel\backup.env` 中的 `OPS_DISCORD_WEBHOOK`）。

在此安装上更新失败的版本，或你已回滚的版本，不会再次自动安装。下一个版本会照常安装，你也可以手动运行更新。

设置好之后，可以在 **系统管理 → IT 运维** 中关闭和重新开启（[方法](Server-Health.md#automatic-updates)）。

Windows 本身仍由 Windows 更新负责。重启之后，Sovrel 的服务会自行启动，不需要有人登录。

### PostgreSQL、Caddy 和 cloudflared

Windows 没有能让它们保持最新的软件包管理器，所以由 Sovrel 来做。每个版本都会写明测试时使用的版本，`sovrel update` 完成后会把它们更新到这些版本。不更新 Sovrel 时也可以单独进行：

```powershell
sovrel components          # 已安装的版本，以及此版本测试时使用的版本
sovrel components update
```

更新 PostgreSQL 18 的小版本时会先备份，Sovrel 会停止几分钟。如果新的 Caddy 或 `cloudflared` 无法持续运行，就会换回之前的版本。在安装 Sovrel 之前就已存在的 PostgreSQL 不会被改动。

## 备份

备份每天运行（默认 03:00 UTC，除非你选择了其他时间），用你的备份密钥加密，最近 14 天的备份保存在 `C:\ProgramData\Sovrel\backups`。IT 页面会显示最新的一个。

**服务器以外的副本：** 填写 `C:\ProgramData\Sovrel\backup.env` 中的四行 `BACKUP_S3_*`（任何兼容 S3 的存储：Cloudflare R2、Backblaze B2、MinIO、AWS S3），然后运行 `Restart-Service SovrelBackup` 和 `sovrel backup`，并查看 `sovrel logs --backup`。

**恢复备份：**

```powershell
sovrel restore                       # 列出备份
sovrel restore <file>.dump.age --key-file C:\path\to\backup.key
```

它会先备份当前的数据库，再用备份替换它，将其更新到正在运行的版本，然后重新启动 Sovrel。关于密钥的更多内容：[密钥](Keys.md)。

## PostgreSQL 版本

新安装使用 PostgreSQL 18。要升级到 Sovrel 支持的更新版本（19）：

```powershell
sovrel upgrade postgres --check   # 会做什么
sovrel upgrade postgres
```

它会把新版本安装在旧版本旁边。在此期间 Sovrel 会停止，大多数站点只需几分钟。它会先备份，然后复制数据库，并在切换之前逐行比较每个表。如果有任何差异，或者 Sovrel 在新版本上不正常，它就会在未改动的旧版本上重新启动。你对旧版本 `postgresql.conf` 的改动会列出来，供你重新添加。这只适用于由 Sovrel 的 setup 安装、且不含其他数据库的 PostgreSQL。

旧版本会保留并处于停止状态，以便你退回：

| 目的 | 运行 |
|---|---|
| 退回旧版本，并保留此后写入的所有内容 | `sovrel upgrade postgres --rollback` |
| 删除旧版本并释放磁盘空间 | `sovrel upgrade postgres --forget-old` |
| 完成被中断的运行 | `sovrel upgrade postgres --resume` |
| 撤销被中断的运行 | `sovrel upgrade postgres --abort` |

在被中断的运行完成或撤销之前，`update`、`rollback`、`restore`、`backup` 和 `setup` 都会拒绝启动。

## 更改设置

地址、飞行员通过 HTTPS 访问的方式、本地端口或 EVE 应用，都可以在已安装的 Sovrel 上用一条命令修改：

```powershell
sovrel setup --public-url https://auth.example.com
```

选项与安装时相同（`--https`、`--port`、`--eve-client-id` 等）。所有依赖该设置的内容都会随之更改：Sovrel 的监听端口、Caddy 或隧道及其 DNS 记录，以及各项服务。Setup 会先显示将要更改的内容并征求确认，最后列出只有你能做的事，例如 EVE 应用的回调 URL。

其他设置：用以管理员身份启动的编辑器打开 `C:\ProgramData\Sovrel\sovrel.env`（设置项见[配置](Configuration.md)），然后运行 `Restart-Service Sovrel`。机密是 `C:\ProgramData\Sovrel\credentials\sovrel\` 中的文件，每个机密一个；更改后用同样的方式重启。如果你选择了 Cloudflare Tunnel 但没有提供令牌，以后可以用 `sovrel setup --tunnel-token <token>` 提供。隐私页面上的站点运营者及其联系方式，是同一文件中的 `SITE_OPERATOR` 和 `SITE_CONTACT`。

## 从 Docker 迁移

两种安装使用相同的数据库、备份格式和保管库密钥，所以迁移就是一次备份加一次恢复。需要迁移到另一台电脑：如果 Sovrel 已在那台电脑的 Docker 中运行，setup 会拒绝。

**我们还没有测试过完整的迁移，** 只在每种安装上分别测试过备份和恢复。在新服务器正常运行之前，请保留 Docker 服务器和它的备份。

在 Docker 服务器的安装文件夹中：

1. 停止 Sovrel，使备份之后不再写入：`docker compose stop sovrel`。
2. 备份：`docker compose exec backup sh /usr/local/bin/backup.sh now`。`./backups` 中最新的文件就是它。
3. 把该文件复制到新电脑，并记下 `.env` 中的 `VAULT_MASTER_KEYS` 一行。你还需要安装时保存的备份私钥。

在新电脑上，在以管理员身份打开的 PowerShell 中：

4. 用[上面的命令](#install)安装，使用相同的公开地址、相同的 EVE 应用和相同的访问方式。如果使用 Cloudflare Tunnel，先不要向 setup 提供令牌（第 7 步）。
5. 用旧的保管库密钥替换新的，这样才能读取备份中的 ESI 令牌：

    ```powershell
    Stop-Service Sovrel
    Set-Content C:\ProgramData\Sovrel\credentials\sovrel\vault-master-keys '<the VAULT_MASTER_KEYS value>' -NoNewline -Encoding ascii
    ```

6. 恢复备份。这会重新启动 Sovrel：

    ```powershell
    Copy-Item <file>.dump.age C:\ProgramData\Sovrel\backups\
    sovrel restore <file>.dump.age --key-file C:\path\to\backup.key
    ```

7. 把 DNS 指向新电脑。如果使用 Cloudflare Tunnel，请停止旧的连接器（`docker compose stop cloudflared`），并在新电脑上用同一个连接器令牌运行 `sovrel setup --tunnel-token <token>`。
8. 登录并查看 Admin → IT。在确认无误之前，保留已停止的 Docker 安装。

## 移除 Sovrel

`sovrel service remove` 会移除 Sovrel 的服务、计划任务和防火墙规则。你的数据仍保留在 `C:\ProgramData\Sovrel` 和 PostgreSQL 中，运行 `sovrel setup` 可以恢复安装。

要彻底移除一切，请在 Windows 设置 → 应用中卸载 PostgreSQL（前提是没有其他程序在用它），然后删除 `C:\Program Files\Sovrel` 和 `C:\ProgramData\Sovrel`。这台电脑上的备份和保管库密钥也会一并删除。PostgreSQL 的卸载程序会在 `C:\Program Files\PostgreSQL` 中留下数据文件夹，需要你自己删除。

## 出现问题时

先运行 `sovrel doctor`：它会检查服务、设置及其权限、运行状况、最新备份、时钟和可用磁盘空间，并说明每个问题该如何处理。然后查看日志（`sovrel logs`）和[故障排除](Troubleshooting.md)。无法启动的服务也会在事件查看器的“Windows 日志 → 应用程序”中留下记录。寻求帮助时，请说明这是不用 Docker 的 Windows 安装，并附上 `sovrel status` 的输出。
