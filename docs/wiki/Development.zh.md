<!-- Development.md 的简体中文译文（草稿，尚未经母语者审校）。修改 Development.md 时请同步更新此页。 -->

# 开发

写给参与开发 Sovrel 本身的人。这里的从源码构建仅用于开发：要安装和运行 Sovrel，请看[安装](Installation.md)。

## 目录结构

```
crates/
  core-api/       Axum server: SSO, sessions, state engine, vault, admin and leader APIs,
                  account overview, Discord, Cloudflare tunnel setup (Admin → Tunnel),
                  add-on host, embedded web app
  esi-engine/     ESI client (ETag cache, rate limits, error budget), job queue, SDE importer,
                  name resolution
  shared-models/  Shared SQLx / serde types
  addon-kit/      The sovrel-addon kit: templates, build, pack, sign, dev
  installer/      The installer (the sovrel-installer image): setup, update, backups, doctor
  setup/          The setup questions and generated secrets, shared by both kinds of install
  backup/         Encrypted backups and restores: the backup image's program, and `sovrel backup`
  winsvc/         Sovrel's Windows services
  release-verify/ Checks that a file was signed by the release workflow (Sigstore, offline)
migrations/       SQLx migrations, applied by `core-api migrate`
web/              React 19 + Vite + Tailwind 4 (built into core-api)
addons/           Add-ons that come with Sovrel: R3V-Coin, Fleet Activity, Structure Fuel
examples/addons/  Example add-ons (starter, hello, zkill-feed)
integrations/     The Alliance Auth exporter (MIT)
docs/             The docs site (wiki/), plus design notes, decisions and threat
                  model, which are kept on GitHub and not published on the site
```

## 构建

Linux：

```bash
(cd web && npm install && npm run build)   # first: core-api embeds web/dist
cargo build --release -p core-api
```

Windows：

```powershell
cd web; npm install; npm run build; cd ..   # first: core-api embeds web/dist
cargo build --release -p core-api
```

不需要任何系统库：TLS 和通行密钥的加密都是纯 Rust（rustls、RustCrypto），所以在 Linux 和 Windows 上都不用安装 OpenSSL。有 C 编译器就够了（Debian 或 Ubuntu 上是 `build-essential`，Windows 上是 Visual Studio Build Tools）。

发布版二进制文件自己提供网页应用。它从环境变量读取设置，或从启动目录（或任一上级目录）中的 `.env` 文件读取。

## 本地镜像

要按运维人员运行 Sovrel 的方式试验某个改动，请构建镜像并让 Compose 使用它：

```bash
docker build -t sovrel:dev .
```

然后在 `.env` 中设置 `SOVREL_IMAGE=sovrel:dev` 并运行 `docker compose up -d`。正式发布从不这样做：
`.github/workflows/release.yml` 会从 `v*` 标签构建、签名并发布镜像。

## 测试

```powershell
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

需要 PostgreSQL 的测试在未设置 `DATABASE_URL` 时会被跳过。MFA 的数据库测试在 CI 中是例外：
当 `CI=true` 且未设置 `DATABASE_URL` 时，它们会失败，而不是跳过。请把它指向一个**一次性**数据库：测试会自行应用迁移，
队列测试会清空 `background_jobs`。`SDE_LIVE=1` 还会对 CCP 当前的 SDE 运行一次实际导入。

Linux：

```bash
docker run -d --name sovrel-pg -e POSTGRES_USER=sovrel_owner -e POSTGRES_PASSWORD=devpass -e POSTGRES_DB=sovrel -p 127.0.0.1:55432:5432 postgres:18-alpine
at='@'
export DATABASE_URL="postgres://sovrel_owner:devpass${at}127.0.0.1:55432/sovrel"
cargo test --workspace
```

Windows：

```powershell
docker run -d --name sovrel-pg -e POSTGRES_USER=sovrel_owner -e POSTGRES_PASSWORD=devpass -e POSTGRES_DB=sovrel -p 127.0.0.1:55432:5432 postgres:18-alpine
$at = '@'
$env:DATABASE_URL = "postgres://sovrel_owner:devpass$($at)127.0.0.1:55432/sovrel"
cargo test --workspace
```

### 路由权限

`crates/core-api/src/routes/scan.rs` 会读取源代码中的每个 `.route(`，并以没有任何权限的成员身份调用它。每个路由必须属于以下之一，否则 `cargo test` 会失败：

- 在其路由器上由 `rbac::require_perm`（或 `require_superadmin`）保护，在处理函数运行之前就返回 403。处理函数自己返回的 403 不算。
- 列在 `routes.rs` 的 `PUBLIC_ROUTES`（不需要会话）、`MEMBER_SELF_ROUTES`（成员自己的内容）或 `OWNED_ROUTES`（属于某人的内容，由处理函数检查）中，并写明原因。对于 `OWNED_ROUTES`，扫描还会请求另一名飞行员的真实数据，回答必须是 403 或 404，且不能改变任何内容。

## 本地运行

- **服务器**：在仓库目录中放一个 `.env`，运行 `cargo run -p core-api`。它监听 `:8080`。下面是一个最小配置，
  使用上面的测试数据库，以及回调地址为 `http://localhost:8080/sso/callback` 的 EVE 应用：

    ```ini
    DATABASE_URL=postgres://sovrel_owner:devpass@127.0.0.1:55432/sovrel
    SOVREL_DEV_SINGLE_ROLE=true
    VAULT_MASTER_KEYS=1:<64 hex characters, from: openssl rand -hex 32>
    EVE_CLIENT_ID=<your EVE application's client id>
    EVE_CLIENT_SECRET=<its secret key>
    PUBLIC_URL=http://localhost:8080
    ```

    设置 `SOVREL_DEV_SINGLE_ROLE=true` 时，同一个角色既可以迁移也可以提供服务，Sovrel 会在启动时迁移。
    只在开发数据库上这样用。否则先运行迁移（设置 `DATABASE_MIGRATE_URL` 后运行 `cargo run -p core-api -- migrate`）；
    表结构与构建不一致时 Sovrel 拒绝启动，并说明差在哪个方向。

- **带热重载的网页应用**：在 `web/` 中运行 `npm run dev`（端口 5173）。它会把 `/api`、`/sso`、`/discord`、`/.well-known`
  和 OIDC 端点（`/oauth/authorize`、`/token`、`/revoke`、`/jwks`、`/userinfo`、`/end_session`）代理到 `:8080`。
  `/oauth/consent` 和 `/oauth/logout` 是网页应用的页面，由 Vite 提供。
  - 这样做时请设置 `PUBLIC_URL=http://localhost:5173`。
  - 否则 SSO 回调会落到 8080，同源检查会拒绝从 5173 发出的更改。
- 请访问 `localhost`，不要用 `127.0.0.1`：浏览器把它们当作不同的网站。

## EVE 名称

ID 在服务器上转换成名称。

- **来自 CCP 的 SDE**：类型、分组、类别、星系、星座、星域和势力。启动时导入，之后每 6 小时检查一次。
  全新安装在首次导入完成前显示原始 ID，大约需要 10 秒。
- **来自 ESI `/universe/names`**：角色、军团、联盟。它们在 `eve_entity_names` 中缓存 7 天。
- **空间站**：`GET /universe/stations/{id}/`（公开）。同样方式缓存。
- **玩家建筑**：先用军团建筑扫描里已经存下的名称，否则调用 `GET /universe/structures/{id}/`。
  首次登录不请求 `esi-universe.read_structures.v1`（只请求身份）。授予 Skills & clones、Location & ship、
  Assets、Contracts、Market orders 或 Find stations and structures 时才会请求它。旧令牌仍能打开页面。
  用该角色再登录一次、CCP 加上这个范围之后才会出现名称。先用资产所有者的令牌，再试最多三名已授予该范围、
  可能可以停靠的成员。名称缓存 7 天，所有人共用。403 只为该角色缓存一天。谁都查不到时，如果知道星系，
  页面显示“&lt;星系&gt; 中的未知建筑”，ID 在提示里。
- **供网页应用使用**：已登录的客户端可以调用 `GET /api/v1/universe/names?ids=…` 和
  `GET /api/v1/universe/types?ids=…`，每次最多 1000 个 ID。

## 背景审查的检查

公开发布的构建没有启用任何规则，所以在管理员添加之前，报告一直是空的。在系统管理 → 背景审查 → 规则里编写规则，或加入可选的起始包。起始包在你启用之前保持关闭。规则包以 JSON 导入和导出。Reporter 是这段代码的内部名称（`crates/core-api/src/reporter/checks.rs`）。

一条规则有名称、说明、严重程度（low、medium 或 high）、范围（applicant、member 或 both）以及是否启用。条件成立时规则成立。条件用 AND 或 OR 组合，可以分组一次。从列表里选条件类型并填写字段。金额或时间窗口可以是带单位的数字，也可以是同一页上的某个阈值。

条件类型包括：ISK 转账、邮件、军团跳槽、在列出的军团或联盟中的时间、联系人声望、多名角色聚在同一个外部军团、属于黑名单或敌对团体、合同、有资产行时的资产价值、存有生日时的角色年龄、存有技能时的技能点、被监视的联系人，以及击杀邮件。

保存会把规则写入数据库。开关用来启用。测试针对一名角色运行，不会写入发现。导出下载带版本的 JSON 包。导入会先检查整个文件。未知的条件类型或超出范围的值会拒绝该文件，其中的内容都不会保存。

这个页面可以加入一套起始规则。它们是通用的，不是为某一个联盟写的，在你启用之前保持关闭。

规则作为数据存在你的数据库里。它们不会编译进二进制文件，也不需要公开。导出的文件由你自己保存。要不要把它导入另一套安装是可选的。

`SOVREL_REPORTER_CHECKS` 不再被编译进去。如果这个变量还在，构建会给出警告，Sovrel 启动时会记一条错误然后继续运行。可以的话请删掉它。阈值在同一页设置：[配置](Configuration.md#background-check-thresholds)。

一次运行只读取 Sovrel 已经存下的数据。它不调用 ESI，因此不消耗 ESI 错误预算。单独的公开军团历史查询在预算偏低时仍会停止。接口需要 `reporter.manage`。没有会话时返回 401。没有该权限时返回 403。

## 约定

- **页面**：新模块使用 `web/src/index.css` 中的设计令牌（`bg-surface`、`border-line`、`text-accent`…），
  绝不使用十六进制颜色。列表每页 50 条，页面绝不能显示示例数据。
- **服务器**：管理员或领导做出的每项更改都写入 `audit_logs`，每次写入都会检查请求的来源。
- **提交**：任何安装或行为上的改动，都要在同一个提交中更新维基。
- **CI**：每个拉取请求会运行什么，以及私有分叉如何使用自托管运行器，见
  [CI and branch protection](https://github.com/Thrainkrilleve/Sovrel/blob/main/docs/security/ci.md)。
