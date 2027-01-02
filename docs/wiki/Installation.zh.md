<!-- Installation.md 的简体中文译文（草稿，尚未经母语者审校）。修改 Installation.md 时请同步更新此页。 -->

# 安装

运行 Sovrel 有三种方式。得到的都是同一个 Sovrel，带有 PostgreSQL 18、每日加密备份，以及（如果需要）通过 Caddy 或
Cloudflare Tunnel 提供的 HTTPS。

| | 适合你，如果 | 指南 |
|---|---|---|
| **Docker** | 你已有 Docker，或者不确定该选哪个。这是默认方式，测试也最充分。 | 本页 |
| **不用 Docker 的 Linux**（预览版） | 你有一台 Debian 或 Ubuntu 服务器，并且不想在上面装 Docker，例如一台小型 VPS。 | [不用 Docker 的 Linux](Linux.md) |
| **不用 Docker 的 Windows**（预览版） | 你的服务器运行 Windows Server 2022 或 2025，并且不想在上面装 Docker。 | [不用 Docker 的 Windows](Windows.md) |

*预览版*的意思是：它是 v0.7.0 新增的，使用时间不如 Docker 长。Windows 程序还没有代码签名。
我们测试过哪些系统，见[要求](Requirements.md#what-we-have-tested)。

**本页其余内容针对 Docker。**安装程序会写好 Compose 需要的两个文件，所以你不需要克隆任何东西，也不需要手动生成密钥。
预计需要 20 分钟左右，请先查看[要求](Requirements.md)：Docker 和 Compose 2.24 或更新版本。

1. [注册 EVE 应用](#1-register-an-eve-application)
2. [运行安装程序](#2-run-the-installer)
3. [首次启动](#3-first-start)
4. [放到 HTTPS 后面](#4-put-it-behind-https)
5. [用设置链接成为超级管理员](#5-become-superadmin-with-the-setup-link)
6. [最终检查](#6-final-checks)

开始之前，先决定飞行员如何访问 Sovrel。EVE 会把他们送回 `PUBLIC_URL`，所以只有当这个地址能到达服务器时，
用 EVE 登录才能成功。

| 方式 | 你需要 | `PUBLIC_URL` |
|---|---|---|
| 在自己的电脑上试用 | 什么都不需要 | `http://localhost:8080` |
| [Cloudflare Tunnel](#option-a-cloudflare-tunnel-no-open-ports) | 一个托管在 Cloudflare 上的域名。无需开放端口。 | `https://auth.example.com` |
| [内置 Caddy](#option-b-caddy-built-in-automatic-certificates) | 80 和 443 端口，以及指向这里的 DNS | `https://auth.example.com` |
| [你已有的代理](#option-c-a-reverse-proxy-you-already-run) | 该代理，转发到 `127.0.0.1:8080` | `https://auth.example.com` |

## 1. 注册 EVE 应用

1. 打开 <https://developers.eveonline.com>，登录，进入 **Applications**，选择 **Create new application**。
2. **Connection type**：*Authentication & API Access*。
3. **Permissions (scopes)**：添加 Sovrel 可能请求的所有权限范围。登录只请求身份和军团角色；其他类别由飞行员之后分享，
   而 EVE 会拒绝应用未允许的任何请求。你在**系统管理 → 组织 → What Sovrel asks pilots for**中关闭的类别永远不会被请求。
   完整列表（那个页面会显示实际使用的确切集合）：

    ```text
    publicData esi-characters.read_corporation_roles.v1 esi-skills.read_skills.v1 esi-skills.read_skillqueue.v1 esi-clones.read_clones.v1 esi-clones.read_implants.v1 esi-universe.read_structures.v1 esi-location.read_location.v1 esi-location.read_ship_type.v1 esi-location.read_online.v1 esi-characters.read_contacts.v1 esi-characters.read_standings.v1 esi-killmails.read_killmails.v1 esi-corporations.read_contacts.v1 esi-alliances.read_contacts.v1 esi-wallet.read_character_wallet.v1 esi-assets.read_assets.v1 esi-contracts.read_character_contracts.v1 esi-search.search_structures.v1 esi-mail.read_mail.v1 esi-markets.read_character_orders.v1 esi-characters.read_notifications.v1 esi-fleets.read_fleet.v1 esi-fittings.read_fittings.v1 esi-fittings.write_fittings.v1
    ```

    如果领导要连接军团钱包（管理 → 军团钱包），还要添加 `esi-wallet.read_corporation_wallets.v1`；如果要连接建筑
    （行动 → 建筑），还要添加 `esi-corporations.read_structures.v1`。只有这些连接时的登录会请求它们。

    之后也可以再添加；飞行员下次登录时会获得新的权限范围。

4. **Callback URL**：你的公开地址加上 `/sso/callback`。它必须与 `PUBLIC_URL` 完全一致，包括 `https://`，且末尾没有斜杠：
    - 生产环境：`https://auth.example.com/sso/callback`
    - 本地测试：`http://localhost:8080/sso/callback`
5. 保存。复制 **Client ID** 和 **Secret Key**。

**Secret Key** 是**机密**。把它保存在密码管理器中。如果泄露，在同一页面重新生成，并更新 `EVE_CLIENT_SECRET`。

## 2. 运行安装程序

为 Sovrel 新建一个空文件夹，并在其中启动安装程序。只需一行，bash 和 PowerShell 通用：

```bash
mkdir sovrel && cd sovrel
docker run --rm -it --pull always -p 127.0.0.1:9000:9000 -v "${PWD}:/work" -v /var/run/docker.sock:/var/run/docker.sock ghcr.io/thrainkrilleve/sovrel-installer:latest
```

在 Linux 上，如果你的账户不在 `docker` 组中，请在前面加上 `sudo`。

它会在终端中打开一个菜单（方向键和回车）。选择适合你的方式：

- **改用浏览器页面。** 安装程序会打印一个链接。在这台电脑的浏览器中打开它，Windows 或 Linux
  桌面均可。在没有屏幕的服务器上，先在你的电脑上运行
  `ssh -L 9000:localhost:9000 你@服务器`，然后在那里打开链接。该页面只能从这台电脑、并且只能
  通过这个链接使用。如果端口 9000 已被占用，请修改 `-p 127.0.0.1:9000:9000` 中的第一个数字
  （例如 `9009:9000`）；打印出的链接会随之改变。
- **在此文件夹中安装 Sovrel**，直接在终端中完成。

无论哪种方式，它都会询问：

- EVE 应用的 **Client ID** 和 **Secret Key**（第 1 步），
- 飞行员将使用的地址（`PUBLIC_URL`），
- HTTPS 的提供方式：Cloudflare Tunnel、内置 Caddy、你自己的代理，或者不用（在自己的电脑上试用），
- 使用隧道时，如果已有连接器令牌则填入（留空可稍后在 Sovrel 中创建隧道），
- 可选：谁在运营这个网站，以及飞行员如何就自己的数据联系他们，显示在隐私政策页面上（`SITE_OPERATOR`、`SITE_CONTACT`；之后也可以在 `.env` 中添加）。

它会在文件夹中写入三样东西：`docker-compose.yml`、`.env` 和一个空的 `backups/`。`.env`
中包含随机生成的数据库密码、保管库密钥、新备份密钥的公钥部分，以及一次性的设置令牌。使用
Caddy 时，它还会设置 `COMPOSE_PROFILES=caddy`。使用隧道时，它会设置
`TRUST_CLOUDFLARE_IPS=true`。这些文件属于你而不是 root，并且 `.env` 只有你能读取。

然后它会**只显示一次**两个机密：

- **备份私钥**（`AGE-SECRET-KEY-PQ-1…`），这是唯一能解密备份的东西。它不会写入任何文件。
- **保管库密钥**（`VAULT_MASTER_KEYS`，也在 `.env` 中）。如果丢失，每个飞行员都需要重新登录。

把两者都存进密码管理器，不要放在服务器上，然后确认。它们是不同的密钥，恢复时两者都需要
（[Backups](Backups.md)）。

**同一台电脑上的第二个测试安装**（页面上的“与另一个安装并存的测试安装”，或在 `init` 时使用
`-e INSTALL_NAME=test`）会拥有自己的容器、数据库、端口和网络范围，因此
不会影响第一个安装。请为它使用单独的文件夹。如果你没有指定端口（`-e INSTALL_PORT=8093`），
安装程序会从 8091 起选一个空闲端口；已被其他容器占用的端口会被拒绝；`http://localhost`
地址会改用该端口。如果这个 Docker 上已经运行着另一个安装，没有名称的安装会被拒绝，终端菜单
会改为询问名称和端口。

**不使用菜单或页面时**，同一个镜像也接受命令。加上 `-e` 提供答案即可无需提问地运行：

| 命令 | 作用 |
|---|---|
| `init` | 在此文件夹中新建安装（会提问，或读取 `-e EVE_CLIENT_ID=… -e EVE_CLIENT_SECRET=… -e PUBLIC_URL=… -e HTTPS=…`） |
| `start` | 下载镜像并启动 Sovrel，然后等待它变为健康状态 |
| `status` | 正在运行的服务和最新的备份 |
| `update [--check] [--yes]` | 更新到此安装程序对应的版本（[Upgrading](Upgrading.md)） |
| `backup` | 立即备份，并生成异地副本 |
| `backup-key` | 为没有备份密钥的安装生成密钥对。需要 `-it`：私钥只显示一次，且只在终端中显示 |
| `restore [<name>] [--yes]` | 不带名称：列出备份文件夹中的备份。带名称：先备份当前数据库，再用该备份替换它（见[备份](Backups.md#restore)） |
| `logs [--tail N]` | Sovrel 的日志 |
| `ui` | 浏览器页面 |
| `menu` | 菜单 |

例如：`docker run --rm -v "${PWD}:/work" -v /var/run/docker.sock:/var/run/docker.sock ghcr.io/thrainkrilleve/sovrel-installer:latest status`。

之后的所有更改都在 `.env` 中进行。[Configuration](Configuration.md) 解释了每项设置。

## 3. 首次启动

安装写入完成后，安装程序会提示启动 Sovrel（页面上的**启动 Sovrel**，或菜单中的提问）。它会
下载已签名的镜像、启动它们，并等待每个服务报告健康。手动操作如下：

```bash
docker compose up -d
docker compose logs -f sovrel
```

`migrate` 服务以表结构所有者身份创建数据表后退出，然后 Sovrel 启动。正常的首次启动会依次输出：

```text
EVE SSO configured client_id=…
PostgreSQL connected; the schema is current migration=…
No superadmin yet. Open this setup link and sign in with EVE to become superadmin: …
Sovrel core-api listening bind=0.0.0.0:8080 public_url=https://auth.example.com
New CCP SDE release detected; importing …
SDE import committed release=… types=… systems=…
```

静态数据导入需要 10–60 秒。完成之前，物品和星系会显示为数字。Sovrel 现在运行在
`http://localhost:8080`，只能在服务器上访问。备份服务会立即进行第一次备份。运行后，
`docker compose ps` 会显示它为 `healthy`。

如果它因错误而停止，安装程序会显示该错误。请在 [Troubleshooting](Troubleshooting.md#server-wont-start)
中查找。最常见的是端口已被占用：在 `.env` 中设置 `SOVREL_PORT` 后重新启动。

## 4. 放到 HTTPS 后面

Sovrel 使用明文 HTTP，Compose 只在 `127.0.0.1` 上发布它。必须由前面的某个组件提供 HTTPS。
如果只是在自己的电脑上测试，可以跳过这一步。

### 方案 A：Cloudflare Tunnel（无需开放端口）

`cloudflared` 作为独立的 Compose 服务运行，只持有连接器令牌：没有保险库密钥、没有数据库密码，也没有通往 PostgreSQL 的路由。
你需要一个 DNS 托管在 Cloudflare 上的域名。你不需要在路由器上开放任何端口；连接器会主动连接 Cloudflare。

**使用 Cloudflare 控制台中的连接器令牌**（Zero Trust → Networks → Tunnels → Create a tunnel，Cloudflared）：
给隧道添加一个公共主机名（`auth.example.com`），其服务为 `http://sovrel:8080`。令牌是控制台安装命令中那串很长的
`eyJ…`，而不是隧道 ID。如果你已经把它交给了安装程序，就完成了。否则把它填入 `.env` 中的 `CLOUDFLARE_TUNNEL_TOKEN`，
然后运行 `docker compose up -d`。

**或者让 Sovrel 创建隧道。** Sovrel 可以创建隧道、它的公共主机名和 DNS 记录。在隧道存在之前，EVE 无法把你送回
`https://auth.example.com`，所以请在服务器上用[本地管理员账户](Local-Admin.md)登录，而不是用 EVE。

1. 在 <https://dash.cloudflare.com/profile/api-tokens> 创建一个 Cloudflare API 令牌（**Create Token → Create Custom Token**），
   授予以下三项权限，并把 **Zone Resources** 限制为 Sovrel 要使用的域名：
    - Account › **Cloudflare Tunnel** › Edit（也叫 **Cloudflare One Connector: cloudflared** › Write）
    - Zone › **DNS** › Edit
    - Zone › **Zone** › Read
2. 创建本地管理员账户：`docker compose exec sovrel core-api admin init`。
3. 在服务器上打开 `http://localhost:8080/admin-login`，登录，然后打开**系统管理 → 隧道**。
   输入主机名（`auth.example.com`），粘贴 API 令牌，然后点击 **Create the tunnel**。
   如果这个名字已经有 DNS 记录，Sovrel 会停下来并提示。只有在旧记录可以删除时才选择 **Replace the record**。
4. 页面会**只显示一次**连接器令牌。把它填入 `.env` 中的 `CLOUDFLARE_TUNNEL_TOKEN`，然后运行 `docker compose up -d`。

Sovrel 用保险库密钥加密保存 API 令牌，所以以后更改主机名或删除隧道时不需要再提供它。**Remove** 会在 Cloudflare
删除隧道及其 DNS 记录。当 `PUBLIC_URL` 指向隧道时，服务器本机上仍可以使用 `http://localhost:8080`，
所以即使隧道故障，你也不会被锁在外面。更多内容见[隧道](Tunnel.md)页面。

### 方案 B：Caddy（内置，自动证书）

把域名的 DNS 指向服务器，并向它开放 80 和 443 端口。如果你在安装程序中选择了 `caddy`，`.env` 中已经有
`COMPOSE_PROFILES=caddy`，`docker compose up -d` 也已经启动了 Caddy。它会自己为 `PUBLIC_URL` 中的地址获取证书。
否则，在 `.env` 中设置 `COMPOSE_PROFILES=caddy`，然后运行 `docker compose up -d`。

### 方案 C：你已有的反向代理

同一台服务器上的代理（nginx、你自己的 Caddy、Traefik）可以转发到 `http://127.0.0.1:8080`（`.env` 中的 `SOVREL_PORT` 可以改端口）。
它必须发送 `X-Forwarded-For` 和 `X-Forwarded-Proto`，例如在 nginx 中：

```nginx
location / {
    proxy_pass http://127.0.0.1:8080;
    proxy_set_header Host $host;
    proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
    proxy_set_header X-Forwarded-Proto $scheme;
}
```

到已发布端口的连接会从 Docker 网络的网关到达 Sovrel，而 Compose 默认不信任这个网关，所以在你把它列出来之前，
Sovrel 会忽略这些请求头。登录后打开**系统管理 → IT 运维**：它会把这个地址显示为“Connecting peer”。把它写入 `.env`，
然后运行 `docker compose up -d`：

```ini
TRUSTED_PROXIES_EXTRA=<connecting peer>
```

Caddy（方案 B）不需要这一步。

**无论选择哪种方案**：`PUBLIC_URL` 必须是飞行员输入的确切地址，EVE 应用的回调必须是 `PUBLIC_URL/sso/callback`。
登录之后（下一步），打开**系统管理 → IT 运维**。它应该显示 `Detected protocol: https`，并且没有任何警告。

## 5. 用设置链接成为超级管理员

打开安装程序显示的设置链接：`PUBLIC_URL/sso/setup?token=…`。在被使用之前，它也会出现在 `docker compose logs sovrel` 中。
然后选择 **Sign in with EVE Online**，用你的主角色登录。这个账户会成为超级管理员，Sovrel 会把你带到**安全**页面，
添加通行密钥或安全密钥。管理操作会要求使用它（[管理员 MFA](Admin-MFA.md)）。

这个链接**只能用一次**。用过之后，或只要有任何账户是超级管理员，它就不再起作用，可以从 `.env` 中删除 `SOVREL_SETUP_TOKEN`。
请在你将用来登录的浏览器中打开它。它只能通过 `PUBLIC_URL` 使用，所以请先完成第 4 步。

超级管理员会绕过所有权限检查。其他人可以通过**系统管理 → 用户**获得这个身份，那里会要求使用该通行密钥。
没有设置链接时（安装程序出现之前的安装），先用 EVE 登录，然后在服务器上用你主角色的准确名字运行：

```bash
docker compose exec sovrel core-api superadmin grant "Your Main Name"
```

## 6. 最终检查

- [ ] `https://auth.example.com` 能打开，并且用手机移动数据（在你的网络之外）可以使用 **Sign in with EVE Online**。
- [ ] **系统管理 → IT 运维**显示 Status `ok`、Database `connected`、一个 SDE 版本、protocol `https`，并且没有警告。
- [ ] 关联小号可用：**角色与令牌 → + Link Alt Character**。
- [ ] 备份私钥、保险库密钥和 EVE 密钥都在你的密码管理器中。
- [ ] `docker compose ps` 把 `backup` 服务显示为 `healthy`，并且 `backups/` 中有一个 `sovrel-….dump.age` 文件。已配置异地副本，或者你在服务器之外另存了这个加密文件的副本（[备份](Backups.md#off-site-copy)）。
- [ ] 重启后 Sovrel 能自动恢复。每个服务都设置了 `restart: unless-stopped`，所以只需要 Docker 本身开机启动（在 Docker Desktop 中，打开登录时启动）。

完成。飞行员现在可以在你的公开地址登录了。更新用的还是安装程序那一行命令（[升级](Upgrading.md)）。

## 高级

### 检查镜像

每个发布镜像都由仓库的发布工作流构建，并用 [cosign](https://docs.sigstore.dev/) 签名。cosign 会向一个公开日志查询，
确认该工作流是否从 `v*` 标签或 `main` 上的 Release 按钮构建了这个镜像。请使用 cosign 3 或更新版本：cosign 2 找不到这些签名（“no signatures found”）。不需要下载任何密钥。检查安装程序镜像就覆盖了其中的 compose 文件，
而该文件按摘要固定了 Sovrel、备份和连接器镜像：

```bash
cosign verify ghcr.io/thrainkrilleve/sovrel-installer:<release> \
  --certificate-oidc-issuer https://token.actions.githubusercontent.com \
  --certificate-identity-regexp '^https://github.com/Thrainkrilleve/Sovrel/\.github/workflows/release\.yml@refs/(heads/main|tags/v[0-9][^/]*)$'
```

同一条命令也可以检查 `sovrel`、`sovrel-backup` 和 `sovrel-cloudflared`。结果正常时会列出签名，并说明声明已通过验证。
任何错误都表示该镜像不是由发布工作流构建的：不要运行它。每个镜像还带有 SBOM 和构建来源证明
（`docker buildx imagetools inspect <image> --format '{{ json .Provenance }}'`）。

### 不用安装程序安装

每个版本都附带 `docker-compose.yml`、它的 cosign 包 `docker-compose.yml.sigstore.json`，以及 `env.example`。
使用之前先检查 compose 文件：

```bash
cosign verify-blob docker-compose.yml --bundle docker-compose.yml.sigstore.json \
  --certificate-oidc-issuer https://token.actions.githubusercontent.com \
  --certificate-identity-regexp '^https://github.com/Thrainkrilleve/Sovrel/\.github/workflows/release\.yml@refs/(heads/main|tags/v[0-9][^/]*)$'
```

把 `env.example` 保存为 `.env`，并填写其中标为必填的项。数据库密码只能包含字母和数字。保险库密钥是 `1:` 加上 64 个随机十六进制字符：

```bash
python3 -c "import secrets;print('1:'+secrets.token_hex(32))"
```

在没有 Python 的 Windows 上，用 PowerShell：

```powershell
$b = New-Object byte[] 32; [Security.Cryptography.RandomNumberGenerator]::Create().GetBytes($b); '1:' + -join ($b | % { $_.ToString('x2') })
```

把保险库密钥备份到服务器之外。按照[备份](Backups.md#a-new-backup-key)创建备份密钥。`SOVREL_SETUP_TOKEN` 可以留空，
第 5 步改用 `core-api superadmin grant`；也可以把它设为 32 个或更多随机字母和数字。

### 从 git 检出安装

仓库中的 `docker-compose.yml` 是给检出版本用的：它从检出代码构建备份和连接器镜像，而不是拉取它们，所以在两个版本之间
`main` 也能运行。把 `.env.example` 复制为 `.env`，按上面的方式填写，然后运行 `docker compose up -d --build`。
更新时运行 `git pull` 和同一条命令。不要在检出目录中运行安装程序的 `upgrade`：它会拒绝，因为覆盖受跟踪的 compose 文件会破坏下一次 `git pull`。

### 自己构建 Sovrel

放在 compose 文件旁边的 `docker-compose.override.yml` 可以从你自己的源码构建 Sovrel。给这个构建单独起一个 `image:` 名称。
发布版 compose 文件按摘要固定了 Sovrel，而 Compose 无法给本地构建打上摘要标签：

```yaml
services:
  sovrel:
    build: /path/to/your/Sovrel
    image: sovrel-local:latest
  migrate:
    image: sovrel-local:latest
    pull_policy: never
```

`migrate` 在 Sovrel 启动前用同一个镜像运行数据库迁移，所以必须指向同一个构建；否则它会运行发布版的迁移，
而 Sovrel 会拒绝与自己不一致的表结构。

参见[开发](Development.md)。
