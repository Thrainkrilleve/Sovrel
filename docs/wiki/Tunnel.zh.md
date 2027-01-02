<!-- Tunnel.md 的译文。草稿，未经母语者审阅。 -->

# 隧道

隧道已经存在之后，系统管理 → 隧道做什么。创建隧道在安装指南里。

**没有使用 Docker？** 本页列出的是 Docker 命令。[不用 Docker 时该运行什么](Operations.md#without-docker)。

## 隧道

**系统管理 → 隧道**（仅限超级管理员）创建 Cloudflare 隧道及其 DNS 记录；见[安装，方案 A](Installation.md#option-a-cloudflare-tunnel-no-open-ports)。
`cloudflared` 是一个独立的容器。这个页面不会启动它，也不显示连接器的日志。

- **Create** 会保存 Cloudflare API 令牌（用保险库密钥加密封存），并只显示一次连接器令牌，不保存它。把连接器令牌填入
  `CLOUDFLARE_TUNNEL_TOKEN`，然后运行 `docker compose up -d`。公共主机名的服务是 `http://sovrel:8080`。
- **Change** 把隧道迁移到另一个主机名。令牌留空则使用已保存的令牌，粘贴新令牌则替换它（例如在 Cloudflare 重新生成令牌之后）。
  把新的连接器令牌复制到 `CLOUDFLARE_TUNNEL_TOKEN`。
- **Remove** 用已保存的令牌在 Cloudflare 删除隧道及其 DNS 记录，并删除已保存的令牌。如果 Cloudflare 拒绝了其中一部分（仍有连接，或令牌已被撤销），
  页面会列出还需要手动删除的内容。请先用 `docker compose stop cloudflared` 停止连接器。Sovrel 内部没有关闭连接器的按钮。
- **轮换保险库密钥**时，已保存的 API 令牌会在 Sovrel 启动时转用新密钥（日志中出现“Cloudflare API token re-sealed with the new vault key”）。
  如果加密它的那个密钥被先移除了，页面会再次要求提供令牌。
- 用 `docker compose restart cloudflared` 重启连接器。

每项更改都会记录在审计日志中（`tunnel.*`）。设置了 `CLOUDFLARE_TUNNEL_TOKEN`（连接器令牌，即那串很长的 `eyJ...`，而不是隧道 ID）时，
页面保持只读；请改在 Cloudflare 控制台中修改隧道。公共主机名的服务必须是 `http://sovrel:8080`。
