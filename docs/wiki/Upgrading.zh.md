<!-- Upgrading.md 的译文。草稿，未经母语者审阅。 -->

# 升级

把一套安装升级到新的 Sovrel 发布版。

**不用 Docker 时**，在 [Linux](Linux.md#updates) 上运行 `sudo sovrel update`，在 [Windows](Windows.md#updates) 上运行
`sovrel update`。那两页也说明了如何撤销更新和开启自动更新。本页针对 Docker。

## 升级

先阅读[发布页面](https://github.com/Thrainkrilleve/Sovrel/releases)上的发布说明。然后在安装程序
写入的文件夹中，用与安装时相同的命令启动最新的安装程序：

```bash
docker run --rm -it --pull always -p 127.0.0.1:9000:9000 -v "${PWD}:/work" -v /var/run/docker.sock:/var/run/docker.sock ghcr.io/thrainkrilleve/sovrel-installer:latest
```

选择**更新**（在菜单中或浏览器页面上）。它会显示将要发生的变化，询问每个需要你填写值的新设置，
然后：

1. 检查每个新的 Sovrel 镜像都由 Sovrel 发布工作流签名，在任何更改之前拒绝未签名的镜像；
2. 下载新镜像；
3. 进行一次备份，如已配置则同时生成异地副本；
4. 在安装程序内部为数据库生成回滚副本，用仅供本次更新使用、只保存在内存中的密钥加密。更新结束
   时两者都会被删除；
5. 写入新的 `docker-compose.yml`（旧文件变为 `docker-compose.yml.bak`），并把新设置添加到
   `.env`；
6. 启动新版本，只重建镜像发生变化的服务，并等待每个服务变为健康；
7. 如果有任何失败，恢复 `docker-compose.yml` 和 `.env`；如果新的数据库更改已经执行，则从回滚
   副本恢复数据库，并重新启动旧版本。

如果更新因重启或终端关闭而中途中断，请再次运行 `update`：它会说明情况并完成更新。`rollback` 则会回到旧版本。

结果会写入文件夹中的 `updates.log`，如果设置了 `OPS_DISCORD_WEBHOOK`，还会发送到运维 Discord
webhook。然后检查 **Admin → IT**。

没有终端时，同样的操作只需一条命令：`update --check` 查看将要发生的变化，`update --yes` 执行
更新。新的必填设置通过 `-e 名称=值` 提供，`--keep-image yes|no` 回答关于 `SOVREL_IMAGE` 的
问题。

在以下情况下，更新会停止且不做任何更改：

- 发布说明中的手动步骤适用（安装程序会显示），
- 新版本将 PostgreSQL 升级到新的主版本（这需要转储和恢复），
- 该安装没有备份密钥（先选择**设置备份密钥**），
- 该文件夹是 git 检出（见下文）。

**继续使用同一个文件夹。** 数据库卷在任何文件夹中都能找到，因为项目名称是固定的
（`name: sovrel`）。但备份会存放在 compose 文件旁边的 `./backups` 中，除非 `BACKUP_DIR` 另有
设置。换到新文件夹，旧备份会被留在原处，IT 页面也不会显示任何备份。

**随时先检查。** 菜单或页面上的**检查此安装**（命令为 `doctor`）会检查设置、服务、地址、磁盘空间、
备份、时钟和镜像签名，并对每个问题说明该怎么做。`start` 会自己运行设置检查，有失败项时不会启动。

### 撤销更新

已完成但有问题的更新，可以用菜单或页面上的**撤销上次更新**撤销，或运行 `rollback`
（`rollback --check` 只说明会做什么）。每次完成的更新都会在安装文件夹的 `.sovrel/` 中保留所离开版本的
文件，以及第 3 步备份的名称。回滚会：

1. 检查旧版本的镜像已签名；
2. 如果更新改动了数据库，就在先备份当前数据库之后恢复第 3 步的备份。**更新之后写入的所有内容都会丢失**，
   回滚会要求输入备份密钥（或 `-e BACKUP_KEY`），并先说明更新是多久之前的。没有改动数据库的更新在撤销时
   不会动数据库，不会丢失任何内容；
3. 放回旧的 `docker-compose.yml` 和 `.env`；
4. 启动旧版本。任何一步失败，都会放回并启动较新的版本。

只能撤销最后一次更新，且只能一次。它会记入 `updates.log`，发送到 Discord，并显示在 **Admin → IT**。

### 自动更新

除非你打开，否则是关闭的。菜单中的**自动更新**，或：

```bash
docker run --rm -it -v "${PWD}:/work" -v /var/run/docker.sock:/var/run/docker.sock \
  ghcr.io/thrainkrilleve/sovrel-installer:latest update policy patch --window 03:00-05:00
```

- `off`：由你手动更新。有新版本时 Admin → IT 会提示。
- `patch`：只更新补丁版本（0.7.0 到 0.7.1）。更大的版本等你处理。
- `all`：每个版本。

`--window` 指定允许更新的时间段，24 小时制，UTC；不设置则一发现新版本就更新。设置保存在 `.env`
（`UPDATE_POLICY`、`UPDATE_WINDOW`）。

容器无法在所在的电脑上添加计划任务，因此安装程序把它写进安装文件夹，并给出一条开启它的命令：Linux 上是
systemd 定时器（`sovrel-update.service` 和 `sovrel-update.timer`，没有 systemd 时用一行 cron），
Windows 上是任务计划程序的任务（`sovrel-update.cmd`）。它每小时运行一次，在时间段之外什么也不做。

每次运行都会下载最新的安装程序，并按 Sovrel 发布工作流核对其签名，然后才交给它执行。更新与手动更新相同，
包含备份、健康检查和回滚。需要人来决定时它不会运行：发布说明中的手动步骤、新的必填设置、新的 PostgreSQL
主版本，或 `.env` 中设置了 `SOVREL_IMAGE`。这时它会在 Discord 上提示一次，然后等你处理。此安装必须先手动
完成一次更新，自动更新才会开始。

在此安装上更新失败的版本，或你已回滚的版本，不会再次自动安装。下一个版本会照常安装，你也可以手动运行更新。

设置好之后，可以在 **系统管理 → IT 运维** 中关闭和重新开启（[方法](Server-Health.md#automatic-updates)）。要彻底移除：运行 `update policy off`，并用它给出的命令删除计划任务。

### 手动操作

更新所执行的步骤，不含其检查和回滚：

1. 进行备份：

    ```bash
    docker compose exec backup backup.sh now
    ```

2. 用新版本的安装程序运行 `upgrade`。它会写入新的 `docker-compose.yml`，列出每个新设置，并询问
   需要填写值的设置：

    ```bash
    docker run --rm -it -v "${PWD}:/work" ghcr.io/thrainkrilleve/sovrel-installer:<release> upgrade
    ```

3. 拉取并启动：

    ```bash
    docker compose pull
    docker compose up -d
    ```

### 作为 git 检出的安装

在有安装程序之前，安装是仓库的一个克隆。你可以继续用 git 更新：

```bash
git pull            # or: git fetch --tags && git checkout <release>
docker compose up -d --build
```

也可以改用安装程序。`upgrade` 拒绝在检出目录中运行，因为覆盖受跟踪的 `docker-compose.yml` 会让下一次 `git pull` 失败。迁移步骤：

1. 做一次备份（上面的第 1 步）。
2. 新建一个空文件夹，把 `.env` 复制进去。如果检出目录中有 `docker-compose.override.yml`，也一起复制。
3. 在新的 `.env` 中添加 `BACKUP_DIR=`，值为检出目录中 `backups` 文件夹的完整路径，这样旧备份会继续使用。
4. 在新文件夹中执行上面的第 2 和第 3 步。之后不要再在检出目录中运行 `docker compose` 命令。

构建 Sovrel 的 `docker-compose.override.yml` 需要为 `sovrel` 和 `migrate` 各写一行单独的 `image:`（[安装](Installation.md#building-sovrel-yourself)）。

> **绝不要编辑 `migrations/` 中的文件**。Sovrel 会逐字节地把每个文件与已经应用的内容比对。发布镜像自带一份副本，
> 所以只有用修改过的代码构建的镜像才会遇到这个问题。见
> [故障排除 → migration was modified](Troubleshooting.md#migration--was-previously-applied-but-has-been-modified)。

### 升级到 0.7.0

从 0.6.x 升级：按上面的步骤运行更新。除非符合下面某一条，否则不需要手动做任何事：

- **你自己构建 Sovrel。** 在你的 `docker-compose.override.yml` 里，给 `migrate` 写上与 `sovrel` 相同的镜像（[安装](Installation.md#building-sovrel-yourself)）。
- **你使用内置的 Caddy。** 它的域名现在取自 `PUBLIC_URL`；`SOVREL_DOMAIN` 不再使用。
- **你的 `.env` 设置了 `CONSENT_POLICY_VERSION`。** 可以删掉这一行。较旧的版本号不再生效。

飞行员共享的内容现在会一直保持共享，直到本人关闭：对于共享了你所批准类别的所有成员，已连接的应用和已安装的插件都可以使用这些类别。飞行员已撤销或停止的内容保持关闭。

从 0.5.x 升级：还要做下面的步骤。

### 升级到 0.6.0、0.6.1、0.6.5、0.6.6、0.6.7 和 0.6.8

从 0.5.x（0.5.1 或 0.5.0）升级到 0.6.0、0.6.1、0.6.5、0.6.6、0.6.7 或 0.6.8。没有单独的 PostgreSQL 升级步骤。先做上面的步骤，再做这些。

1. **备份密钥，在 `docker compose up` 之前。** 按[备份](Backups.md#a-new-backup-key)设置 `BACKUP_AGE_RECIPIENT`。没设置之前，每次备份都会故意失败。没有明文退路。私钥放在密码管理器里，不要留在服务器上，也不要放进备份服务的环境。它不是 `VAULT_MASTER_KEYS`。
2. **重新构建备份镜像。** `docker compose pull` 不会更新它。这个镜像在服务器上构建，不在已签名的 Sovrel 镜像里。接收者写入 `.env` 之后：

    ```bash
    docker compose up -d --build backup
    ```

    如果同一步要重建整个服务栈，改用 `docker compose up -d --build`。然后运行 `docker compose exec backup sh /usr/local/bin/backup.sh now`，确认有 `sovrel-….dump.age` 文件。Admin → IT 应显示备份已加密。
3. **变了什么。**
    - 备份用 age 加密。可选的 S3 兼容副本（包括 Cloudflare R2）只上传加密文件。
    - Admin → IT 增加构建行（版本、提交，以及是否为已签名的发布镜像）、隧道连接器的连接数、**Recent IT actions**、备份磁盘剩余空间，以及最近一次备份是否已加密并复制到站外。
    - `docker-compose.yml` 指向 `ghcr.io/thrainkrilleve/sovrel:v0.6.8`，本地构建的连接器镜像是 `ghcr.io/thrainkrilleve/sovrel-cloudflared:v0.6.8`。
    - 公开发布的构建没有启用任何 Background Checks 规则，所以在管理员添加之前，报告一直是空的。在系统管理 → 背景审查 → 规则里编写规则，或加入可选的起始包。起始包在你启用之前保持关闭。规则包以 JSON 导入和导出。阈值在该页设置。
    - 从 Alliance Auth 导入时，还会带上黑名单条目、舰队与 PAP、装配、SRP 和 Buyback 项目设置。
