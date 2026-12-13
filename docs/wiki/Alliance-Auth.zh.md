<!-- 草稿，未经母语者审阅。 -->

# 从 Alliance Auth 迁移

面向已经在运行 [Alliance Auth](https://gitlab.com/allianceauth/allianceauth)、并想把登录、群组和 Discord 身份组交给 Sovrel 的联盟或军团。导入是一个文件，在**系统管理 → 导入**上传。它不复制 ESI 令牌。

## 这是给谁的

你们在 Alliance Auth 里已经有飞行员、State、群组和 Discord 关联，希望这些账户进入 Sovrel，而不必让所有人从零注册。没有 Alliance Auth 的新联盟跳过本页，按[安装](Installation.md)来做。

## 会迁过来的

账户、角色、State、群组、成员关系、待处理的加群申请、Discord 关联，以及智能群组（Alliance Auth 的 Secure Groups，且 Sovrel 有对应规则的那些）。

## 不会迁过来的

导出里没有 ESI 令牌，也不会新建。Alliance Auth 其他应用的数据不会过来：

- 黑名单
- 舰队和 PAP
- 装配
- SRP
- 计时器
- HR 申请
- 回购

导出文件的头部会把这些应用标为已跳过。请在 Sovrel 里手工建好。只列出单个角色的 State（常常是一个 *Blacklist* State）在 Sovrel 里没有对应物：请自己在**系统管理 → 黑名单**里加上这些角色。

## 飞行员要重新登录

飞行员用 EVE 登录后会落到导入的账户上。他们需要重新分享每个类别，因为 Sovrel 还没有令牌。切换之前告诉他们。EVE 密码既不在导出里，也不在 Sovrel 里。

## 先并行运行，再切换

1. **备份** Sovrel（[备份](Backups.md)）和 Alliance Auth。
2. **导出并看预览**（见下）。先不要应用。
3. **让 Alliance Auth 继续运行**，能只读就只读：你们核对预览时，飞行员仍用它。
4. **宣布**切换日期、新地址，以及每个人都要重新用 EVE 登录并再次分享。
5. **应用**导入。如果你已有第二因素，应用时会要求它。
6. **把 Discord 机器人指到 Sovrel**，并停掉 Alliance Auth 的机器人，避免两边同时改身份组。
7. Alliance Auth 再只读运行几天，以便需要时查东西，然后关掉。

## 预览里看什么

**系统管理 → 导入**会在任何改动之前显示这份文件：

- 新账户和新角色
- 已经在另一个 Sovrel 账户上、或已经换过主人的角色（这些会被跳过）
- Alliance Auth 的 State，以及它们会替换哪些 Sovrel State
- 群组和待处理申请
- 正在使用的 Alliance Auth 权限。为每一项勾选对应的 Sovrel 权限。不勾选就不会授予。
- Sovrel 没有对应规则的 Secure Group 过滤器。它们会被列出并排除。

应用之前核对被跳过的角色和权限勾选。应用在一个事务里完成。以后再导入更新的导出，只会补上新的，其余保持不变。

## 如何撤回

应用之前，**Discard** 会丢掉上传的文件，什么都不改。应用之后，退路是第 1 步的 Sovrel 备份：恢复它（[备份](Backups.md#what-a-backup-is)），并把 Discord 指回 Alliance Auth。导入不会修改 Alliance Auth 的数据库。

审计日志：`import.uploaded`、`import.applied`、`import.discarded`。

## 从 Alliance Auth 导出数据

在 Alliance Auth 服务器上，可以安装 `aa-sovrel-export` 应用（菜单里的 **Export to Sovrel**，或 `python manage.py sovrel_export export.json.gz`），也可以不安装、直接运行导出程序。两种做法都写在 [integrations/allianceauth/README.md](https://github.com/Thrainkrilleve/Sovrel/blob/main/integrations/allianceauth/README.md)。

导出只读。里面没有 ESI 令牌、密码或机密。里面有角色名、所有者哈希和 Discord ID：请保密，在**系统管理 → 导入**上传，用完即删。安装很大时，下载按钮可能超过网站服务器的超时；这时改用命令。
