<!-- Admin-MFA.md 的译文。草稿，未经母语者审阅。 -->

# 管理员 MFA

通行密钥、验证器应用，以及哪些管理员操作需要第二因素。

## 管理员 MFA（通行密钥和身份验证器应用）

**安全**（在个人分区下）让任何人都可以为自己的账户添加第二因素：

- **通行密钥和安全密钥**：YubiKey 或其他密钥、Windows Hello、Touch ID，或手机或密码管理器中的通行密钥。需要 Sovrel 通过 https 访问
  （`PUBLIC_URL`）；开发时普通的 `http://localhost` 也可以。
- **身份验证器应用**：6 位数字验证码（Aegis、Google Authenticator、1Password 等）。密钥用保险库密钥加密封存，和 ESI 令牌一样。

在执行危险更改之前，Sovrel 会要求当事人用一个因素确认，确认在该浏览器会话中有效 5 分钟。检查在服务器上进行：API 返回
`401 step_up_required:<level>:<action>`，网页应用显示“Confirm it's you”对话框。

| 需要通行密钥或安全密钥 | 需要任意因素 |
|---|---|
| 授予或撤销超级管理员 | 列入和移出黑名单（账户和条目） |
| 设置和删除隧道 | Discord webhook 和联盟表格链接 |
| 轮换 OIDC 签名密钥和 client secret | 删除 OIDC 客户端 |
| 紧急撤销所有 ESI 授权 | 组织的权限范围类别 |
| 开启或关闭 **Require MFA for admin actions** | 添加或删除自己的因素（在你已有一个之后；在你已有通行密钥之后则需要通行密钥） |
| 安装插件 | 启用、停用或卸载插件 |
| | 打开或关闭模块（系统管理 → 组织） |
| | 应用 Alliance Auth 导入 |
| | 打开或关闭使用情况报告 |

**第一个因素**需要最近的一次 EVE 登录：如果上一次登录是在 10 分钟以前，请登出、重新登录，然后立即添加。这可以防止持有复制会话的人添加自己的因素。

**推行**。一开始，没有因素的人不会被拦下；超级管理员会看到一条提醒横幅。这个阶段要尽量短：在开关打开之前，任何没有因素的人的复制会话都能执行这些
需要再次确认的操作。当每个管理员都添加了因素（超级管理员添加了通行密钥）后，由一名超级管理员开启**安全 → Require MFA for admin actions**
（保存为 `admin_mfa_required`）。从此以后，任何没有相应因素的人都会被拒绝执行这些操作，包括黑名单管理者和 OIDC 管理员，
而且超级管理员无法删除自己的最后一个因素。

**15 分钟内输错五次验证码或密钥**，会把该账户的确认锁定 15 分钟（审计日志中的 `mfa.locked`）。锁定会自动解除。

**所有密钥都丢了**？在服务器上，按主号名称删除该账户的因素：

```bash
docker compose exec sovrel core-api mfa-reset "Main Character Name"
```

不用 Docker 时，运行 `sudo sovrel mfa-reset "Main Character Name"`；在 Windows 上去掉 `sudo`。

它会在审计日志中写入 `mfa.reset`。之后当事人用 EVE 重新登录，并添加新的因素。运行之前请核实是谁在请求：这是绕过该账户 MFA 的途径。

超级管理员也可以在**系统管理 → 用户**的账户面板上完成同样的操作：**Reset two-step sign-in**，并用通行密钥确认。此时审计条目会记录该超级管理员。

审计日志条目：`mfa.enrolled`、`mfa.removed`、`mfa.step_up`（附带所针对的操作）、`mfa.locked`、`mfa.counter_regressed`
（安全密钥的计数器倒退了：可能是被克隆的密钥；请删除该密钥）、`mfa.required_changed` 和 `mfa.reset`。
