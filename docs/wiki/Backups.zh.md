<!-- Backups.md 的译文。草稿，未经母语者审阅。 -->
<!-- 小节标题保持英文，与当前页面一致，直到译出为止。 -->

# 备份

在备份值得保留之前，哪些东西必须放在服务器之外，以及如何加密、复制和恢复。下面的标题与[Backups.md](Backups.md)的英文标题相同，这样链接仍然对得上。命令和变量名不变。

## What a backup is

三样东西，分开存放：

| 内容 | 位置 | 用途 |
|---|---|---|
| 数据库转储 | 在服务器上，可选地在对象存储里。已加密。 | 数据库 |
| age 私钥 | 密码管理器，不在服务器上 | 解密转储文件 |
| `VAULT_MASTER_KEYS` | 密码管理器，不在服务器上 | 解密恢复后数据库里的 ESI 令牌 |

age 密钥和 `VAULT_MASTER_KEYS` 是两把不同的钥匙。恢复时两把都要。age 密钥打开文件。保险库密钥打开令牌。

新的转储用 [age](https://github.com/FiloSottile/age) 1.4 加密。`age-keygen` 写出后量子接收者（ML-KEM-768 和 X25519）。服务只拿到公钥（`age1pq1…`，大约 2,000 个字符），无法解密自己写下的文件。旧的 X25519 接收者（没有第二个 `1` 的 `age1…`）会被拒绝。

单独一份加密文件读不出来。**未加密**的转储可以。加密之前的每日转储是明文，里面有钱包、联系人和邮件头。删掉这些明文，或者先加密再删掉明文。明文例外不会被上传。每日文件名会被清理；名字不是每日备份的文件会留到你自己删除。

`BACKUP_ALLOW_PLAINTEXT=1` 会写出明文 `.dump`，并且永不上传。只用于开发数据库。

## Before you update an existing install

包含这项工作的版本不会再写明文转储。在设置 `BACKUP_AGE_RECIPIENT` 之前，每次尝试都会失败，IT 页面会显示失败，如果设置了 `OPS_DISCORD_WEBHOOK`，Discord 会收到通知。在 `docker compose up -d` **之前**做完这些。

1. 构建一次备份镜像（它不是原样的 Postgres 镜像；它带有 `age` 和 AWS CLI）：

    ```bash
    docker compose build backup
    ```

2. 生成一把密钥：

    ```bash
    mkdir -p backup-identity
    docker compose run --rm --no-deps \
      -v "$PWD/backup-identity:/out" \
      --entrypoint age-keygen backup -o /out/key.txt
    ```

    Windows（PowerShell）用 `New-Item -ItemType Directory -Force backup-identity` 和 `-v "${PWD}/backup-identity:/out"`。

    主机上的 `backup-identity/key.txt` 才是私钥（`AGE-SECRET-KEY-PQ-1…`）。不挂载卷就用 `-o backup-key.txt`，文件写在容器里，`--rm` 会把它删掉。标准错误也会打印 `Public key: age1pq1…`。文件里以 `# public key: ` 开头的那一行是同一个接收者。把整个文件放进密码管理器。不要提交，不要留在服务器上，不要放进正在运行的备份服务的环境里。私钥存好之后删除 `backup-identity/`。

3. 在 `.env` 里写一行，接收者要完整：

    ```ini
    BACKUP_AGE_RECIPIENT=age1pq1...
    ```

    也可以用文件：`BACKUP_AGE_RECIPIENT_FILE` 指向容器内只含 `age1pq1…` 那一行的文件（或身份文件里的 `# public key:` 行）。文件里不能有 `AGE-SECRET-KEY-`。两者都设置时，用文件。

4. 重建服务：

    ```bash
    docker compose up -d --build backup
    ```

5. 立刻做一次备份：

    ```bash
    docker compose exec backup sh /usr/local/bin/backup.sh now
    ```

    新文件是 `sovrel-<UTC 时间>.dump.age`。Admin → IT 应显示它已加密。

## Schedule, retention, and names that are kept forever

服务在每天 `BACKUP_HOUR` UTC（默认 03:00）把备份写到 `BACKUP_DIR`（默认 `./backups`），并在启动时如果没有一天以内的每日备份就再做一次。转储在加密前用 `pg_restore --list` 读回。失败每小时重试。

`BACKUP_KEEP_DAYS`（默认 14）在一次成功运行后删除更旧的每日备份。最新的三份始终保留。

只有这些名字会被删除：

```text
sovrel-YYYY-MM-DDTHHMMSSZ.dump.age
sovrel-YYYY-MM-DDTHHMMSSZ.dump
```

文件夹里的其他文件会一直留到你自己删除。这包括改过名、对不上每日模式的手工副本，以及不到一天的未完成文件（`.sovrel-*.partial`）。中断运行留下的更旧残留会被删掉。

## Off-site copy

可选。`BACKUP_S3_ENDPOINT`、`BACKUP_S3_BUCKET`、`BACKUP_S3_ACCESS_KEY_ID` 和 `BACKUP_S3_SECRET_ACCESS_KEY` 都为空时，什么都不上传。只设置了其中一部分时，本地备份仍会保留，站外步骤记为失败。

只上传加密文件。明文例外从不上传。

客户端是 AWS CLI v2，面向任何兼容 S3 的存储。只在操作需要时发送校验和；Cloudflare R2 接受这种做法。

**Cloudflare R2。** 建一个存储桶，以及只能读写该桶的 API 令牌。如果不用生命周期规则让对象过期，保留策略还需要删除权限。

```ini
BACKUP_S3_ENDPOINT=https://<account-id>.r2.cloudflarestorage.com
BACKUP_S3_BUCKET=<bucket>
BACKUP_S3_REGION=auto
BACKUP_S3_ACCESS_KEY_ID=<access-key-id>
BACKUP_S3_SECRET_ACCESS_KEY=<secret-access-key>
# BACKUP_S3_PREFIX=sovrel
```

`BACKUP_S3_REGION` 默认为 `auto`。端点必须是 `https`。`BACKUP_S3_ALLOW_HTTP=1` 只用于本地测试。

`BACKUP_S3_KEEP_DAYS` 默认跟 `BACKUP_KEEP_DAYS`。`0` 关闭按天删除。`BACKUP_S3_KEEP_COUNT` 最多保留这么多每日对象，至少为 3。最新的三份始终保留。不是每日备份的对象不会被删除。

如果令牌不能删除，把 `BACKUP_S3_KEEP_DAYS` 设为 `0`，不要设置数量，让存储桶的生命周期规则过期对象。上传成功之后删除失败会记入日志并显示在 IT 页面上。本地文件会留下。

```bash
docker compose exec backup sh /usr/local/bin/backup.sh fetch sovrel-2026-12-13T030000Z.dump.age
```

## Discord

`OPS_DISCORD_WEBHOOK` 是运维 webhook：写在主机的 `.env` 里，只传给备份容器，不进数据库，也不出现在页面上。它必须是 `https://discord.com/api/webhooks/…`（或 `discordapp.com`、`canary.discord.com`、`ptb.discord.com`）。其他地址会被忽略。提及关闭。URL 不会写进日志。

服务会在备份失败、备份写好、站外复制失败，以及复制成功但远程保留失败时通知。没有 webhook 不会让备份失败。备份容器停着时“36 小时没有备份”只由 IT 页面警告。

## Restore

先停止 Sovrel。如果还有其他客户端连着数据库，脚本会拒绝，除非设置 `RESTORE_FORCE=1`。

age 私钥只为这一条命令挂载。正在运行的服务没有它。

```bash
docker compose stop sovrel
docker compose run --rm --no-deps \
  -v /path/to/backup-key.txt:/run/secrets/backup.key:ro \
  --entrypoint /usr/local/bin/restore.sh \
  backup /backups/sovrel-2026-12-13T030000Z.dump.age
docker compose start sovrel
```

`restore.sh` 解密到临时文件（模式 600），如果缺少 `sovrel_app` 角色就创建它，授予 `CONNECT`，然后运行 `pg_restore --clean --if-exists`。新角色在设置了 `POSTGRES_APP_PASSWORD` 时使用该密码。已有角色的密码不变。没有跑过 `docker/postgres/init-app-role.sh` 的新数据库没有这个角色，单独的 `pg_restore` 会在授权上报错。

同一条命令也能恢复明文 `.dump`，并且会说明这一点。之后用转储当时的 `VAULT_MASTER_KEYS` 启动 Sovrel。age 密钥不能解密 ESI 令牌。

从 R2 下载的文件同样恢复。`backup.sh fetch` 把它放进备份文件夹。PowerShell 里命令相同，没有会把二进制文件改写成文本的 shell 重定向。

在备用数据库上至少测试一次恢复。

## By hand

用 `backup.sh now`。直接的 `pg_dump` 是明文，不会上传，名字对不上每日格式时也不会被清理：

```bash
docker compose exec backup sh /usr/local/bin/backup.sh now
```
