<!-- Requirements.md 的简体中文译文（草稿，尚未经母语者审校）。修改 Requirements.md 时请同步更新此页。 -->

# 要求

## 服务器

Sovrel 可以运行在 Docker 中，也可以不用 Docker 直接运行在 Debian、Ubuntu 或 Windows Server 上。默认是 Docker（[该选哪一种](Installation.md)）。

| | Docker | [不用 Docker 的 Linux](Linux.md)（预览版） | [不用 Docker 的 Windows](Windows.md)（预览版） |
|---|---|---|---|
| 系统 | 装有 Docker Engine 或 Docker Desktop 的 64 位 Linux，或装有 Docker Desktop（WSL 2）的 Windows。推荐 Ubuntu 24.04 或 26.04，我们就在它们上面测试 | Debian 12 或 13，Ubuntu 24.04 或 26.04 | Windows Server 2022 或 2025 |
| 处理器 | `amd64` 或 `arm64` | `amd64` 或 `arm64` | x64 |
| 需要先安装 | Docker 和 Compose v2.24 或更新版本（`docker compose version`）。早于 2.23.1 的版本无法读取 compose 文件中内嵌的 `configs:` 条目。 | 无 | 无 |
| 安装时会添加 | Docker 之外什么都不加：Sovrel、PostgreSQL 18、备份服务和 HTTPS 都是容器 | PostgreSQL 18，以及你选择的 Caddy 或 `cloudflared`，来自各厂商的软件源 | PostgreSQL 18，以及你选择的 Caddy 或 `cloudflared` |

### 我们测试过什么

Sovrel 由一个人维护，所以完整安装并测试过的系统不多。“未测试”一栏中的系统也许可以用，但我们并不确定。如果你试了其中一种，请在 [Discord](https://discord.gg/SpJGhxCha2) 上告诉我们结果。

| | 已测试 | 未测试 |
|---|---|---|
| Docker | `amd64` 上的 Ubuntu 24.04 和 26.04 | Debian 和其他 Linux 系统。使用 Docker Desktop 的 Windows：只在开发 Sovrel 时用过。`arm64`：每个版本都会构建镜像，但没有在上面测试过安装 |
| 不用 Docker 的 Linux | `amd64` 上的 Debian 12 和 13、Ubuntu 24.04 和 26.04；`arm64` 上的 Debian 13 | `arm64` 上的另外三种：程序可以在上面启动，但没有测试过完整安装。其他基于 Debian 的系统 |
| 不用 Docker 的 Windows | Windows Server 2022 和 2025 | Windows 11 和 Windows 10 22H2 |
| 从 Docker 迁移到不用 Docker 的安装 | 在每种安装上各自进行的备份和恢复 | 从一种到另一种的完整迁移 |

### 配置大小

以下是估计值；我们没有测量过某种配置能承载多少飞行员。三种方式的要求相同：

| | 最低 | 推荐 |
|---|---|---|
| CPU / 内存 | 1 vCPU / 1 GB（另加 PostgreSQL 所需） | 2 vCPU / 4 GB |
| 磁盘 | 2 GB 可用空间，不用 Docker 的 Windows 为 3 GB（导入静态数据后数据库约 20 MB，并随飞行员增多而增长），另加每日备份所需空间 | 20 GB SSD |

使用 Docker 时，Compose 运行的每个镜像都已发布并签名：Sovrel、备份服务（PostgreSQL 的工具加上 `age` 和它自己的备份程序）以及 `cloudflared` 连接器。服务器上不编译、不构建任何东西。仓库的 git 检出则会在本地构建备份和连接器镜像（[安装 → 从 git 检出安装](Installation.md#from-a-git-checkout)）。如果要为修改代码而自己构建 Sovrel，见[开发](Development.md)。

## 网络

**入站**：一个飞行员能访问的 HTTPS 地址，例如 `https://auth.example.com`。Sovrel 本身在反向代理或隧道后面
监听普通 HTTP（默认端口 8080），由代理或隧道处理 HTTPS。见[安装，第 4 步](Installation.md#4-put-it-behind-https)。

**出站**（HTTPS，端口 443），从服务器到：

| 主机 | 用途 |
|---|---|
| `login.eveonline.com` | EVE SSO 登录和签名密钥 |
| `esi.evetech.net` | Sovrel 从 EVE 读取的所有内容：名称、军团，以及飞行员分享的数据 |
| `sde.evetech.net` | CCP 的静态数据（物品、星系、星域），启动时读取，之后每 6 小时检查一次 |
| `www.cloudflare.com` | 仅当 `TRUST_CLOUDFLARE_IPS=true`：每天刷新 Cloudflare 的 IP 范围 |
| `discord.com` | 仅在使用 Discord 集成时：账户关联、角色和昵称 |
| Cloudflare 的隧道网络 | 仅在使用 Cloudflare Tunnel 时（`cloudflared` 服务；出站端口 7844，或以 443 作为备用） |
| `ghcr.io` | 使用 Docker 时：拉取已签名的镜像：安装程序、Sovrel、备份服务和连接器 |
| Docker Hub（`registry-1.docker.io`） | 使用 Docker 时：拉取 PostgreSQL 和 Caddy 镜像 |
| `github.com` | 不用 Docker 时：下载 Sovrel 的发布文件。在 Windows 上还有 Caddy 和 `cloudflared` |
| `apt.postgresql.org`、`dl.cloudsmith.io`、`pkg.cloudflare.com` | 不用 Docker 的 Linux：PostgreSQL、Caddy 和 `cloudflared` 的软件包 |
| `get.enterprisedb.com` | 不用 Docker 的 Windows：PostgreSQL 安装程序 |
| `api.cloudflare.com` | 仅在 系统管理 → 隧道 页面创建、修改或删除隧道时 |
| `api.github.com` | 每六小时检查一次 Sovrel 是否有新版本，除非设置了 `UPDATE_CHECK=off`（见[遥测](Telemetry.md#update-check)） |
| 遥测接收端 | 仅当超级管理员开启每日使用报告时（见[遥测](Telemetry.md)） |

飞行员的浏览器还会从 `images.evetech.net` 加载头像和徽标。

## 你需要的账户

- 在 <https://developers.eveonline.com> 上的 **EVE Online 开发者应用**（免费；任何 EVE 账户都可以创建）。
  见[安装，第 1 步](Installation.md#1-register-an-eve-application)。
- 用于公开地址的**域名**（推荐；使用 HTTPS 时必需）。
