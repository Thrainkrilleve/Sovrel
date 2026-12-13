<!-- Backups.md 的译文。草稿，未经母语者审阅。 -->

# 备份

需要从服务器上拷走什么，以及在 Linux 和 Windows 上如何备份和恢复数据库。

## 备份

有两样东西必须备份，而且要**分开**备份：

| 内容 | 频率 | 存放位置 |
|---|---|---|
| PostgreSQL 数据库 | 每天，以及每次升级前 | 服务器之外 |
| `VAULT_MASTER_KEYS`（以及 `.env` 的其余内容） | 一次，之后每次变更时 | 密码管理器 |

没有保险库密钥的数据库备份无法解密已存储的令牌。这只适用于令牌：钱包、联系人和邮件头以前以明文留在转储里。
新的备份用 age 加密（单独的密钥，不是 `VAULT_MASTER_KEYS`）。没有 age 私钥就无法读取文件。两把密钥都放在密码管理器里，不要放在服务器上。
设置、站外副本和恢复步骤见英文 [Backups.md](Backups.md)。下面的命令描述的是旧的明文格式，不适用于 `.dump.age` 文件。

**自动备份（Docker Compose）**。`backup` 服务每天 03:00 UTC 把数据库备份到服务器上的 `./backups`，并且在启动时如果没有一天以内的备份，
会立即备份一次。每份备份都要读回检查通过才算数。超过 14 天的备份会在一次成功运行后删除，但最新的三份始终保留，
所以连续失败也不会删掉最后的好副本。失败的备份每小时重试一次。用 `.env` 中的 `BACKUP_DIR`、`BACKUP_HOUR` 和
`BACKUP_KEEP_DAYS` 修改文件夹、时间和天数。

- **IT 运维**会显示最近一次成功的备份，并在最近一次运行失败或 36 小时内没有成功备份时发出警告。详细信息见该服务的日志：
  `docker compose logs backup`。
- **备份和数据库在同一台服务器上**。还要把这个文件夹复制到别处，例如在 03:00 之后用每晚的 `rsync` 或 `rclone`。这些文件只有 root 能读取。
- **升级之前**，手动做一份：`docker compose exec backup sh /usr/local/bin/backup.sh now`。

升级现有安装时，`docker compose up -d` 会启动新服务；第一次备份会在一分钟内运行。

**手动备份：**

```bash
docker compose exec -T postgres pg_dump -U sovrel_owner -Fc sovrel > sovrel-$(date +%F).dump
```

**恢复**到一个空数据库，恢复时 Sovrel 需停止（`docker compose stop sovrel`）：

```bash
docker compose exec -T postgres pg_restore -U sovrel_owner -d sovrel --clean --if-exists < sovrel-2026-12-03.dump
```

上面的 `>` 和 `<` 只适用于 bash。在 PowerShell 里它们会损坏二进制转储
（`>` 会按文本重写文件，`<` 也不是重定向）。把文件写在容器里再复制出来：

```powershell
$day = Get-Date -Format 'yyyy-MM-dd'
docker compose exec -T postgres pg_dump -U sovrel_owner -Fc -f "/tmp/sovrel-$day.dump" sovrel
docker compose cp "postgres:/tmp/sovrel-$day.dump" "sovrel-$day.dump"
docker compose exec -T postgres rm -f "/tmp/sovrel-$day.dump"
```

恢复时先停止 Sovrel：

```powershell
docker compose cp sovrel-2026-12-03.dump "postgres:/tmp/sovrel.dump"
docker compose exec -T postgres pg_restore -U sovrel_owner -d sovrel --clean --if-exists /tmp/sovrel.dump
docker compose exec -T postgres rm -f /tmp/sovrel.dump
```

`docker compose exec backup sh /usr/local/bin/backup.sh now` 不用重定向，两种 shell 都能用。
恢复某份自动备份的方法相同：`< backups/sovrel-2026-12-03T030000Z.dump`（以 root 身份，因为文件属于 root）。

至少在一个备用数据库上测试一次恢复。
