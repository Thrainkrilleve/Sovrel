<!-- Configuration.md 的简体中文译文（草稿，尚未经母语者审校）。修改 Configuration.md 时请同步更新此页。 -->

# 配置

Sovrel 从环境变量读取设置。使用 Docker Compose 时，把它们写在 `docker-compose.yml` 旁边的 `.env` 文件中，
每次修改后运行 `docker compose up -d`。Compose 会重新创建设置有变化的容器；`docker compose restart` 不会读取修改后的 `.env`。

不用 Docker 时，设置在 Linux 上位于 `/etc/sovrel/sovrel.env`，在 Windows 上位于 `C:\ProgramData\Sovrel\sovrel.env`，每个机密各有自己的文件。
见[Linux](Linux.md#changing-a-setting) 或 [Windows](Windows.md#changing-a-setting) 的*更改设置*。

## Compose 如何传递设置

`sovrel` 容器本身不读取 `.env`。由 Compose 读取它，并传递 `docker-compose.yml` 中 `sovrel: environment:` 下列出的设置。因此：

- **来自 `.env`**：`VAULT_MASTER_KEYS`、`EVE_CLIENT_ID`、`EVE_CLIENT_SECRET`、`PUBLIC_URL`、`SOURCE_URL`、
  `TRUST_CLOUDFLARE_IPS`、`HSTS_INCLUDE_SUBDOMAINS`、`CONSENT_POLICY_VERSION`、`AFFILIATION_INTERVAL_MINUTES`、
  五个 `DISCORD_*` 设置、四个 `OIDC_*_PER_MINUTE` 限制、`TELEMETRY_URL`、`UPDATE_CHECK`、
  `REPORTER_THRESHOLDS_FILE`、每一项 `REPORTER_THRESHOLD_*` 设置和 `RUST_LOG`。
- **由 compose 文件生成或固定**：`DATABASE_URL` 和 `DATABASE_MIGRATE_URL`（由 `POSTGRES_APP_PASSWORD` 和 `POSTGRES_PASSWORD` 生成）、
  `BIND_ADDR`、`TRUSTED_PROXIES`（加上 `TRUSTED_PROXIES_EXTRA`）、`CF_HEADER_PEERS`、`TUNNEL_ORIGIN`，以及
  `TUNNEL_CONNECTOR` 和 `TUNNEL_METRICS_URL`（设置了 `CLOUDFLARE_TUNNEL_TOKEN` 时设置）。在 `.env` 中为它们设置的值会被忽略。

`.env` 中的其余设置用于配置 Compose 和其他服务：`SOVREL_IMAGE`、数据库密码、
供连接器使用的 `CLOUDFLARE_TUNNEL_TOKEN`、`SOVREL_PORT`，以及 `BACKUP_*` 设置。

## 从文件读取机密

有七个设置保存机密：`DATABASE_URL`, `DATABASE_MIGRATE_URL`, `EVE_CLIENT_SECRET`, `VAULT_MASTER_KEYS`, `DISCORD_CLIENT_SECRET`, `DISCORD_BOT_TOKEN`, `SOVREL_SETUP_TOKEN`。每一个都可以从文件读取，这样值就不会出现在进程的环境中
（`docker inspect` 和 `/proc/<pid>/environ` 会显示环境）。对每个设置，按下面的顺序取第一个已设置的：

1. `$CREDENTIALS_DIRECTORY/<name>`：systemd 凭据（`LoadCredential=`），名称为小写加连字符，
   例如 `vault-master-keys`。
2. `<NAME>_FILE`：保存该值的文件路径，例如配合 Compose secrets 使用
   `VAULT_MASTER_KEYS_FILE=/run/secrets/vault-master-keys`。
3. `<NAME>`：设置本身，与 `.env` 中一样。

同时设置 `<NAME>_FILE` 和 `<NAME>` 时，Sovrel 不会启动，并会说明原因。文件末尾的换行会被忽略。
自带的 `docker-compose.yml` 仍通过环境传递这些值；文件适用于你自己的 override、systemd unit
或手动运行程序。`core-api superadmin`、`mfa-reset` 和 `admin` 也同样适用。

## 参考

| 变量 | 必需 | 默认值 | 作用 |
|---|---|---|---|
| `DATABASE_URL` | **是** | 由 Compose 设置 | API 角色的 PostgreSQL 连接字符串。Compose 设为 `postgres://sovrel_app:<POSTGRES_APP_PASSWORD>@postgres:5432/sovrel`。该角色不拥有数据表。**机密**（包含密码）。 |
| `DATABASE_MIGRATE_URL` | 供 `migrate` 使用 | 由 Compose 设置 | 表结构所有者的连接字符串，由 `core-api migrate`（Compose 中的 `migrate` 服务）使用：它应用迁移后退出，然后 Sovrel 才启动。Compose 只为该服务设为 `postgres://sovrel_owner:<POSTGRES_PASSWORD>@postgres:5432/sovrel`，所以运行中的应用从不持有它。Sovrel 本身在启动时检查表结构是否与其版本一致，不一致则拒绝启动。如果仍把它传给应用（旧的 compose 文件），应用会像以前一样在启动时迁移，并给出警告。**机密。** |
| `VAULT_MASTER_KEYS` | **是** | — | 已存储 ESI 令牌的加密密钥，格式 `1:<64 hex chars>`。多个密钥用逗号分隔：`1:<hex>,2:<hex>`。版本号最高的用于加密；列出的所有版本都可用于解密。登录 cookie 的密钥也由它派生。**机密。务必备份。** |
| `EVE_CLIENT_ID` | **是** | 无；未设置时 Compose 不会启动 | 你的 EVE 应用的 Client ID。为空时无法登录（IT 运维会发出警告）。 |
| `EVE_CLIENT_SECRET` | **是** | — | 你的 EVE 应用的 Secret Key。没有它 Sovrel 不会启动。**机密。** |
| `PUBLIC_URL` | **是** | — | 飞行员使用的确切地址（本地测试用 `http://localhost:8080`），末尾不带斜杠。它决定 SSO 回调（`PUBLIC_URL/sso/callback`）、OIDC issuer、安全 cookie（以 `https://` 开头时开启），以及登出和同意时的跨站检查。 |
| `SOURCE_URL` | 否 | `https://github.com/Thrainkrilleve/Sovrel` | 网页界面中链接的仓库，让使用这个安装的人可以获取其源代码（AGPL 第 13 条）。必须是不含用户名和密码的 `http` 或 `https` URL。否则该值会被忽略。 |
| `SITE_OPERATOR`、`SITE_CONTACT` | 否 | 未设置 | 谁在运营这个网站，以及飞行员如何就自己的数据联系他们，显示在隐私政策页面上：`the directors of Example Alliance`、`EVE mail to Example Director`。未设置时，页面会写出 Sovrel 树顶端的组织。一行纯文本，最多 160 个字符，不能包含 `$`、引号、`\`、`#` 或反引号；包含这些字符的值会被忽略，并在日志中给出警告。两个安装程序都会询问这两项。 |
| `BIND_ADDR` | 否 | 由 Compose 设置 | Sovrel 在容器内监听的地址和端口。Compose 设为 `0.0.0.0:8080`，并只在 `127.0.0.1` 上发布端口（见 `SOVREL_PORT`）。 |
| `LISTEN` | 否 | 未设置 | 裸机安装（预览）。逗号分隔的监听器，每个都有自己信任的请求头，取代 `BIND_ADDR`：`unix:/run/sovrel/caddy.sock?trust=xff,unix:/run/sovrel/tunnel.sock?trust=cf,127.0.0.1:8080`。`trust=proxies`（TCP 的默认值）按现在的方式使用 `TRUSTED_PROXIES`；`none`（套接字的默认值）不信任任何请求头；`xff` 从 `X-Forwarded-For` 取客户端，`cf` 从 `CF-Connecting-IP` 取，各自忽略另一个。TCP 上的 `xff` 和 `cf` 需要回环地址。`mode=660`（八进制）设置套接字权限。除非设置了 `TUNNEL_ORIGIN`，隧道的源地址跟随 `cf` 监听器。Docker 不使用它。 |
| `TRUSTED_PROXIES` | 否 | 由 Compose 设置 | 允许设置 `X-Forwarded-For` / `X-Forwarded-Proto` 的 IP 范围（CIDR），用逗号分隔。Compose 信任回环地址、内置的 Caddy（`172.31.250.10`）和 `cloudflared` 连接器（`172.31.250.11`），再加上 `TRUSTED_PROXIES_EXTRA`。条目可以是单个地址（`10.0.0.5` 表示 `10.0.0.5/32`）。 |
| `TRUSTED_PROXIES_EXTRA` | 否 | 空 | Docker Compose：为你自己的代理添加到 `TRUSTED_PROXIES` 的地址或范围，用逗号分隔。见[安装，方案 C](Installation.md#option-c-a-reverse-proxy-you-already-run)。 |
| `TRUST_CLOUDFLARE_IPS` | 否 | `false` | 流量经由 Cloudflare 到达时设为 `true`。这样 Sovrel 会信任 `CF-Connecting-IP` 作为真实的客户端 IP，并每天更新 Cloudflare 公布的 IP 范围。 |
| `CF_HEADER_PEERS` | 否 | 由 Compose 设置 | 除回环地址和 Cloudflare 自己的 IP 范围外，允许设置 `CF-Connecting-IP` 的对端。Compose 设为 `cloudflared` 连接器的地址。Caddy 是受信任的代理，但有意不列入，这样它就不能通过这个头选择客户端地址。只在 `TRUST_CLOUDFLARE_IPS=true` 时使用。 |
| `HSTS_INCLUDE_SUBDOMAINS` | 否 | `false` | 设为 `true` 时，Sovrel 通过 HTTPS 发送的 HSTS 头会加上 `includeSubDomains`。只有在上级域名下的所有名称都使用 HTTPS 时才设置。 |
| `CLOUDFLARE_TUNNEL_TOKEN` | 否 | 未设置 | 隧道的连接器令牌：来自 系统管理 → 隧道 或 Cloudflare 控制台安装命令中那串很长的 `eyJ...`，而不是隧道 ID。Compose 只把它传给 `cloudflared` 服务（一个独立的容器）；Sovrel 本身永远拿不到它。公共主机名的服务必须是 `http://sovrel:8080`。为空时连接器处于空闲状态。设置后，系统管理 → 隧道 变为只读。**机密。** |
| `CONSENT_POLICY_VERSION` | 否 | 内置（`5`） | 飞行员在登录或分享内容时所同意的隐私政策的版本。默认文本涵盖背景审查、HR 快照以及应用和插件。只有修改该文本时才需要设置，并使用更大的数字；小于内置版本的数字会被忽略。飞行员会在下次登录时看到新版本。 |
| `DISCORD_CLIENT_ID` | Discord 需要 | 未设置 | 你的 Discord 应用的 Application ID（Developer Portal → General Information）。只有下面四个 `DISCORD_*` 设置全部设置后，Discord 同步才会开启。 |
| `DISCORD_CLIENT_SECRET` | Discord 需要 | 未设置 | 该应用的 OAuth2 client secret。**机密。** |
| `DISCORD_BOT_TOKEN` | Discord 需要 | 未设置 | 该应用的机器人令牌（Bot → Reset Token）。**机密。** |
| `DISCORD_GUILD_ID` | Discord 需要 | 未设置 | 你的 Discord 服务器的 ID（开启开发者模式，右键点击服务器 → 复制服务器 ID）。 |
| `DISCORD_SET_NICKNAMES` | 否 | `true` | 设为 `false` 时，Sovrel 不再把成员的服务器昵称设为其主号的名字。 |
| `AFFILIATION_INTERVAL_MINUTES` | 否 | `60` | 多久重新检查一次每个角色的军团和联盟，60 到 1440。CCP 会把这些数据缓存一小时，所以设得更低没有用。离开军团的飞行员会在这个间隔再加最多一小时内失去访问权限（IT 运维会显示最坏情况）。只有非常大的安装才需要调高。 |
| `OIDC_AUTHORIZE_PER_MINUTE` | 否 | `30` | 每个客户端 IP 每分钟可以发起多少次 `/oauth/authorize` 请求。与 EVE 登录限制分开。1 到 10000。 |
| `OIDC_TOKEN_PER_MINUTE` | 否 | `120` | 同一 IP 上的同一个 client id 每分钟可以发起多少次 `/oauth/token` 和 `/oauth/revoke` 请求。1 到 10000。 |
| `OIDC_TOKEN_IP_PER_MINUTE` | 否 | `60` | 无论发送哪个 client id，一个 IP 每分钟可以发起多少次这类请求。防止调用者轮换 id，迫使每次尝试都做一次密码哈希。1 到 10000。 |
| `OIDC_JWKS_PER_MINUTE` | 否 | `60` | 每个客户端 IP 每分钟可以发起多少次 `/oauth/jwks` 请求。1 到 10000。 |
| `TELEMETRY_URL` | 否 | 项目的接收端 | 需主动开启的每日使用报告发往哪里。`off` 会为这个安装禁用它，无论 IT 运维上的开关如何。其他任何值都必须是不含用户名和密码的 `https://` URL，否则 Sovrel 不会启动。在超级管理员开启报告之前不会发送任何内容。见[遥测](Telemetry.md)。 |
| `UPDATE_CHECK` | 否 | `on` | Sovrel 每六小时向 GitHub 查询一次最新的 Sovrel 版本（在 IT 页面按 Refresh 时也会查询），有更新版本时 IT 运维会提示。不会发送关于这个安装的任何信息。`off` 关闭此功能。见[遥测 → 更新检查](Telemetry.md#update-check)。 |
| `UPDATE_POLICY`、`UPDATE_WINDOW` | 否 | `off`，任意时间 | Docker Compose：自动更新，由安装程序的 `update policy` 写入。`off`、`patch` 或 `all`，以及允许运行的 UTC 时段，例如 `03:00-05:00`。见[升级 → 自动更新](Upgrading.md#automatic-updates)。 |
| `REPORTER_THRESHOLDS_FILE` | 否 | 未设置 | 可选。背景审查阈值的 JSON 文件路径。请在系统管理 → 背景审查里设置。见[背景审查阈值](#background-check-thresholds)。 |
| `REPORTER_THRESHOLD_*` | 否 | 未设置 | 可选。一项阈值。名称是 `REPORTER_THRESHOLD_` 加上大写的键名，例如 `REPORTER_THRESHOLD_CORP_HOP_DAYS`。变量优先于文件。在页面上保存的值优先于两者。空值表示未设置。 |
| `BACKUP_DIR` | 否 | `./backups` | Docker Compose：`backup` 服务写入每日数据库备份的文件夹。文件用 age 加密。把它复制到服务器之外。见[备份](Backups.md)。 |
| `BACKUP_HOUR` | 否 | `3` | Docker Compose：每日备份的时间（UTC 小时，0 到 23）。 |
| `BACKUP_KEEP_DAYS` | 否 | `14` | Docker Compose：超过这么多天的每日备份会被删除；最新的三份始终保留。 |
| `BACKUP_AGE_RECIPIENT`、`BACKUP_S3_*`、`OPS_DISCORD_WEBHOOK` | 见英文页 | | 加密、可选的 S3 副本和 Discord。全部变量见 [Configuration.md](Configuration.md) 和 [Backups.md](Backups.md)。 |
| `RUST_LOG` | 否 | `core_api=info,esi_engine=info,tower_http=info,sqlx=warn` | 日志详细程度。见[运维 → 日志](Server-Health.md#logs)。 |
| `SOVREL_IMAGE` | 否 | `docker-compose.yml` 固定的镜像 | Docker Compose：要运行的另一个 Sovrel 镜像，例如你自己的构建。发布版 compose 文件已经按摘要固定了签名镜像，所以大多数安装不设置它（[安装 → 检查镜像](Installation.md#check-the-images)）。 |
| `SOVREL_SETUP_TOKEN` | 否 | — | 一次性设置链接 `PUBLIC_URL/sso/setup?token=…`：通过它的第一次 EVE 登录会成为超级管理员。32 到 128 个字母、数字、`-` 或 `_`；安装程序会写入一个。用过之后，或只要存在超级管理员，它就不起作用（[安装，第 5 步](Installation.md#5-become-superadmin-with-the-setup-link)）。使用之前是**机密**。 |
| `COMPOSE_PROFILES` | 否 | — | 由 Docker Compose 自己读取。`caddy` 会在每次 `docker compose up` 时启动内置 Caddy。 |
| `POSTGRES_PASSWORD` | **是** | — | Docker Compose：内置 PostgreSQL 的表结构所有者（`sovrel_owner`）的密码。只含字母和数字。只在首次创建数据库卷时生效。**机密。** |
| `POSTGRES_APP_PASSWORD` | **是** | — | Docker Compose：Sovrel 运行时所用角色（`sovrel_app`）的密码。只含字母和数字。只在首次创建数据库卷时生效。**机密。** |
| `SOVREL_PORT` | 否 | `8080` | Docker Compose：Sovrel 在服务器 `127.0.0.1` 上发布的端口。 |

## 背景审查阈值

公开发布的构建没有启用任何规则，所以在管理员添加之前，报告一直是空的。在系统管理 → 背景审查 → 规则里编写规则，或加入可选的起始包。起始包在你启用之前保持关闭。规则包以 JSON 导入和导出。阈值在同一页设置。不需要文件。

页面一开始用的是典型军团就能用的数值。在那里修改并保存。下一次检查会用你保存的值。

在系统管理 → 背景审查 → 规则里编写检测规则。不需要写代码。它们作为数据存在你的数据库里，不需要公开。见[开发](Development.md#background-check-checks)。

这些是起始值，用来再调整。它们不是每支军团的成品设置。

| 设置 | 起始值 |
|---|---|
| 中等捐款（`isk_medium_amount`） | 1,000,000,000 ISK |
| 敌对声望（`hostile_standing_max`） | -5 |
| 友好声望（`friendly_standing_min`） | +5 |
| 敌对邮件窗口（`hostile_mail_days`） | 90 天 |
| 成员报告窗口（`member_report_days`） | 90 天 |
| 申请人背景（`applicant_background_days`） | 365 天 |
| 军团跳槽（`corp_hop_days`） | 30 天 |
| 查询批量（`lookup_batch`） | 100 个角色 |
| 再次查询（`lookup_refresh_days`） | 7 天 |
| 军团聚集（`corp_cluster_min_characters`） | 3 个角色 |

玩家捐款达到中等金额时评为 Medium。声望从 -10 到 10。等于或低于敌对线算敌对，等于或高于友好线算友好。成员的报告和敌对邮件检查使用上面的窗口。申请人会检查全部记录，早于背景窗口的条目单独列出。军团停留短于跳槽天数就算一次跳槽。查询批量和间隔决定外部角色的公开数据填得多快。聚集是指同一军团里有这么多外部角色。

在页面上保存的值优先于环境变量。环境变量优先于文件。文件优先于起始值。损坏的文件或变量仍然会让 Sovrel 拒绝启动。

<details>
<summary>高级：用配置文件管理</summary>

想把数字放在文件或环境变量里，而不只是页面上时，用这一节。文件和 `.env` 不要放进 git。

**仓库外的 JSON 文件**，路径由 `REPORTER_THRESHOLDS_FILE` 指定。使用 Compose 时，把文件挂载进容器
（在 `docker-compose.override.yml` 里加一个卷），并把变量设成容器内的那个路径。文件是阈值名称到数字的对象。
没写的键仍用起始值，除非页面已经保存了那个键。未知的键，或超出范围的数字，会让 Sovrel 拒绝启动。

```json
{
  "isk_medium_amount": 500000000,
  "corp_hop_days": 14
}
```

**环境变量**，每个键一个：`REPORTER_THRESHOLD_` 加上大写的键名。
`REPORTER_THRESHOLD_CORP_HOP_DAYS=14`。同一个键既在文件里又在变量里时，变量优先。
声望在 -10 到 10 之间。其他阈值必须是零或更大。

键名是 `isk_medium_amount`、`hostile_standing_max`、`friendly_standing_min`、
`hostile_mail_days`、`member_report_days`、`applicant_background_days`、`corp_hop_days`、
`lookup_batch`、`lookup_refresh_days` 和 `corp_cluster_min_characters`。

</details>

## 常见配置

这些写在 `.env` 中，在每个安装都需要的设置之上（[安装，第 2 步](Installation.md#2-run-the-installer)）。

**在你自己的电脑上本地测试**

```ini
PUBLIC_URL=http://localhost:8080
```

始终访问 `http://localhost:8080`，不要用 `http://127.0.0.1:8080`。浏览器把它们当作不同的网站，混用会导致登录失败。

**内置 Caddy**（`docker compose --profile caddy up -d`）

```ini
PUBLIC_URL=https://auth.example.com
TRUST_CLOUDFLARE_IPS=false
```

**Cloudflare Tunnel**（`cloudflared` 服务）

```ini
PUBLIC_URL=https://auth.example.com
TRUST_CLOUDFLARE_IPS=true
CLOUDFLARE_TUNNEL_TOKEN=<connector token>
```

Compose 已经信任 Caddy 和连接器，所以两者都不需要 `TRUSTED_PROXIES`。

**你已有的反向代理**：设置 `PUBLIC_URL`，并把代理的地址写入 `TRUSTED_PROXIES_EXTRA`，做法同
[安装，方案 C](Installation.md#option-c-a-reverse-proxy-you-already-run)。

## Discord

1. 在 [Discord Developer Portal](https://discord.com/developers/applications) 中创建一个应用。在 **OAuth2 → Redirects** 下添加
   `PUBLIC_URL/discord/callback`（例如 `https://auth.example.com/discord/callback`）。
2. 在 **Bot** 下重置并复制令牌。不需要任何特权 intents。
3. 把四个 `DISCORD_*` 设置写入 `.env`，然后运行 `docker compose up -d`。
4. 打开**系统管理 → 访问控制**。如果机器人还不在你的服务器中，那里的横幅上有一个带正确权限（Manage Roles、Manage Nicknames、
   Create Instant Invite）的 **Invite the bot** 链接。
5. 在 Discord 的**服务器设置 → 身份组**中：把机器人的身份组拖到 Sovrel 要分配的所有身份组**之上**。位于它之上的身份组在
   Sovrel 中显示为“(above the bot's role)”，无法选择。
6. 在访问控制中，为某个 State 或群组选择一个 Discord 身份组。飞行员在**已连接服务**上关联他们的账户。

Sovrel 只会添加或移除你映射到 State 或群组的身份组；成员的其他身份组不受影响。机器人永远无法修改服务器所有者的昵称，
所以所有者会看到“Nickname not set”；这没有影响。

## 用 Sovrel 登录（OIDC）

这不需要额外的设置。其他应用使用的 issuer 就是 `PUBLIC_URL`。签名密钥由 Sovrel 创建，并用 `VAULT_MASTER_KEYS` 加密封存；
丢失这个密钥意味着 Sovrel 无法再签发 ID 令牌，直到你在**系统管理 → OIDC 客户端**上轮换签名密钥（这需要当前正在使用的保险库密钥）。

在**系统管理 → OIDC 客户端**上注册每个应用。步骤和示例客户端见[运维 → OIDC 客户端](Access-Control.md#oidc-clients-sign-in-with-sovrel)。

## 检查你的设置

以超级管理员身份登录，打开**系统管理 → IT 运维**。它会显示公开 URL、Sovrel 期望的回调地址、已导入的静态数据版本，
以及它如何看待你的连接：客户端 IP、协议，以及你的代理是否受信任。它还会对常见错误发出警告。每条警告都在
[故障排除 → IT 运维警告](Troubleshooting.md#it-page-warnings)中有解释。

服务器日志从不打印机密。启动时它会记录 EVE client id，但绝不会记录 secret。
