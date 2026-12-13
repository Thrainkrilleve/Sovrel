<!-- Upgrading.md 的译文。草稿，未经母语者审阅。 -->

# 升级

把一套安装升级到新的 Sovrel 发布版。

## 升级

三条命令，在安装程序写入的文件夹中运行。先阅读[版本发布页面](https://github.com/Thrainkrilleve/Sovrel/releases)上的发布说明。

1. 做一次备份：

    ```bash
    docker compose exec backup backup.sh now
    ```

2. 用 `upgrade` 运行新版本的安装程序（bash 和 PowerShell 中是同一行）：

    ```bash
    docker run --rm -it -v "${PWD}:/work" ghcr.io/thrainkrilleve/sovrel-installer:<release> upgrade
    ```

    它会写入新的 `docker-compose.yml`（旧文件变成 `docker-compose.yml.bak`），并列出每一项新设置及其用途。
    对需要你填写值的新设置，它会询问。如果 `.env` 设置了 `SOVREL_IMAGE`，它会询问是否保留，因为旧的固定值会让
    Sovrel 停留在旧版本。在没有备份密钥的安装上，它会提议生成一个。

3. 拉取并启动：

    ```bash
    docker compose pull
    docker compose up -d
    ```

新版本启动时会应用数据库变更（`docker compose logs sovrel` 中出现“migrations verified”）。然后检查**系统管理 → IT 运维**。

**继续使用同一个文件夹。** 数据库卷在任何文件夹中都能找到，因为项目名是固定的（`name: sovrel`）。但备份会写到 compose
文件旁边的 `./backups`，除非 `BACKUP_DIR` 另有指定。换到新文件夹后，旧备份会被留在原处，IT 页面也不会显示任何备份。

**要回滚，** 恢复第 1 步的备份，并用 `upgrade` 运行上一个版本的安装程序。较新的数据库变更不会被自动撤销，
所以备份是唯一的回退途径。

这是权宜之计。这里没有任何步骤会在升级后检查健康状态或自动回滚。那将由服务器上的 `sovrel update` 命令负责，它会替你执行这些步骤。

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

构建 Sovrel 的 `docker-compose.override.yml` 需要单独的 `image:` 行（[安装](Installation.md#building-sovrel-yourself)）。

> **绝不要编辑 `migrations/` 中的文件**。Sovrel 会逐字节地把每个文件与已经应用的内容比对。发布镜像自带一份副本，
> 所以只有用修改过的代码构建的镜像才会遇到这个问题。见
> [故障排除 → migration was modified](Troubleshooting.md#migration--was-previously-applied-but-has-been-modified)。

### 升级到 0.6.0 和 0.6.1

从 0.5.x（0.5.1 或 0.5.0）升级到 0.6.0 或 0.6.1。没有单独的 PostgreSQL 升级步骤。先做上面的步骤，再做这些。

1. **备份密钥，在 `docker compose up` 之前。** 按[备份](Backups.md#a-new-backup-key)设置 `BACKUP_AGE_RECIPIENT`。没设置之前，每次备份都会故意失败。没有明文退路。私钥放在密码管理器里，不要留在服务器上，也不要放进备份服务的环境。它不是 `VAULT_MASTER_KEYS`。
2. **重新构建备份镜像。** `docker compose pull` 不会更新它。这个镜像在服务器上构建，不在已签名的 Sovrel 镜像里。接收者写入 `.env` 之后：

    ```bash
    docker compose up -d --build backup
    ```

    如果同一步要重建整个服务栈，改用 `docker compose up -d --build`。然后运行 `docker compose exec backup sh /usr/local/bin/backup.sh now`，确认有 `sovrel-….dump.age` 文件。Admin → IT 应显示备份已加密。
3. **变了什么。**
    - 备份用 age 加密。可选的 S3 兼容副本（包括 Cloudflare R2）只上传加密文件。
    - Admin → IT 增加构建行（版本、提交，以及是否为已签名的发布镜像）、隧道连接器的连接数、**Recent IT actions**、备份磁盘剩余空间，以及最近一次备份是否已加密并复制到站外。
    - `docker-compose.yml` 指向 `ghcr.io/thrainkrilleve/sovrel:v0.6.1`，本地构建的连接器镜像是 `sovrel-cloudflared:0.6.1`。
    - 公开发布的构建没有启用任何 Background Checks 规则，所以在管理员添加之前，报告一直是空的。在系统管理 → 背景审查 → 规则里编写规则，或加入可选的起始包。起始包在你启用之前保持关闭。规则包以 JSON 导入和导出。阈值在该页设置。
    - 从 Alliance Auth 导入时，还会带上黑名单条目、舰队与 PAP、装配、SRP 和 Buyback 项目设置。
