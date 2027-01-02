<!-- Keys.md 的译文。草稿，未经母语者审阅。 -->

# 密钥与机密

轮换加密 ESI 令牌的保险库密钥，以及 EVE 应用的密钥。备份密钥是另一把钥匙。

**没有使用 Docker？** 本页列出的是 Docker 命令。[不用 Docker 时该运行什么](Operations.md#without-docker)。

## The backup key

每日转储加密给 age 公钥接收者（`BACKUP_AGE_RECIPIENT`）。私钥（`age-keygen` 写出的文件里的 `AGE-SECRET-KEY-PQ-1…`）用来解密文件。它不是 `VAULT_MASTER_KEYS`。把它放在密码管理器里，不要放在服务器上。正在运行的备份服务不能持有它。只在运行 `restore.sh` 时挂载。恢复之后两把都要：age 密钥打开文件，保险库密钥打开 ESI 令牌。生成和轮换见[备份](Backups.md)。新的接收者加密新文件；仍有对应文件的旧私钥都要留下。

## 轮换保险库密钥

在持有密钥的人离开时，或按计划轮换。

1. 生成一个新密钥（[安装 → 不用安装程序安装](Installation.md#install-without-the-installer)）。
2. 以更高的版本号**添加**它，同时保留旧密钥：`VAULT_MASTER_KEYS=1:<old>,2:<new>`。
3. 运行 `docker compose up -d`（Compose 会用新值重新创建 `sovrel`）。新的和刷新过的令牌用密钥 2 加密。现有令牌仍用密钥 1 解密。
4. 在令牌迁移期间保留密钥 1。令牌每次刷新时都会用密钥 2 重新加密，而每日刷新扫描会刷新所有可用的令牌，所以一两天之内
   所有可用令牌都会转到密钥 2。用这条语句检查：
   `docker compose exec postgres psql -U sovrel_owner -d sovrel -c "SELECT key_version, count(*) FROM esi_tokens WHERE status IN ('valid','missing_scopes') GROUP BY 1;"`
   当结果只剩版本 2 时，就可以移除密钥 1。已撤销的令牌可能仍停留在密钥 1 上；反正它们已经不可用。

另外请注意：
- Sovrel 的 OIDC 签名密钥会在 Sovrel 启动时转用新密钥。
- 已存储的 Cloudflare API 令牌（系统管理 → 隧道）会在 Sovrel 启动时转用新密钥。连接器令牌从不存储，所以隧道会继续运行。
- 重启时正在登录过程中的人需要重新开始（他们的登录 cookie 受旧密钥保护）。现有会话不受影响。
- **密钥彻底丢失了**？设置一个新的 `1:<new>` 密钥。所有已存储的令牌都会失效，飞行员必须重新登录并重新关联小号。他们的账户和角色会保留。

## 轮换 EVE 密钥

1. 在 developers.eveonline.com 上打开你的应用，重新生成 Secret Key。
2. 更新 `.env` 中的 `EVE_CLIENT_SECRET`，然后运行 `docker compose up -d`。重启之前开始的登录可能会失败一次。
