// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

// The Sovrel installer page. Every action calls the installer's API on this computer. Text
// from the server is put on the page with textContent, never as HTML.
"use strict";

const STRINGS = {
  en: {
    start_failed: "Sovrel did not start. The log below says why. Fix it, then use Start or restart on the status page. The setup link is in Sovrel's log until it is used.",
    title: "Sovrel installer", quit: "Quit", loading: "Loading…", bye: "The installer has stopped. You can close this tab.",
    docker_error: "Docker isn't reachable:", git: "This folder is a git checkout. Keep updating it with git, or move to the installer in a new folder (see Upgrading in the docs).",
    install_title: "Install Sovrel in this folder",
    install_intro: "You need an EVE application first: developers.eveonline.com, with the callback URL set to your address followed by /sso/callback.",
    eve_id: "EVE application Client ID", eve_secret: "EVE application Secret Key",
    public_url: "Address pilots will use", public_url_hint: "https://auth.example.com, or http://localhost:8080 to try it on this computer.",
    https: "How HTTPS is provided",
    https_tunnel: "Cloudflare Tunnel", https_tunnel_hint: "No open ports. Needs a Cloudflare account and the tunnel's connector token.",
    https_caddy: "Built-in Caddy", https_caddy_hint: "Gets a certificate itself. DNS must point here, and ports 80 and 443 must be open.",
    https_proxy: "My own proxy", https_proxy_hint: "nginx, Traefik or similar, pointed at http://127.0.0.1:8080.",
    https_none: "None, this computer only", https_none_hint: "For trying Sovrel out with http://localhost:8080.",
    tunnel_token: "Tunnel connector token (eyJ…)", tunnel_token_hint: "Leave empty to add it to .env later.",
    site_operator: "Who runs this site (optional)", site_operator_hint: "Shown on the privacy page, for example: the directors of Example Alliance.",
    site_contact: "How pilots reach them about their data (optional)", site_contact_hint: "An EVE character, a Discord server or an email address.",
    advanced: "Test install next to another one",
    install_name: "Name for a separate test install", install_name_hint: "Leave empty for a normal install. A name gives this install its own containers and data, so it can't touch another install on this computer.",
    install_port: "Port for the test install", install_port_hint: "Leave empty to have a free port picked for you.", install: "Install",
    save_title: "Save these now",
    save_intro: "Put both in a password manager, away from this server. They are shown once.",
    backup_key: "Backup secret key. Only this decrypts your backups. It is not stored on the server.",
    vault_key: "Vault key (VAULT_MASTER_KEYS, also in .env). Without it every pilot has to sign in again.",
    copy: "Copy", copied: "Copied", saved_check: "I have saved both", start_now: "Start Sovrel",
    setup_title: "Make yourself superadmin",
    setup_intro: "Open this link and sign in with your main character. It works once and makes that character superadmin. Then add a passkey when Sovrel asks.",
    status: "Status", service: "Service", state: "State", health: "Health",
    newest_backup: "Newest backup here", none: "none", all_good: "Everything looks fine.",
    update: "Update", update_to: "Update to", check_update: "Check for an update",
    up_to_date: "Sovrel is on the newest release this installer knows. Run the installer with --pull always to get a newer one.",
    backup_now: "Back up now", backup_key_setup: "Set up the backup key", start: "Start or restart", logs: "Show log", refresh: "Refresh",
    plan_title: "Update", recreated: "Will be recreated:", new_settings: "New settings:", needs_value: "needs a value",
    keep_image: ".env sets SOVREL_IMAGE. An old release's image would keep Sovrel on the old version. Keep it?",
    yes: "Yes", no: "No",
    update_interrupted: "This update was interrupted. This finishes it. To go back instead, choose Undo the last update.",
    update_note: "A backup and a rollback copy are taken first. If the new release isn't healthy, everything goes back to how it was.",
    update_now: "Update now", cancel: "Cancel", confirm_update: "Update Sovrel now?",
    working: "Working…", done_ok: "Done.", done_bad: "Stopped. The last red line says why.", back: "Back",
    key_title: "Backup secret key", key_intro: "Save this in a password manager now. It is shown once and not stored on the server.",
    saved: "I have saved it",
    restore: "Restore a backup",
    restore_intro: "Replaces everything in the database with the backup you pick. Changes since that backup are lost. A backup of the database as it is now is taken first, so this can be undone. Sovrel stops while it runs.",
    no_backups: "There are no backups in the backup folder. A backup downloaded from the off-site copy goes there first.",
    backup_file: "Backup", not_encrypted: "not encrypted",
    restore_key: "Backup secret key (AGE-SECRET-KEY-…)", restore_key_hint: "Only used for this restore. It is not stored.",
    restore_check: "I understand this replaces the database", restore_now: "Restore",
    restore_done: "Restored. If it was the wrong backup, restore this one to undo it:",
    doctor: "Check this install", doctor_ok: "Nothing failed.", doctor_bad: "Some checks failed. Each line marked ✗ says what to do.",
    rollback: "Undo the last update", rollback_keep: "The update didn't change the database, so nothing is lost.",
    rollback_restore: "The update changed the database, so the backup taken just before it is restored. Everything written since the update is lost. A backup of the database as it is now is taken first.",
    rollback_check: "I understand what this undoes", rollback_now: "Roll back",
  },
  de: {
    start_failed: "Sovrel ist nicht gestartet. Das Log unten sagt, warum. Behebe es und nutze dann „Starten oder neu starten“ auf der Statusseite. Der Setup-Link steht im Log von Sovrel, bis er benutzt wird.",
    title: "Sovrel-Installer", quit: "Beenden", loading: "Wird geladen…", bye: "Der Installer wurde beendet. Du kannst diesen Tab schließen.",
    docker_error: "Docker ist nicht erreichbar:", git: "Dieser Ordner ist ein Git-Checkout. Aktualisiere ihn weiter mit Git oder wechsle in einem neuen Ordner zum Installer (siehe Upgrading in der Doku).",
    install_title: "Sovrel in diesem Ordner installieren",
    install_intro: "Zuerst brauchst du eine EVE-Anwendung: developers.eveonline.com, mit der Callback-URL deine Adresse gefolgt von /sso/callback.",
    eve_id: "Client ID der EVE-Anwendung", eve_secret: "Secret Key der EVE-Anwendung",
    public_url: "Adresse, die Piloten nutzen", public_url_hint: "https://auth.example.com, oder http://localhost:8080 zum Ausprobieren auf diesem Computer.",
    https: "Wie HTTPS bereitgestellt wird",
    https_tunnel: "Cloudflare Tunnel", https_tunnel_hint: "Keine offenen Ports. Braucht ein Cloudflare-Konto und den Connector-Token des Tunnels.",
    https_caddy: "Eingebautes Caddy", https_caddy_hint: "Holt sich das Zertifikat selbst. DNS muss hierher zeigen, Ports 80 und 443 müssen offen sein.",
    https_proxy: "Eigener Proxy", https_proxy_hint: "nginx, Traefik o. Ä., auf http://127.0.0.1:8080 gerichtet.",
    https_none: "Keins, nur dieser Computer", https_none_hint: "Zum Ausprobieren mit http://localhost:8080.",
    tunnel_token: "Connector-Token des Tunnels (eyJ…)", tunnel_token_hint: "Leer lassen, um ihn später in .env einzutragen.",
    site_operator: "Wer diese Seite betreibt (optional)", site_operator_hint: "Steht in der Datenschutzerklärung, zum Beispiel: die Direktoren von Example Alliance.",
    site_contact: "Wie Piloten sie zu ihren Daten erreichen (optional)", site_contact_hint: "Ein EVE-Charakter, ein Discord-Server oder eine E-Mail-Adresse.",
    advanced: "Testinstallation neben einer anderen",
    install_name: "Name einer separaten Testinstallation", install_name_hint: "Leer lassen für eine normale Installation. Ein Name gibt ihr eigene Container und Daten, sodass sie keine andere Installation auf diesem Computer berührt.",
    install_port: "Port der Testinstallation", install_port_hint: "Leer lassen, dann wird ein freier Port gewählt.", install: "Installieren",
    save_title: "Jetzt sichern",
    save_intro: "Lege beide in einem Passwortmanager ab, nicht auf diesem Server. Sie werden nur einmal angezeigt.",
    backup_key: "Geheimer Backup-Schlüssel. Nur er entschlüsselt deine Backups. Er wird nicht auf dem Server gespeichert.",
    vault_key: "Vault-Schlüssel (VAULT_MASTER_KEYS, auch in .env). Ohne ihn muss sich jeder Pilot neu anmelden.",
    copy: "Kopieren", copied: "Kopiert", saved_check: "Ich habe beide gesichert", start_now: "Sovrel starten",
    setup_title: "Mach dich zum Superadmin",
    setup_intro: "Öffne diesen Link und melde dich mit deinem Hauptcharakter an. Er funktioniert einmal und macht diesen Charakter zum Superadmin. Füge danach einen Passkey hinzu, wenn Sovrel fragt.",
    status: "Status", service: "Dienst", state: "Zustand", health: "Gesundheit",
    newest_backup: "Neuestes Backup hier", none: "keins", all_good: "Alles sieht gut aus.",
    update: "Aktualisieren", update_to: "Aktualisieren auf", check_update: "Nach Aktualisierung suchen",
    up_to_date: "Sovrel ist auf der neuesten Version, die dieser Installer kennt. Starte den Installer mit --pull always, um einen neueren zu bekommen.",
    backup_now: "Jetzt sichern", backup_key_setup: "Backup-Schlüssel einrichten", start: "Starten oder neu starten", logs: "Log anzeigen", refresh: "Aktualisieren",
    plan_title: "Aktualisierung", recreated: "Wird neu erstellt:", new_settings: "Neue Einstellungen:", needs_value: "braucht einen Wert",
    keep_image: ".env setzt SOVREL_IMAGE. Das Image einer alten Version hielte Sovrel auf der alten Version. Behalten?",
    yes: "Ja", no: "Nein",
    update_interrupted: "Dieses Update wurde unterbrochen. Hiermit wird es abgeschlossen. Um stattdessen zurückzugehen, wähle „Letztes Update rückgängig machen“.",
    update_note: "Zuerst werden ein Backup und eine Rücksicherungskopie erstellt. Ist die neue Version nicht gesund, wird alles zurückgesetzt.",
    update_now: "Jetzt aktualisieren", cancel: "Abbrechen", confirm_update: "Sovrel jetzt aktualisieren?",
    working: "Läuft…", done_ok: "Fertig.", done_bad: "Angehalten. Die letzte rote Zeile sagt, warum.", back: "Zurück",
    key_title: "Geheimer Backup-Schlüssel", key_intro: "Sichere ihn jetzt in einem Passwortmanager. Er wird nur einmal angezeigt und nicht auf dem Server gespeichert.",
    saved: "Ich habe ihn gesichert",
    restore: "Backup wiederherstellen",
    restore_intro: "Ersetzt alles in der Datenbank durch das gewählte Backup. Änderungen seit diesem Backup gehen verloren. Vorher wird ein Backup des aktuellen Stands gemacht, sodass sich das rückgängig machen lässt. Sovrel hält währenddessen an.",
    no_backups: "Im Backup-Ordner liegen keine Backups. Ein Backup aus der Off-site-Kopie muss zuerst dorthin.",
    backup_file: "Backup", not_encrypted: "nicht verschlüsselt",
    restore_key: "Geheimer Backup-Schlüssel (AGE-SECRET-KEY-…)", restore_key_hint: "Wird nur für diese Wiederherstellung benutzt und nicht gespeichert.",
    restore_check: "Mir ist klar, dass dies die Datenbank ersetzt", restore_now: "Wiederherstellen",
    restore_done: "Wiederhergestellt. War es das falsche Backup, stelle dieses wieder her, um es rückgängig zu machen:",
    doctor: "Installation prüfen", doctor_ok: "Keine Prüfung ist fehlgeschlagen.", doctor_bad: "Einige Prüfungen sind fehlgeschlagen. Jede mit ✗ markierte Zeile sagt, was zu tun ist.",
    rollback: "Letztes Update rückgängig machen", rollback_keep: "Das Update hat die Datenbank nicht verändert, es geht also nichts verloren.",
    rollback_restore: "Das Update hat die Datenbank verändert, daher wird das direkt davor gemachte Backup wiederhergestellt. Alles, was seit dem Update geschrieben wurde, geht verloren. Vorher wird ein Backup des aktuellen Stands gemacht.",
    rollback_check: "Mir ist klar, was dies rückgängig macht", rollback_now: "Zurücksetzen",
  },
  ru: {
    start_failed: "Sovrel не запустился. Журнал ниже объясняет почему. Исправьте это и нажмите «Запустить или перезапустить» на странице состояния. Ссылка настройки есть в журнале Sovrel, пока ею не воспользуются.",
    title: "Установщик Sovrel", quit: "Выйти", loading: "Загрузка…", bye: "Установщик остановлен. Вкладку можно закрыть.",
    docker_error: "Docker недоступен:", git: "Эта папка — git-checkout. Обновляйте её через git или перейдите на установщик в новой папке (см. Upgrading в документации).",
    install_title: "Установить Sovrel в эту папку",
    install_intro: "Сначала нужно приложение EVE: developers.eveonline.com, с callback URL — ваш адрес плюс /sso/callback.",
    eve_id: "Client ID приложения EVE", eve_secret: "Secret Key приложения EVE",
    public_url: "Адрес, который используют пилоты", public_url_hint: "https://auth.example.com или http://localhost:8080, чтобы попробовать на этом компьютере.",
    https: "Как обеспечивается HTTPS",
    https_tunnel: "Cloudflare Tunnel", https_tunnel_hint: "Без открытых портов. Нужны аккаунт Cloudflare и токен коннектора туннеля.",
    https_caddy: "Встроенный Caddy", https_caddy_hint: "Сам получает сертификат. DNS должен указывать сюда, порты 80 и 443 должны быть открыты.",
    https_proxy: "Свой прокси", https_proxy_hint: "nginx, Traefik и т. п., направленный на http://127.0.0.1:8080.",
    https_none: "Нет, только этот компьютер", https_none_hint: "Чтобы попробовать Sovrel по адресу http://localhost:8080.",
    tunnel_token: "Токен коннектора туннеля (eyJ…)", tunnel_token_hint: "Оставьте пустым, чтобы добавить его в .env позже.",
    site_operator: "Кто управляет этим сайтом (необязательно)", site_operator_hint: "Показывается в политике конфиденциальности, например: директора Example Alliance.",
    site_contact: "Как пилоты могут связаться с ними по поводу своих данных (необязательно)", site_contact_hint: "Персонаж EVE, сервер Discord или адрес электронной почты.",
    advanced: "Тестовая установка рядом с другой",
    install_name: "Имя отдельной тестовой установки", install_name_hint: "Оставьте пустым для обычной установки. Имя даёт установке свои контейнеры и данные, и она не затронет другую установку на этом компьютере.",
    install_port: "Порт тестовой установки", install_port_hint: "Оставьте пустым, и свободный порт будет выбран сам.", install: "Установить",
    save_title: "Сохраните это сейчас",
    save_intro: "Сохраните оба в менеджере паролей, не на этом сервере. Они показываются один раз.",
    backup_key: "Секретный ключ резервных копий. Только он расшифровывает копии. На сервере он не хранится.",
    vault_key: "Ключ хранилища (VAULT_MASTER_KEYS, также в .env). Без него каждому пилоту придётся войти заново.",
    copy: "Копировать", copied: "Скопировано", saved_check: "Я сохранил(а) оба", start_now: "Запустить Sovrel",
    setup_title: "Станьте суперадмином",
    setup_intro: "Откройте эту ссылку и войдите основным персонажем. Она срабатывает один раз и делает этого персонажа суперадмином. Затем добавьте ключ доступа, когда Sovrel попросит.",
    status: "Состояние", service: "Сервис", state: "Статус", health: "Здоровье",
    newest_backup: "Последняя копия здесь", none: "нет", all_good: "Всё в порядке.",
    update: "Обновить", update_to: "Обновить до", check_update: "Проверить обновление",
    up_to_date: "Sovrel на последней версии, известной этому установщику. Запустите установщик с --pull always, чтобы получить новый.",
    backup_now: "Создать копию", backup_key_setup: "Настроить ключ копий", start: "Запустить или перезапустить", logs: "Показать журнал", refresh: "Обновить",
    plan_title: "Обновление", recreated: "Будут пересозданы:", new_settings: "Новые настройки:", needs_value: "нужно значение",
    keep_image: ".env задаёт SOVREL_IMAGE. Образ старой версии оставит Sovrel на старой версии. Оставить?",
    yes: "Да", no: "Нет",
    update_interrupted: "Это обновление было прервано. Так оно будет завершено. Чтобы вернуться назад, выберите «Отменить последнее обновление».",
    update_note: "Сначала создаются резервная копия и копия для отката. Если новая версия нездорова, всё вернётся как было.",
    update_now: "Обновить сейчас", cancel: "Отмена", confirm_update: "Обновить Sovrel сейчас?",
    working: "Выполняется…", done_ok: "Готово.", done_bad: "Остановлено. Последняя красная строка объясняет почему.", back: "Назад",
    key_title: "Секретный ключ резервных копий", key_intro: "Сохраните его сейчас в менеджере паролей. Он показывается один раз и не хранится на сервере.",
    saved: "Я сохранил(а) его",
    restore: "Восстановить из резервной копии",
    restore_intro: "Заменяет всё в базе данных выбранной резервной копией. Изменения после этой копии будут потеряны. Сначала делается резервная копия текущего состояния, так что это можно отменить. Пока идёт восстановление, Sovrel остановлен.",
    no_backups: "В папке резервных копий нет копий. Копию из внешнего хранилища сначала нужно положить туда.",
    backup_file: "Резервная копия", not_encrypted: "не зашифрована",
    restore_key: "Секретный ключ резервных копий (AGE-SECRET-KEY-…)", restore_key_hint: "Используется только для этого восстановления и не сохраняется.",
    restore_check: "Я понимаю, что это заменит базу данных", restore_now: "Восстановить",
    restore_done: "Восстановлено. Если копия была не та, восстановите эту, чтобы всё вернуть:",
    doctor: "Проверить установку", doctor_ok: "Ни одна проверка не провалилась.", doctor_bad: "Некоторые проверки не прошли. Каждая строка с ✗ говорит, что сделать.",
    rollback: "Отменить последнее обновление", rollback_keep: "Обновление не меняло базу данных, поэтому ничего не потеряется.",
    rollback_restore: "Обновление изменило базу данных, поэтому восстанавливается резервная копия, сделанная прямо перед ним. Всё, что записано после обновления, будет потеряно. Сначала делается резервная копия текущего состояния.",
    rollback_check: "Я понимаю, что это отменяет", rollback_now: "Откатить",
  },
  zh: {
    start_failed: "Sovrel 未能启动。下方日志说明了原因。修复后，在状态页使用“启动或重启”。设置链接在使用前一直保存在 Sovrel 的日志中。",
    title: "Sovrel 安装程序", quit: "退出", loading: "加载中…", bye: "安装程序已停止。可以关闭此标签页。",
    docker_error: "无法连接 Docker：", git: "此文件夹是 git 检出。请继续用 git 更新，或在新文件夹中改用安装程序（见文档中的 Upgrading）。",
    install_title: "在此文件夹安装 Sovrel",
    install_intro: "首先需要一个 EVE 应用：developers.eveonline.com，回调 URL 设为你的地址加 /sso/callback。",
    eve_id: "EVE 应用的 Client ID", eve_secret: "EVE 应用的 Secret Key",
    public_url: "飞行员使用的地址", public_url_hint: "https://auth.example.com，或 http://localhost:8080 以在本机试用。",
    https: "HTTPS 的提供方式",
    https_tunnel: "Cloudflare Tunnel", https_tunnel_hint: "无需开放端口。需要 Cloudflare 账户和隧道的连接器令牌。",
    https_caddy: "内置 Caddy", https_caddy_hint: "自动获取证书。DNS 必须指向这里，并开放 80 和 443 端口。",
    https_proxy: "我自己的代理", https_proxy_hint: "nginx、Traefik 等，指向 http://127.0.0.1:8080。",
    https_none: "无，仅限本机", https_none_hint: "用于通过 http://localhost:8080 试用 Sovrel。",
    tunnel_token: "隧道连接器令牌（eyJ…）", tunnel_token_hint: "留空则稍后添加到 .env。",
    site_operator: "谁在运营这个网站（可选）", site_operator_hint: "显示在隐私政策页面上，例如：Example Alliance 的总监们。",
    site_contact: "飞行员如何就自己的数据联系他们（可选）", site_contact_hint: "一个 EVE 角色、一个 Discord 服务器或一个电子邮件地址。",
    advanced: "在另一个安装旁边做测试安装",
    install_name: "独立测试安装的名称", install_name_hint: "普通安装请留空。填写名称后，此安装有自己的容器和数据，不会影响本机上的其他安装。",
    install_port: "测试安装的端口", install_port_hint: "留空即可自动选择一个空闲端口。", install: "安装",
    save_title: "现在保存这些",
    save_intro: "把两者都存入密码管理器，不要放在此服务器上。它们只显示一次。",
    backup_key: "备份私钥。只有它能解密你的备份。服务器上不保存。",
    vault_key: "保管库密钥（VAULT_MASTER_KEYS，也在 .env 中）。没有它，每位飞行员都需要重新登录。",
    copy: "复制", copied: "已复制", saved_check: "我已保存两者", start_now: "启动 Sovrel",
    setup_title: "让自己成为超级管理员",
    setup_intro: "打开此链接并用你的主角色登录。它只能使用一次，并使该角色成为超级管理员。之后在 Sovrel 提示时添加通行密钥。",
    status: "状态", service: "服务", state: "状态", health: "健康",
    newest_backup: "此处最新的备份", none: "无", all_good: "一切正常。",
    update: "更新", update_to: "更新到", check_update: "检查更新",
    up_to_date: "Sovrel 已是此安装程序所知的最新版本。使用 --pull always 运行安装程序以获取更新的版本。",
    backup_now: "立即备份", backup_key_setup: "设置备份密钥", start: "启动或重启", logs: "显示日志", refresh: "刷新",
    plan_title: "更新", recreated: "将重新创建：", new_settings: "新设置：", needs_value: "需要填写",
    keep_image: ".env 设置了 SOVREL_IMAGE。旧版本的镜像会让 Sovrel 停留在旧版本。是否保留？",
    yes: "是", no: "否",
    update_interrupted: "此次更新被中断。这样可以完成更新。如果想恢复原状，请选择“撤销上次更新”。",
    update_note: "会先做一次备份和一份回滚副本。如果新版本不健康，一切都会恢复原样。",
    update_now: "立即更新", cancel: "取消", confirm_update: "现在更新 Sovrel？",
    working: "进行中…", done_ok: "完成。", done_bad: "已停止。最后一行红字说明了原因。", back: "返回",
    key_title: "备份私钥", key_intro: "现在把它存入密码管理器。它只显示一次，服务器上不保存。",
    saved: "我已保存",
    restore: "从备份恢复",
    restore_intro: "用所选备份替换数据库中的全部内容。该备份之后的更改将丢失。恢复前会先备份当前数据库，因此可以撤销。恢复期间 Sovrel 会停止。",
    no_backups: "备份文件夹中没有备份。从异地副本下载的备份需先放到那里。",
    backup_file: "备份", not_encrypted: "未加密",
    restore_key: "备份密钥（AGE-SECRET-KEY-…）", restore_key_hint: "仅用于本次恢复，不会保存。",
    restore_check: "我知道这会替换数据库", restore_now: "恢复",
    restore_done: "已恢复。如果选错了备份，恢复下面这个即可撤销：",
    doctor: "检查此安装", doctor_ok: "没有检查失败。", doctor_bad: "部分检查未通过。每行标有 ✗ 的内容说明了该怎么做。",
    rollback: "撤销上次更新", rollback_keep: "该更新没有改动数据库，因此不会丢失任何内容。",
    rollback_restore: "该更新改动了数据库，因此会恢复更新前刚做的备份。更新之后写入的所有内容都会丢失。恢复前会先备份当前数据库。",
    rollback_check: "我知道这会撤销什么", rollback_now: "回滚",
  },
};

let lang = localStorage.getItem("sovrel-installer-lang") ||
  (navigator.language || "en").slice(0, 2).toLowerCase();
if (!STRINGS[lang]) lang = "en";
const t = (k) => (STRINGS[lang] && STRINGS[lang][k]) || STRINGS.en[k] || k;

function el(tag, attrs, ...kids) {
  const e = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs || {})) {
    if (k === "class") e.className = v;
    else if (k.startsWith("on")) e.addEventListener(k.slice(2), v);
    else if (v === true) e.setAttribute(k, "");
    else if (v !== false && v != null) e.setAttribute(k, v);
  }
  for (const kid of kids.flat()) {
    if (kid == null || kid === false) continue;
    e.append(kid instanceof Node ? kid : document.createTextNode(String(kid)));
  }
  return e;
}

async function api(method, path, body) {
  const res = await fetch("/api" + path, {
    method,
    credentials: "same-origin",
    headers: { "X-Sovrel-Installer": "1", ...(body ? { "Content-Type": "application/json" } : {}) },
    body: body ? JSON.stringify(body) : undefined,
  });
  const data = await res.json().catch(() => ({}));
  if (!res.ok) throw new Error(data.error || res.statusText);
  return data;
}

const main = document.getElementById("main");
const jobBox = document.getElementById("job");
const jobLog = document.getElementById("job-log");
const jobTitle = document.getElementById("job-title");

function show(...nodes) {
  main.replaceChildren(...nodes);
  // A task's log below follows its last line; the new screen is up here.
  main.scrollIntoView({ block: "start" });
}
function banner(kind, text) {
  return el("div", { class: "banner " + kind }, text);
}
function translateStatic() {
  document.documentElement.lang = lang;
  document.querySelectorAll("[data-t]").forEach((n) => (n.textContent = t(n.dataset.t)));
  document.getElementById("lang").value = lang;
}

// Runs a task on the server and shows its log until it finishes. Resolves with its result.
async function runJob(title, method, path, body) {
  jobBox.hidden = false;
  jobTitle.textContent = title + " — " + t("working");
  jobLog.replaceChildren();
  await api(method, path, body);
  let from = 0;
  for (;;) {
    const j = await api("GET", "/job?from=" + from);
    for (const e of j.events) jobLog.append(el("li", { class: e.kind }, e.text));
    from = j.next;
    if (j.events.length) jobLog.lastChild.scrollIntoView({ block: "nearest" });
    if (j.done !== null && j.done !== undefined) {
      jobTitle.textContent = title + " — " + (j.done ? t("done_ok") : t("done_bad"));
      return { ok: j.done, result: j.result };
    }
    await new Promise((r) => setTimeout(r, 500));
  }
}

function copyButton(text) {
  const b = el("button", { class: "quiet", type: "button" }, t("copy"));
  b.addEventListener("click", async () => {
    await navigator.clipboard.writeText(text).catch(() => {});
    b.textContent = t("copied");
  });
  return b;
}

async function render() {
  translateStatic();
  let st;
  try {
    st = await api("GET", "/state");
  } catch (e) {
    show(banner("bad", e.message));
    return;
  }
  document.getElementById("version").textContent = st.installer_version || "";
  const top = [];
  if (st.docker_error) top.push(banner("bad", t("docker_error") + " " + st.docker_error));
  if (st.git_checkout) top.push(banner("warn", t("git")));
  if (!st.installed) show(...top, installForm());
  else show(...top, await dashboard(st));
}

function field(key, name, type, value, hint) {
  return [
    el("label", { for: name }, t(key)),
    el("input", { id: name, name, type: type || "text", value: value || "", autocomplete: "off", spellcheck: "false" }),
    hint ? el("p", { class: "hint" }, t(hint)) : null,
  ];
}

function installForm() {
  const choice = (v, checked) =>
    el("label", {}, el("input", { type: "radio", name: "https", value: v, checked }),
      el("span", {}, el("b", {}, t("https_" + v)), " — ", t("https_" + v + "_hint")));
  const tunnel = el("div", {}, field("tunnel_token", "tunnel_token", "password", "", "tunnel_token_hint"));
  const form = el("form", { class: "card" },
    el("h2", {}, t("install_title")),
    el("p", { class: "muted" }, t("install_intro")),
    field("eve_id", "eve_client_id"),
    field("eve_secret", "eve_client_secret", "password"),
    field("public_url", "public_url", "url", "http://localhost:8080", "public_url_hint"),
    el("label", {}, t("https")),
    el("div", { class: "choices" }, choice("tunnel"), choice("caddy"), choice("proxy"), choice("none", true)),
    tunnel,
    field("site_operator", "site_operator", "text", "", "site_operator_hint"),
    field("site_contact", "site_contact", "text", "", "site_contact_hint"),
    el("details", {}, el("summary", {}, t("advanced")),
      field("install_name", "install_name", "text", "", "install_name_hint"),
      field("install_port", "install_port", "text", "", "install_port_hint")),
    el("div", { class: "actions" }, el("button", { type: "submit" }, t("install"))));
  const sync = () => (tunnel.hidden = form.https.value !== "tunnel");
  form.addEventListener("change", sync);
  sync();
  form.addEventListener("submit", async (ev) => {
    ev.preventDefault();
    const f = new FormData(form);
    const answers = Object.fromEntries([...f.entries()].map(([k, v]) => [k, String(v).trim()]));
    if (!answers.install_name) answers.install_port = "";
    form.querySelector("button[type=submit]").disabled = true;
    try {
      const { ok, result } = await runJob(t("install"), "POST", "/install", answers);
      if (ok && result) show(saveScreen(result));
      else form.querySelector("button[type=submit]").disabled = false;
    } catch (e) {
      show(banner("bad", e.message), form);
    }
  });
  return form;
}

function saveScreen(s) {
  const check = el("input", { type: "checkbox", id: "saved" });
  const start = el("button", { disabled: true }, t("start_now"));
  check.addEventListener("change", () => (start.disabled = !check.checked));
  start.addEventListener("click", async () => {
    start.disabled = true;
    // The secrets leave the page before Sovrel starts.
    show(el("div", { class: "card" }, el("p", {}, t("working"))));
    const r = await runJob(t("start_now"), "POST", "/start").catch((e) => ({ ok: false, error: e }));
    if (r.ok) {
      show(setupScreen(s.setup_link));
    } else {
      // The setup link stays valid; it is also in Sovrel's log until it is used.
      show(el("div", { class: "card" }, banner("bad", t("start_failed")),
        el("div", { class: "actions" }, el("button", { onclick: () => render() }, t("status")))));
    }
  });
  return el("div", { class: "card" },
    el("h2", {}, t("save_title")),
    banner("warn", t("save_intro")),
    el("p", {}, t("backup_key")), el("div", { class: "secret" }, s.backup_key), copyButton(s.backup_key),
    el("p", {}, t("vault_key")), el("div", { class: "secret" }, s.vault_key), copyButton(s.vault_key),
    el("p", {}, el("label", { for: "saved", class: "inline" }, check, " ", t("saved_check"))),
    el("div", { class: "actions" }, start));
}

function setupScreen(link) {
  const safe = /^https?:\/\//.test(link) ? link : "";
  return el("div", { class: "card" },
    el("h2", {}, t("setup_title")),
    el("p", {}, t("setup_intro")),
    el("p", { class: "link" }, el("a", { href: safe, target: "_blank", rel: "noopener noreferrer" }, link)),
    el("div", { class: "actions" }, el("button", { class: "quiet", onclick: () => render() }, t("status"))));
}

async function dashboard(st) {
  const card = el("div", { class: "card" }, el("h2", {}, t("status") + " — Sovrel " + (st.current_version || "")));
  try {
    const s = await api("GET", "/status");
    if (!s.warnings.length) card.append(banner("ok", t("all_good")));
    for (const w of s.warnings) card.append(banner("warn", w));
    card.append(el("table", {},
      el("tr", {}, el("th", {}, t("service")), el("th", {}, t("state")), el("th", {}, t("health"))),
      s.services.map((x) => el("tr", {}, el("td", {}, x.Service), el("td", {}, x.State), el("td", {}, x.Health || "")))));
    card.append(el("p", { class: "muted" }, t("newest_backup") + ": " + (s.newest_backup || t("none"))));
  } catch (e) {
    card.append(banner("warn", e.message));
  }
  const canUndo = await api("GET", "/rollback").then(() => true, () => false);
  const act = (label, fn, primary) => el("button", { class: primary ? "" : "quiet", onclick: fn }, label);
  const job = (title, path) => async () => {
    const r = await runJob(title, "POST", path).catch((e) => ({ ok: false, error: e }));
    if (r.error) jobLog.append(el("li", { class: "error" }, r.error.message));
    render();
  };
  card.append(el("div", { class: "actions" },
    act(st.update_available ? t("update_to") + " " + st.installer_version : t("check_update"), updateView, st.update_available),
    act(t("backup_now"), job(t("backup_now"), "/backup")),
    st.backup_key ? null : act(t("backup_key_setup"), keyView, true),
    act(t("restore"), restoreView),
    canUndo ? act(t("rollback"), rollbackView) : null,
    act(t("doctor"), doctorView),
    act(t("start"), job(t("start"), "/start")),
    act(t("logs"), logsView),
    act(t("refresh"), () => render())));
  return card;
}

async function logsView() {
  const { text } = await api("GET", "/logs");
  show(el("div", { class: "card" }, el("h2", {}, t("logs")), el("pre", { class: "logs" }, text),
    el("div", { class: "actions" }, el("button", { class: "quiet", onclick: () => render() }, t("back")))));
}

async function keyView() {
  const { ok, result } = await runJob(t("backup_key_setup"), "POST", "/backup-key");
  if (!ok || !result) return render();
  const check = el("input", { type: "checkbox", id: "saved" });
  const done = el("button", { disabled: true, onclick: () => render() }, t("back"));
  check.addEventListener("change", () => (done.disabled = !check.checked));
  show(el("div", { class: "card" }, el("h2", {}, t("key_title")), banner("warn", t("key_intro")),
    el("div", { class: "secret" }, result.backup_key), copyButton(result.backup_key),
    el("p", {}, el("label", { for: "saved", class: "inline" }, check, " ", t("saved"))),
    el("div", { class: "actions" }, done)));
}

function sizeText(bytes) {
  if (bytes >= 1e9) return (bytes / 1e9).toFixed(1) + " GB";
  if (bytes >= 1e6) return (bytes / 1e6).toFixed(1) + " MB";
  return Math.ceil(bytes / 1000) + " kB";
}

async function restoreView() {
  const back = el("button", { class: "quiet", type: "button", onclick: () => render() }, t("back"));
  let list;
  try {
    list = await api("GET", "/backups");
  } catch (e) {
    show(banner("bad", e.message), back);
    return;
  }
  const card = el("div", { class: "card" }, el("h2", {}, t("restore")));
  if (!list.length) {
    card.append(banner("warn", t("no_backups")), el("div", { class: "actions" }, back));
    return show(card);
  }
  const pick = el("select", { id: "restore-file" },
    list.map((b) => el("option", { value: b.name },
      b.name + "  " + sizeText(b.bytes) + (b.encrypted ? "" : "  (" + t("not_encrypted") + ")"))));
  const key = field("restore_key", "restore_key", "password", "", "restore_key_hint");
  const keyBox = el("div", {}, key);
  const check = el("input", { type: "checkbox", id: "restore-check" });
  const go = el("button", { type: "button", disabled: true }, t("restore_now"));
  const sync = () => {
    const b = list.find((x) => x.name === pick.value);
    keyBox.hidden = !(b && b.encrypted);
  };
  pick.addEventListener("change", sync);
  check.addEventListener("change", () => (go.disabled = !check.checked));
  sync();
  go.addEventListener("click", async () => {
    const input = keyBox.querySelector("input");
    const body = { name: pick.value, key: keyBox.hidden ? "" : input.value.trim(), confirm: true };
    // The key leaves the page before the restore runs.
    input.value = "";
    go.disabled = true;
    const r = await runJob(t("restore"), "POST", "/restore", body).catch((e) => ({ ok: false, error: e }));
    if (r.error) jobLog.append(el("li", { class: "error" }, r.error.message));
    if (r.ok && r.result && r.result.before) {
      show(el("div", { class: "card" }, el("h2", {}, t("restore")), banner("ok", t("restore_done")),
        el("div", { class: "secret" }, r.result.before),
        el("div", { class: "actions" }, el("button", { class: "quiet", onclick: () => render() }, t("status")))));
    } else {
      render();
    }
  });
  card.append(banner("warn", t("restore_intro")),
    el("label", { for: "restore-file" }, t("backup_file")), pick, keyBox,
    el("p", {}, el("label", { for: "restore-check", class: "inline" }, check, " ", t("restore_check"))),
    el("div", { class: "actions" }, go, back));
  show(card);
}

async function doctorView() {
  const back = el("button", { class: "quiet", onclick: () => render() }, t("back"));
  show(el("div", { class: "card" }, el("h2", {}, t("doctor")), el("p", {}, t("working"))));
  let f;
  try {
    f = await api("GET", "/doctor");
  } catch (e) {
    show(banner("bad", e.message), back);
    return;
  }
  const mark = { ok: "✓", info: "·", warn: "!", fail: "✗" };
  const failed = f.checks.some((c) => c.level === "fail");
  show(el("div", { class: "card" }, el("h2", {}, t("doctor")),
    banner(failed ? "bad" : "ok", t(failed ? "doctor_bad" : "doctor_ok")),
    el("ul", { class: "checks" }, f.checks.map((c) =>
      el("li", { class: c.level }, mark[c.level] + "  " + c.name + ": " + c.text))),
    el("div", { class: "actions" }, back)));
}

async function rollbackView() {
  const back = el("button", { class: "quiet", type: "button", onclick: () => render() }, t("back"));
  let plan;
  try {
    plan = await api("GET", "/rollback");
  } catch (e) {
    show(banner("bad", e.message), back);
    return;
  }
  const last = plan.last;
  const card = el("div", { class: "card" }, el("h2", {}, t("rollback") + ": " + last.to + " → " + last.from));
  card.append(plan.restores_backup
    ? banner("warn", t("rollback_restore") + " (" + plan.backup + ")")
    : banner("ok", t("rollback_keep")));
  const keyBox = el("div", {}, field("restore_key", "rollback_key", "password", "", "restore_key_hint"));
  keyBox.hidden = !plan.encrypted;
  const check = el("input", { type: "checkbox", id: "rollback-check" });
  const go = el("button", { type: "button", disabled: true }, t("rollback_now"));
  check.addEventListener("change", () => (go.disabled = !check.checked));
  go.addEventListener("click", async () => {
    const input = keyBox.querySelector("input");
    const body = { key: keyBox.hidden ? "" : input.value.trim(), confirm: true };
    input.value = "";
    go.disabled = true;
    const r = await runJob(t("rollback"), "POST", "/rollback", body).catch((e) => ({ ok: false, error: e }));
    if (r.error) jobLog.append(el("li", { class: "error" }, r.error.message));
    render();
  });
  card.append(keyBox,
    el("p", {}, el("label", { for: "rollback-check", class: "inline" }, check, " ", t("rollback_check"))),
    el("div", { class: "actions" }, go, back));
  show(card);
}

async function updateView() {
  let plan;
  try {
    plan = await api("GET", "/plan");
  } catch (e) {
    show(banner("bad", e.message), el("button", { class: "quiet", onclick: () => render() }, t("back")));
    return;
  }
  const card = el("div", { class: "card" }, el("h2", {}, t("plan_title") + ": " + plan.current + " → " + plan.target));
  const back = el("button", { class: "quiet", onclick: () => render() }, t("back"));
  if (plan.blocked) {
    card.append(banner("warn", plan.blocked), el("div", { class: "actions" }, back));
    return show(card);
  }
  if (plan.up_to_date) {
    card.append(banner("ok", t("up_to_date")), el("div", { class: "actions" }, back));
    return show(card);
  }
  card.append(el("p", {}, t("recreated") + " " + plan.changed.map((c) => c.service).join(", ")));
  const answers = { keep_sovrel_image: null, values: {} };
  const inputs = [];
  if (plan.sovrel_image) {
    const name = "keep";
    card.append(el("p", {}, t("keep_image") + " (" + plan.sovrel_image + ")"),
      el("div", { class: "choices" },
        el("label", {}, el("input", { type: "radio", name, value: "yes" }), t("yes")),
        el("label", {}, el("input", { type: "radio", name, value: "no", checked: true }), t("no"))));
  }
  if (plan.new_settings.length) {
    card.append(el("p", {}, t("new_settings")));
    for (const s of plan.new_settings) {
      card.append(el("p", { class: "hint" }, s.about));
      if (s.required) {
        const input = el("input", { type: "text", id: "set-" + s.key, "data-key": s.key });
        inputs.push(input);
        card.append(el("label", { for: "set-" + s.key }, s.key + " (" + t("needs_value") + ")"), input);
      } else {
        card.append(el("p", {}, s.key + " = " + (s.default || "")));
      }
    }
  }
  const go = el("button", {}, t("update_now"));
  go.addEventListener("click", async () => {
    if (!confirm(t("confirm_update"))) return;
    if (plan.sovrel_image) answers.keep_sovrel_image = card.querySelector("input[name=keep]:checked").value === "yes";
    for (const i of inputs) answers.values[i.dataset.key] = i.value.trim();
    go.disabled = true;
    await runJob(t("update"), "POST", "/update", answers).catch((e) => jobLog.append(el("li", { class: "error" }, e.message)));
    render();
  });
  card.append(plan.interrupted ? banner("warn", t("update_interrupted")) : banner("ok", t("update_note")), el("div", { class: "actions" }, go, back));
  show(card);
}

document.getElementById("lang").addEventListener("change", (e) => {
  lang = e.target.value;
  localStorage.setItem("sovrel-installer-lang", lang);
  render();
});
document.getElementById("quit").addEventListener("click", async () => {
  await api("POST", "/quit").catch(() => {});
  show(banner("ok", t("bye")));
  jobBox.hidden = true;
});
render();
