<!-- Upgrading.md 的译文。草稿，未经母语者审阅。 -->

# 升级

把一套安装升级到新的 Sovrel 发布版。

## 升级

每次升级之前：

1. 阅读[版本发布页面](https://github.com/Thrainkrilleve/Sovrel/releases)上的发布说明，留意新的设置。
2. 备份数据库：`docker compose exec backup sh /usr/local/bin/backup.sh now`。
   会加密备份的版本在设置 `BACKUP_AGE_RECIPIENT` 之前会拒绝这一步。
   先做完（[备份](Backups.md#before-you-update-an-existing-install)），否则每晚的任务都会失败。没有明文退路。

然后检出新版本，让 compose 文件与镜像一致：

```bash
cd Sovrel
git fetch --tags
git checkout <release>       # the tag you're moving to, from the releases page
```

按照[安装，第 2 步](Installation.md#2-get-sovrel-and-check-the-image)用 `cosign verify` 验证新标签，把新的摘要写入
`.env` 中的 `SOVREL_IMAGE`，然后：

```bash
docker compose pull
docker compose up -d --build
```

如果使用内置的 Caddy，两条命令都要加上 `--profile caddy`。`--build` 会在这台机器上重新构建备份镜像。单独的 `docker compose up -d` 会沿用已有的 `sovrel-backup` 镜像，没有 `age` 的旧镜像之后每晚都会失败。只重建这个服务：`docker compose up -d --build backup`。同一个 `up` 也会在 `cloudflared` 版本变化时重新构建那个小镜像。

新版本启动时会自动应用数据库变更（`docker compose logs sovrel` 中出现“migrations verified”）。

要回滚，恢复升级前做的备份，并回到之前的版本（它的标签，以及 `SOVREL_IMAGE` 中它的摘要）。较新的数据库变更不会被自动撤销，
所以备份是唯一的回退途径。

把 `cloudflared` 放在独立容器中运行的那个版本，为边缘网络使用 `172.31.250.0/24`。如果某个安装仍保留着该子网上的旧
`<project>_sovrel` 网络，`docker compose up` 会失败并报 `Pool overlaps with other one on this address space`。运行
`docker compose down`，然后 `docker network rm <project>_sovrel`，再运行 `docker compose up -d`。按这个 compose 文件中的项目名，
该网络是 `sovrel_sovrel`。公共主机名的服务必须是 `http://sovrel:8080`；见
[安装，方案 A](Installation.md#option-a-cloudflare-tunnel-no-open-ports)。

> **绝不要编辑 `migrations/` 中的文件**。Sovrel 会逐字节地把每个文件与已经应用的内容比对。发布镜像自带一份副本，
> 所以只有用修改过的代码构建的镜像才会遇到这个问题。见
> [故障排除 → migration was modified](Troubleshooting.md#migration--was-previously-applied-but-has-been-modified)。

### 升级到 0.6.0 和 0.6.1

从 0.5.x（0.5.1 或 0.5.0）升级到 0.6.0 或 0.6.1。没有单独的 PostgreSQL 升级步骤。先做上面的步骤，再做这些。

1. **备份密钥，在 `docker compose up` 之前。** 按[备份](Backups.md#before-you-update-an-existing-install)设置 `BACKUP_AGE_RECIPIENT`。没设置之前，每次备份都会故意失败。没有明文退路。私钥放在密码管理器里，不要留在服务器上，也不要放进备份服务的环境。它不是 `VAULT_MASTER_KEYS`。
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
