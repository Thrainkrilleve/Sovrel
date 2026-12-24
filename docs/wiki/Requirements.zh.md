<!-- Requirements.md 的简体中文译文（草稿，尚未经母语者审校）。修改 Requirements.md 时请同步更新此页。 -->

# 要求

## 服务器

Sovrel 运行在 Docker 中。Docker Compose 会替你启动 Sovrel、PostgreSQL 18 和备份服务，所以不需要再安装别的东西。


**不用 Docker 的 Linux（预览版）：** Debian 12 或 13，或 Ubuntu 24.04 或 26.04，`amd64` 或 `arm64`，运行在虚拟机或真实服务器上。setup 会从各厂商的软件源安装 PostgreSQL 18，以及你选择的 Caddy 或 `cloudflared`。内存、磁盘和网络要求与下文相同，只是不需要 Docker。参见[不用 Docker 的 Linux](Linux.md)。

**不用 Docker 的 Windows（预览版）：** x64 上的 Windows Server 2022 或 2025、Windows 11，或 Windows 10 22H2。setup 会安装 PostgreSQL 18，以及你选择的 Caddy 或 `cloudflared`。内存和网络要求与下文相同，只是不需要 Docker；请留出 20 GB 可用磁盘空间。参见[不用 Docker 的 Windows](Windows.md)。

| | 最低 | 推荐 |
|---|---|---|
| 操作系统 | 装有 Docker Engine 或 Docker Desktop 的 64 位 Linux；装有 Docker Desktop（WSL 2）的 Windows 10/11 | Linux（Debian/Ubuntu LTS） |
| Docker | Docker Compose v2.24 或更新版本（`docker compose version`）。早于 2.23.1 的版本无法读取 compose 文件中内嵌的 `configs:` 条目。 | 最新的 Docker 版本 |
| 架构 | `amd64` 或 `arm64`（发布镜像同时支持两者） | |
| CPU / 内存 | 1 vCPU / 1 GB（另加 PostgreSQL 所需） | 2 vCPU / 4 GB |
| 磁盘 | 2 GB 可用空间（导入静态数据后数据库约 20 MB，并随飞行员增多而增长），另加每日备份所需空间 | 20 GB SSD |

Compose 运行的每个镜像都已发布并签名：Sovrel、备份服务（PostgreSQL 的工具加上 `age` 和它自己的备份程序）以及 `cloudflared` 连接器。服务器上不编译、不构建任何东西。仓库的 git 检出则会在本地构建备份和连接器镜像（[安装 → 从 git 检出安装](Installation.md#from-a-git-checkout)）。如果要为修改代码而自己构建 Sovrel，见[开发](Development.md)。

## 网络

**入站**：一个飞行员能访问的 HTTPS 地址，例如 `https://auth.example.com`。Sovrel 本身在反向代理或隧道后面
监听普通 HTTP（默认端口 8080），由代理或隧道处理 HTTPS。见[安装，第 4 步](Installation.md#4-put-it-behind-https)。

**出站**（HTTPS，端口 443），从服务器到：

| 主机 | 用途 |
|---|---|
| `login.eveonline.com` | EVE SSO 登录和签名密钥 |
| `esi.evetech.net` | 角色归属、名称，以及之后的所有 ESI 数据 |
| `sde.evetech.net` | CCP 的静态数据（物品、星系、星域），启动时读取，之后每 6 小时检查一次 |
| `www.cloudflare.com` | 仅当 `TRUST_CLOUDFLARE_IPS=true`：每天刷新 Cloudflare 的 IP 范围 |
| `discord.com` | 仅在使用 Discord 集成时：账户关联、角色和昵称 |
| Cloudflare 的隧道网络 | 仅在使用 Cloudflare Tunnel 时（`cloudflared` 服务；出站端口 7844，或以 443 作为备用） |
| `ghcr.io` | 拉取已签名的镜像：安装程序、Sovrel、备份服务和连接器 |
| Docker Hub（`registry-1.docker.io`） | 拉取 PostgreSQL 和 Caddy 镜像 |
| `api.cloudflare.com` | 仅在 系统管理 → 隧道 页面创建、修改或删除隧道时 |
| `api.github.com` | 每天检查 Sovrel 是否有新版本，除非设置了 `UPDATE_CHECK=off`（见[遥测](Telemetry.md#update-check)） |
| 遥测接收端 | 仅当超级管理员开启每日使用报告时（见[遥测](Telemetry.md)） |

飞行员的浏览器还会从 `images.evetech.net` 加载头像和徽标。

## 你需要的账户

- 在 <https://developers.eveonline.com> 上的 **EVE Online 开发者应用**（免费；任何 EVE 账户都可以创建）。
  见[安装，第 1 步](Installation.md#1-register-an-eve-application)。
- 用于公开地址的**域名**（推荐；使用 HTTPS 时必需）。
