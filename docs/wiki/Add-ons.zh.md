<!-- Add-ons.md 的译文。草稿，未经母语者审阅。 -->

# 插件

安装、运行和移除插件。编写插件在单独的页面。

## 插件

**系统管理 → 插件**（`admin.addons.manage`）用于安装插件：任何人都可以编写、在 Sovrel 内部沙箱中运行的功能。插件是一个 WebAssembly 组件。
它只能访问它声明过且经你批准的内容：没有文件、没有环境变量、除你批准的主机外没有网络，也不能访问 Sovrel 自己的任何数据表。

插件可以拥有**自己的 API、存储、页面、后台任务以及对你批准的主机的网络访问**，并且在其包请求且你批准的情况下，可以**读取 Sovrel 的成员**、
为分享了相应内容的角色**借用 ESI**，以及**向你选择的 Discord 频道发帖**。

### 安装

1. **粘贴插件的链接**并点击 **Read from link**，或**上传**它的 `.sovrel-addon` 文件。此时还不会安装任何东西。
   Sovrel 自带插件的链接和分步说明（英文）：[插件文件夹](https://github.com/Thrainkrilleve/Sovrel/tree/main/addons#readme)。
2. **阅读审查信息**：名称、作者、版本和签名密钥的指纹，然后用平实的语言列出它请求的一切，以及任何问题。签名与文件不符，
   或代码不是 Sovrel 插件的包无法安装。
3. **安装**。它会要求你的通行密钥。未签名的包需要勾选“I trust this package without a signature”。

第一次安装会记住签名密钥。用不同密钥签名的更新会以红色显示，并需要勾选“Accept the new signing key”；只有作者告诉过你他换了密钥时才接受。
更新会列出它请求了哪些已安装版本没有请求的内容。

**可用的链接**（自 v0.7.1 起）：

- 插件在 GitHub 上的文件夹、仓库或发布页面：Sovrel 会从该项目的最新版本，或你链接的版本中取出 `.sovrel-addon` 文件；
- 任何公开网站上指向 `.sovrel-addon` 文件的 `https://` 直接链接。

包最大 20 MB。v0.7.0 及更早版本只接受直接链接。

### 运行

- 飞行员通过 `/api/v1/addons/<slug>/...` 访问插件。Sovrel 会先检查会话：访客和未登录的访问者永远到达不了插件。插件会得知是谁在调用
  （账户、主号、State），以及调用者拥有它自己的哪些权限。
- 它的权限（`addon.<slug>.<code>`）会像其他权限一样出现在**访问控制**中；把它们授予 States 或群组。
- **页面**出现在插件指定的菜单分区中（未指定时在应用分区），只对拥有该页面权限的飞行员显示，并且可以像其他页面一样用 **Customize menu** 移动。
  页面在 Sovrel 内部的 `/addons/<slug>/<page>` 打开，位于沙箱框架中：它无法读取 Sovrel 的 cookie 或页面，也没有自己的网络。
- **任务**按插件 `[[jobs]]` 中的计划运行（最短每分钟一次），只在插件开启时运行。它的卡片会列出每个任务上次和下次运行的时间。
  连续失败五次的任务会被**暂停**并显示最后的错误；**Resume**（或 **Run now**）会立即运行它。安装更新会恢复已暂停的任务。
- **成员**：读取成员的插件（“Reads every member's main…”）能看到每个成员的主号、军团、联盟、State 和群组，以及他们的角色。
  成员是 Guest State 之外的活跃账户。没有这项权限时，插件只能看到调用它的飞行员。
- **ESI**：借用某个类别的插件（“Borrows Location & ship access…”）会为分享该类别的角色获得短期令牌。不会询问飞行员，
  更新借用更多内容时也不会，所以批准之前请检查它借用什么。飞行员可以在**已连接服务**上关闭某个插件，之后它会保持关闭；那里还会显示插件借用了多少次。令牌只覆盖该角色当前分享的内容
  （角色与令牌），从不包括访客的角色，每次借用都会被记录（审计日志 `esi.token_lent`）。它借用的类别会在 系统管理 → 组织 上的自动权限级别中被视为需要。
- **建筑**：读取建筑的插件（“Reads every corporation's structures…”）能看到 **Structures** 页面上每座建筑的名称、类型、星系、
  状态、燃料和计时器，控股军团的除外。它可以在自己的页面上向拥有其权限的飞行员显示，也可以发到它的 Discord 频道，所以请确认谁能看到这两处。
- **Discord**：向 Discord 发帖的插件在其卡片上有一个 **Discord channel** 字段：粘贴该频道 整合 → Webhooks 中的 webhook。在此之前它的帖子会被拒绝。
  帖子以插件的名义发送，提及功能关闭，每分钟最多 30 条，并会写入审计日志（`addon.discord_posted`）。
- **网络**：插件只能通过 https 访问其卡片上列出的主机（“Talks to …”），只限公开地址，并且从不跟随重定向。其他一切都会被拒绝。
- **限制**：每个请求 5 秒，每个任务 60 秒，64 MB 内存，同时最多 4 个调用（请求和任务合计；其他请求会等待，然后得到 503，任务则跳过直到下一次），
  每个请求和响应 1 MB，存储不超过包的 `storage.quota_mb`，每次网络调用 10 秒和 5 MB，每分钟 600 次调用。超出限制的调用会被停止
  （请求返回 504 或 502，任务返回错误）；Sovrel 和其他插件继续运行。
- **日志**：插件自己的日志行和每个被停止的请求，最近 1,000 条，在其卡片的 **Log** 下。
- **Turn off** 会让它的 API 返回 404，并保留一切。**Remove** 会删除它的代码和权限（连同所有授予），并把它的数据保留 30 天，
  所以重新安装会恢复数据；勾选“Delete its data now”可立即删除。

它的数据保存在 Sovrel 的数据库中，所以每份备份都包含它们。审计日志：`addon.installed`、`addon.updated`、`addon.enabled`、`addon.disabled`、
`addon.uninstalled`、`addon.job_run`、`addon.discord_set`、`addon.discord_posted`、`addon.lending_off`、`addon.lending_on`。

### 自己编写

[编写插件](Writing-Add-ons.md)介绍了 `sovrel-addon` 工具包、Rust 和 TypeScript 模板、每个宿主调用、各项限制以及如何发布。
Sovrel 镜像中也有工具包的命令（`docker compose exec sovrel core-api addon ...`），但没有 Rust 或 Node.js，文件系统也是只读的，
所以请在另一台机器上构建和打包插件。

Sovrel 的源代码附带三个插件：[R3V-Coin](../../addons/fleet-rewards)（参加舰队获得代币，在商店中消费）、
[Fleet Activity](../../addons/fleet-activity)（排行榜，每周发送 Discord 摘要）和
[Structure Fuel](../../addons/structure-fuel)（在一个页面上显示燃料和计时器，并发送提醒）。各自的 README 说明了它需要哪些权限，并提供可粘贴的链接。
