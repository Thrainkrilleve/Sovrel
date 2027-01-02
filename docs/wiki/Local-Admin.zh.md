<!-- Local-Admin.md 的译文。草稿，未经母语者审阅。 -->

# 本地管理员账户

一个不通过 EVE 登录的超级管理员，用于 EVE 登录不可用的时候。

**没有使用 Docker？** 本页列出的是 Docker 命令。[不用 Docker 时该运行什么](Operations.md#without-docker)。

## 本地管理员账户

一个可选的、不通过 EVE 登录的超级管理员，用于 EVE 登录故障或没有任何 EVE 超级管理员能登录的情况。在你创建之前它并不存在。
它没有角色，不能关联 Discord，不能登录外部应用，也不会出现在用户列表中。它可以打开所有管理页面和所有插件页面，它执行的每个操作都会以其用户名记录在审计日志中。

在服务器上创建它（每个安装一个）：

```bash
docker compose exec sovrel core-api admin init
```

它会要求输入用户名和密码（至少 15 个字符），显示一个供身份验证器应用扫描的二维码，校验应用中的一个验证码，然后打印十个恢复码。
把恢复码离线保存，与密码分开：它们只显示一次。`PUBLIC_URL` 必须是 `https`（测试安装可以是回环地址）。

在 `/admin-login` 用用户名、密码和应用中的验证码登录。恢复码可以代替应用验证码，每个只能用一次；这样的会话在添加新的通行密钥或身份验证器之前，
只能在**安全**下做这件事。会话最长 8 小时，空闲 15 分钟后结束。每个要求第二因素的管理操作也会要求本地账户提供，没有宽限期。

涉及密钥或授予权限的操作需要通行密钥，仅有应用验证码是不够的。例如：安装插件、更改应用的密钥、更改隧道、设置超级管理员。
请提前在**安全**下添加通行密钥。**安全**还可以生成新的恢复码（旧的随即失效）。

15 分钟内同一用户名登录失败五次，或同一地址失败二十次，会锁定登录 15 分钟。两种情况下页面显示的信息相同。

在服务器上：

| 命令 | 作用 |
|---|---|
| `core-api admin status` | 显示该账户、它的因素和未使用的恢复码 |
| `core-api admin disable` | 禁止登录并结束它的会话 |
| `core-api admin enable` | 重新启用；要求输入其身份验证器应用中的验证码 |
| `core-api admin password` | 设置新密码并结束它的会话 |
| `core-api admin reset-mfa` | 删除它的通行密钥和身份验证器，生成新的身份验证器和新的恢复码 |
| `core-api admin recovery-codes` | 打印新的恢复码；旧的随即失效 |

用 `docker compose exec sovrel …` 运行它们。任何能运行这些命令的人都能接管这个安装，和任何有数据库访问权限的人一样。审计日志条目：
`local_admin.created`、`.enabled`、`.disabled`、`.login`、`.recovery_used`、`.locked`、`.password_changed`、`.mfa_reset` 和 `.recovery_codes`。
来自服务器命令的记录，操作者显示为“the server command line”。
