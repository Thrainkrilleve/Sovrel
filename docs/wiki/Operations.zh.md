<!-- Operations.md 的简体中文译文（草稿，尚未经母语者审校）。修改 Operations.md 时请同步更新此页。 -->

# 运维

Sovrel 安装的日常运行。健康的安装是已签名的发布版、PostgreSQL、每晚的加密备份，以及没有警告的 Admin → IT。升级、更换密钥和恢复都是服务器上的命令。网页只读；它不执行这些命令。

每个标题说明这一部分是做什么的。步骤在链接的页面上。标题留着，这样旧链接仍然能打开。升级命令里的 `<release>` 是[发布页](https://github.com/Thrainkrilleve/Sovrel/releases)上的标签。这些页面描述的是 `main`；还没有进入最新发布版的内容会有标注。

## 不用 Docker

这里的很多页面列出的是 Docker 命令。在不用 Docker 的安装上，请改用下面这些。在 Windows 上，请在以管理员身份打开的 PowerShell 中运行。
这些文件在 Linux 上位于 `/etc/sovrel/`，在 Windows 上位于 `C:\ProgramData\Sovrel\`。

| 使用 Docker | 在 Linux 上 | 在 Windows 上 |
|---|---|---|
| 修改 `.env` 中的设置，然后 `docker compose up -d` | 在 `sovrel.env` 中修改，然后 `sudo systemctl restart sovrel` | 在 `sovrel.env` 中修改，然后 `Restart-Service Sovrel` |
| 修改 `.env` 中的机密，例如保险库密钥 | 修改它在 `credentials/` 中的文件，然后用同样的方式重启 | 修改它在 `credentials\sovrel\` 中的文件，然后用同样的方式重启 |
| `.env` 中的 `BACKUP_S3_*` 和 `OPS_DISCORD_WEBHOOK` | 在 `backup.env` 中 | 在 `backup.env` 中，然后 `Restart-Service SovrelBackup` |
| `docker compose exec sovrel core-api …` | `sudo sovrel …` | `sovrel …` |
| `docker compose ps` | `sudo sovrel status` | `sovrel status` |
| `docker compose logs sovrel` | `sudo sovrel logs` | `sovrel logs` |
| `docker compose logs backup` 或 `cloudflared` | `sudo sovrel logs --backup` 或 `--tunnel` | `sovrel logs --backup` 或 `--tunnel` |
| `docker compose exec backup backup.sh now` | `sudo sovrel backup` | `sovrel backup` |
| `docker compose restart cloudflared` | `sudo systemctl restart sovrel-cloudflared` | `Restart-Service SovrelTunnel` |
| 安装程序的 `update`、`rollback`、`restore` 和 `doctor` | `sudo sovrel update` 等等 | `sovrel update` 等等 |

公开地址、HTTPS、端口和 EVE 应用请用 `sovrel setup` 修改，而不是直接改文件，这样依赖它们的一切都会一起更新：[Linux](Linux.md#changing-a-setting)、[Windows](Windows.md#changing-a-setting)。

## 升级

现已单独成页：[升级](Upgrading.md#upgrading)。

## 备份

现已单独成页：[备份](Backups.md#what-a-backup-is)。

## 轮换保险库密钥

现已单独成页：[轮换保险库密钥](Keys.md#rotating-the-vault-key)。

## 轮换 EVE 密钥

现已单独成页：[轮换 EVE 密钥](Keys.md#rotating-the-eve-secret)。

## 日志

现已单独成页：[日志](Server-Health.md#logs)。

## 健康检查

现已单独成页：[健康检查](Server-Health.md#health-checks)。

### IT 运维页面

现已单独成页：[IT 运维页面](Server-Health.md#the-it-page)。

## 后台行为

现已单独成页：[后台行为](Background.md#background-behaviour)。

## 登录速率限制

现已单独成页：[登录速率限制](Background.md#sign-in-rate-limit)。

## 同意与飞行员数据

现已单独成页：[同意与飞行员数据](Background.md#consent-and-pilot-data)。

## 组织（联合体、联盟、军团）

现已单独成页：[组织（联合体、联盟、军团）](Organisation.md#organisation-coalition-alliances-corporations)。

### 账户概览

现已单独成页：[账户概览](Organisation.md#account-overview)。

### 角色页面

现已单独成页：[角色页面](Organisation.md#character-pages)。

### 成员与合规

现已单独成页：[成员与合规](Organisation.md#members-and-compliance)。

### 已升天

现已单独成页：[已升天](Organisation.md#ascended)。

### 背景审查、报告和 HR

给领导和 HR 的报告。公开发布的构建没有启用任何规则，所以在管理员编写规则或在系统管理 → 背景审查 → 规则里加入可选起始包之前，报告一直是空的。起始包在你启用之前保持关闭。规则包以 JSON 导入和导出。[背景审查、报告和 HR](Organisation.md#background-checks-reports-and-hr)。

### 招募与申请

现已单独成页：[招募与申请](Organisation.md#recruitment-and-applications)。

### 军团钱包

现已单独成页：[军团钱包](Organisation.md#corporation-wallets)。

### 建筑

现已单独成页：[建筑](Organisation.md#structures)。

### 计时板

现已单独成页：[计时板](Organisation.md#timer-board)。

### 舰队与 PAP

现已单独成页：[舰队与 PAP](Organisation.md#fleets-and-paps)。

### 配置方案与装配

现已单独成页：[配置方案与装配](Organisation.md#doctrines-and-fittings)。

### 舰船损失补偿（SRP）

现已单独成页：[舰船损失补偿（SRP）](Organisation.md#ship-replacement-srp)。

### Buyback

现已单独成页：[Buyback](Organisation.md#buyback)。

### 控股军团

现已单独成页：[控股军团](Organisation.md#holding-corporations)。

### 主页

现已单独成页：[主页](Organisation.md#home-pages)。

## 从 Alliance Auth 导入

现已单独成页：[从 Alliance Auth 导入](Alliance-Auth.md)。

## 访客

现已单独成页：[访客](Access-Control.md#guests)。

## 智能群组

现已单独成页：[智能群组](Access-Control.md#smart-groups)。

## OIDC 客户端（用 Sovrel 登录）

现已单独成页：[OIDC 客户端（用 Sovrel 登录）](Access-Control.md#oidc-clients-sign-in-with-sovrel)。

## 插件

现已单独成页：[插件](Add-ons.md#add-ons)。

### 安装

现已单独成页：[安装](Add-ons.md#installing)。

### 运行

现已单独成页：[运行](Add-ons.md#running)。

### 自己编写

现已单独成页：[自己编写](Add-ons.md#writing-one)。

## 访问控制

现已单独成页：[访问控制](Access-Control.md#access-control)。

## 用户

现已单独成页：[用户](Access-Control.md#users)。

## 审计日志

现已单独成页：[审计日志](Access-Control.md#audit-log)。

## 管理员 MFA（通行密钥和身份验证器应用）

现已单独成页：[管理员 MFA（通行密钥和身份验证器应用）](Admin-MFA.md#admin-mfa-passkeys-and-authenticator-app)。

## 本地管理员账户

现已单独成页：[本地管理员账户](Local-Admin.md#local-admin-account)。

## 隧道

现已单独成页：[隧道](Tunnel.md#tunnel)。

## 紧急撤销

现已单独成页：[紧急撤销](Emergency.md#emergency-revoke)。
