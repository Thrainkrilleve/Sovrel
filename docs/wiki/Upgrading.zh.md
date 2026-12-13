<!-- Upgrading.md 的译文。草稿，未经母语者审阅。 -->

# 升级

把一套安装升级到新的 Sovrel 发布版。PostgreSQL 的新大版本有单独的步骤。

## 升级

每次升级之前：

1. 阅读[版本发布页面](https://github.com/Thrainkrilleve/Sovrel/releases)上的发布说明，留意新的设置。
2. 备份数据库：`docker compose exec backup sh /usr/local/bin/backup.sh now`。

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
docker compose up -d
```

如果使用内置的 Caddy，两条命令都要加上 `--profile caddy`。当 `cloudflared` 的版本变化时，`docker compose up -d`
也会重新构建这个小镜像。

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

### 升级 PostgreSQL

PostgreSQL 的小版本（从 18.7 到 18.8）随 Sovrel 版本一起提供，你无需做任何事。新的大版本（从 17 到 18）无法读取旧大版本的数据，
所以切换到新大版本的那个 Sovrel 版本会在发布说明中注明，并且必须在启动整个服务栈之前用 `scripts/upgrade-postgres.sh` 迁移数据库。
这个脚本会用旧大版本转储数据库，把旧数据保留在同一个卷中，恢复到新大版本，检查每张表的行数是否一致，启动 Sovrel，并做第一份备份。
它可以在 Linux 上运行，在 Windows 上则从 WSL shell 中运行（Docker Desktop 本来就使用 WSL 2）。

1. 检出新版本并设置它的 `SOVREL_IMAGE`，同上。**先不要运行 `docker compose up`。**
2. 查看脚本将要做什么。这一步不会改动任何东西：

    ```bash
    scripts/upgrade-postgres.sh check
    ```

3. 运行它。整个过程中 Sovrel 都不可用，对大多数联盟来说只需一两分钟。它需要相当于数据库两倍大小的可用磁盘空间，空间不够时会拒绝开始：

    ```bash
    scripts/upgrade-postgres.sh run
    ```

    如果在 Sovrel 启动并健康之前出现任何失败，脚本会把旧数据放回原处并告诉你。检出你之前的版本，运行 `docker compose up -d`，即可照旧继续。

4. 启动服务栈的其余部分：`docker compose up -d`（如果使用 Caddy，加上 `--profile caddy`）。

如果你的用户不加 `sudo` 就无法运行 `docker`，请在命令前加上 `sudo`。

如果你在运行脚本之前就启动了新版本，`postgres` 容器会不断重启，并报 `Error: in 18+, these Docker images are configured to store database data in
a format which is compatible with "pg_ctlcluster"`。这是镜像拒绝在旧数据上启动，没有任何数据丢失。运行脚本即可。

**回滚**。旧数据会一直保留在卷中，直到你删除它。要回退：

```bash
scripts/upgrade-postgres.sh rollback --yes
git checkout v0.4.0             # the release you came from, and its SOVREL_IMAGE
docker compose up -d
```

回滚会丢失升级之后写入的所有内容。脚本会先把那个数据库作为转储保存在备份文件夹中（`sovrel-pg18-before-rollback-….dump`），
但较新大版本的转储不能直接加载到旧版本中。

**释放空间**。当 Sovrel 在新大版本上运行良好一段时间后，用 `scripts/upgrade-postgres.sh forget-old --yes` 删除旧数据。
此后唯一的回退方式就是从转储中恢复。
