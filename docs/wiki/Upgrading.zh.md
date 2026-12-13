<!-- Upgrading.md 的译文。草稿，未经母语者审阅。 -->

# 升级

把一套安装升级到新的 Sovrel 发布版。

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
