<!-- Server-Health.md 的译文。草稿，未经母语者审阅。 -->

# 日志与健康检查

日志在哪里、健康检查回答什么，以及系统管理 → IT 显示什么。

## 日志

每个服务都把日志写到标准输出，由 Docker 保存：

```bash
docker compose logs -f sovrel                    # Sovrel itself
docker compose logs --since 15m sovrel           # the last 15 minutes
docker compose logs backup                       # the daily backups
docker compose logs cloudflared                  # the tunnel connector
docker compose logs postgres                     # the database
```

| 级别 | 含义 |
|---|---|
| `INFO` | 正常事件：启动、静态数据导入、Cloudflare IP 范围刷新 |
| `WARN` | 某些功能降级但 Sovrel 继续运行：ESI 无法访问、导入重试、查询失败 |
| `ERROR` | 请求因服务器端问题（通常是数据库）而失败 |

为求助提供更多细节：

```ini
RUST_LOG=core_api=debug,esi_engine=debug,tower_http=debug,sqlx=warn
```

把它写入 `.env` 并运行 `docker compose up -d`。之后再改回来；调试日志很大。日志中从不包含机密或令牌，但包含角色 ID 和 IP 地址。
在公开场合发布日志时请去掉它们（[获取帮助](Getting-Help.md#sharing-logs-safely)）。

## 健康检查

| 检查 | 谁能看到 | 用途 |
|---|---|---|
| `GET /api/v1/health` | 任何人 | 可用性监控和负载均衡器。数据库可访问时返回 `200 {"status":"ok"}`，否则返回 `503`。不泄露任何其他信息。 |
| **系统管理 → IT 运维** | 超级管理员和 `admin.system.view` | 数据库、静态数据版本、公开 URL 和回调、代理/IP 检测以及配置警告、备份、后台任务 |

把可用性监控（UptimeRobot、Uptime Kuma、Healthchecks…）指向 `https://auth.example.com/api/v1/health`。

### IT 运维页面

**系统管理 → IT 运维**显示这个安装的运行情况。它只读；恢复、备份拷贝和更新都在服务器上用本指南中的命令完成，
从不通过网页。它的 **Host commands** 部分列出了常用命令，可以直接复制：Docker 的命令，或者在不用 Docker 的安装上，适用于 [Linux](Linux.md) 或 [Windows](Windows.md) 的 `sovrel …` 命令。

> **v0.6.0。** 构建信息、隧道连接状态、**Recent IT actions**、备份磁盘剩余空间，以及最近一次备份是否已加密并复制到站外，随 v0.6.0 发布。`docker-compose.yml` 里 `SOVREL_IMAGE` 默认指向 `ghcr.io/thrainkrilleve/sovrel:v0.6.8`。仍在 v0.5.1 上的安装看不到它们。

- **Background jobs：**每个队列中有多少任务在等待、在失败后重试、正在运行和已失败。失败的任务会再试，
  每次等待更久。用完尝试次数的任务会连同最后的错误列在 **Failed jobs** 下，一周后删除。
- **Server：**数据库架构（最新应用的迁移）、EVE 静态数据最近一次检查的时间、维护模式，以及构建信息：
  版本、构建所用的提交，以及它是签名的发布镜像还是在服务器上构建的镜像。使用 Cloudflare 隧道时，
  还显示连接器是否已连接到 Cloudflare、有几个连接，以及自 Sovrel 启动以来它重启了几次。
- **Recent IT actions：**下面这些操作以及 Admin → Emergency 上维护模式的最近十次使用，包括是谁、在什么时候。
  只有同时能查看审计日志（`admin.audit.view`）的人才能看到。
- **数据库备份：**除了最近一次备份，还显示那次备份时备份磁盘的剩余空间。剩余空间低于磁盘的 10%，
  或者不够再做五次备份时，页面会发出警告。

页面上保留了少数几个操作。每个都有自己的权限，所以可以只授予其中一个；超级管理员拥有全部。每次使用都会记入审计日志。

| 操作 | 权限 | 作用 |
|---|---|---|
| 对失败任务点 **Retry** | `it.retry_job` | 归还任务的尝试次数并立即运行 |
| **Check static data now** | `it.trigger_sde_import` | 现在就查找新的 SDE 版本并导入，而不是等下一次每六小时的检查 |
| **Re-check Discord roles** | `it.trigger_discord_sync` | 为每个已关联 Discord 的飞行员排队检查角色。只有设置了 Discord 才会显示 |
| **Turn maintenance on / off** | `it.maintenance_mode` | 维护模式，与系统管理 → Emergency 中的相同，用确认代替输入短语 |

维护模式开启时，IT 运维页面和它的维护开关仍可访问，这样你可以再把它关掉。其他操作要等维护模式关闭后才能用。
