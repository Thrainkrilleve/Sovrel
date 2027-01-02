// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! What `update`, `rollback` and `restore` share: the database, backups, the rollback copy, the
//! update record and its log, the Discord notice, and starting Sovrel. What differs between
//! Linux and Windows is in [`super::osunix`] and [`super::winops`].

use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use sovrel_setup::BackupKey;
use sovrel_setup::updates::{self, LastUpdate};

use super::cmd::{self, Res};
use super::flow::Out;
use super::os;
pub use super::os::pg_port;
use super::site as r;

/// The last update, for `rollback` and the IT page.
fn record_file() -> PathBuf {
    os::state_dir().join("last-update.json")
}
fn log_file() -> PathBuf {
    os::state_dir().join("updates.log")
}
pub fn policy_file() -> PathBuf {
    os::state_dir().join("update-policy.json")
}
fn notice_file() -> PathBuf {
    os::state_dir().join("auto-notice")
}
/// The database's name while a restore puts another in its place.
const ASIDE: &str = "sovrel_before_restore";

/// For commands that change the install: an administrator, and an install to change.
pub fn require_install() -> Res<()> {
    if !os::is_admin() {
        return Err(os::AS_ADMIN.into());
    }
    if !os::env_file().exists() || super::release::current().is_none() {
        return Err(format!(
            "Sovrel isn't installed on this host ({} or {} is missing). Install it first: sovrel setup",
            os::env_file().display(),
            os::current_link().display()
        ));
    }
    Ok(())
}

/// psql as `sovrel_owner` on Sovrel's database; the SQL arrives on standard input.
pub fn psql_owner(port: u16, sql: &str) -> Res<String> {
    let mut c = Command::new(os::pg_tool(port, "psql"));
    c.args(["-X", "-q", "-A", "-t", "-v", "ON_ERROR_STOP=1"]);
    os::as_owner(&mut c, port)?;
    cmd::run_with_input(c.args(["-d", r::DB]), sql)
}

/// psql as the `postgres` superuser, on the database `postgres`.
fn psql_superuser(port: u16, sql: &str) -> Res<String> {
    let mut c = os::as_superuser(port, "psql")?;
    cmd::run_with_input(
        c.args(["-X", "-q", "-v", "ON_ERROR_STOP=1", "-d", "postgres"]),
        sql,
    )
}

/// `count|highest` from `_sqlx_migrations`. A change means migrations ran.
pub fn migrations(port: u16) -> Res<String> {
    Ok(psql_owner(
        port,
        "SELECT count(*), coalesce(max(version), 0) FROM _sqlx_migrations;\n",
    )?
    .trim()
    .to_string())
}

/// Merges `value` into `system_config` 'update.last', which the IT page reads.
pub fn put_status(port: u16, value: &serde_json::Value) -> Res<()> {
    let json = value.to_string();
    if json.contains("$sovrel$") {
        return Err("unexpected text in the record".into());
    }
    psql_owner(
        port,
        &format!(
            "INSERT INTO system_config (key, value, updated_at) VALUES ('update.last', $sovrel${json}$sovrel$::jsonb, NOW()) \
             ON CONFLICT (key) DO UPDATE SET value = system_config.value || EXCLUDED.value, updated_at = NOW();\n"
        ),
    )
    .map(|_| ())
}

/// Whether automatic updates are turned off on the IT page. An error when the database can't say.
pub fn switched_off() -> Res<bool> {
    updates::switched_off(
        pg_port().and_then(|port| psql_owner(port, &format!("{};\n", updates::SWITCH_SQL))),
    )
}

pub fn load_record() -> Option<LastUpdate> {
    serde_json::from_str(&std::fs::read_to_string(record_file()).ok()?).ok()
}

/// Keeps the record, and hands it to the IT page. Failures only warn: the work is done.
pub fn save_record(rec: &LastUpdate, out: &Out) {
    let text = serde_json::to_string_pretty(rec).unwrap_or_default();
    if let Err(e) = os::write_private(&record_file(), text.as_bytes()) {
        out.say(format!("    warning: couldn't keep the update record: {e}"));
    }
    let shown = pg_port().and_then(|p| put_status(p, &serde_json::json!({ "last": rec })));
    if shown.is_err() {
        out.say(
            "    warning: couldn't show the update on the IT page; the database didn't take it",
        );
    }
}

/// Adds a line to `updates.log`, as the installer writes it.
pub fn log_line(line: &str) {
    let mut text = std::fs::read_to_string(log_file()).unwrap_or_default();
    text.push_str(&format!("{} {line}\n", updates::now_utc()));
    let _ = os::write_private(&log_file(), text.as_bytes());
}

/// Whether an update has finished on this host before.
pub fn hand_update_done() -> bool {
    std::fs::read_to_string(log_file()).is_ok_and(|t| t.lines().any(|l| l.contains(": updated")))
}

/// Tells the operations Discord webhook (`OPS_DISCORD_WEBHOOK` in `backup.env`), when one is set.
pub fn notify(message: &str, out: &Out) {
    let text = std::fs::read_to_string(os::backup_env()).unwrap_or_default();
    let Some(hook) =
        sovrel_setup::envfile::get(&text, "OPS_DISCORD_WEBHOOK").filter(|h| !h.is_empty())
    else {
        return;
    };
    let Ok(rt) = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    else {
        return;
    };
    rt.block_on(sovrel_backup::notify::send(Some(&hook), message, &|m| {
        out.say(format!("    warning: Discord: {m}"))
    }));
}

/// Sends `message` once per release, so the hourly check doesn't repeat it.
pub fn notify_once(version: &str, message: &str, out: &Out) {
    if std::fs::read_to_string(notice_file()).is_ok_and(|v| v.trim() == version) {
        return;
    }
    notify(message, out);
    let _ = os::write_private(&notice_file(), version.as_bytes());
}

// ---------------------------------------------------------------------------------------------
// Backups
// ---------------------------------------------------------------------------------------------

/// A plain file name in the backup folder, ending in `.dump` or `.dump.age`.
pub fn valid_backup_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 200
        && !name.starts_with('.')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
        && (name.ends_with(".dump") || name.ends_with(".dump.age"))
}

pub struct Backup {
    pub name: String,
    pub bytes: u64,
    pub encrypted: bool,
    modified: std::time::SystemTime,
}

/// The backups in the backup folder, newest first.
pub fn backups() -> Vec<Backup> {
    let mut v: Vec<Backup> = std::fs::read_dir(os::backups_dir())
        .map(|d| {
            d.flatten()
                .filter_map(|e| {
                    let name = e.file_name().to_str()?.to_string();
                    let m = e.metadata().ok()?;
                    (valid_backup_name(&name) && m.is_file()).then(|| Backup {
                        encrypted: name.ends_with(".age"),
                        bytes: m.len(),
                        modified: m.modified().unwrap_or(std::time::UNIX_EPOCH),
                        name,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort_by(|a, b| b.modified.cmp(&a.modified).then(b.name.cmp(&a.name)));
    v
}

/// Runs the backup job now and returns the new backup's name.
pub fn backup_now(out: &Out) -> Res<String> {
    out.say("    backing up the database");
    let before = backups().first().map(|b| b.name.clone());
    // Backup names go down to the second, and a second backup within the same second would
    // replace the first (and look like no backup at all). Wait for the next second.
    for _ in 0..15 {
        let stamp = sovrel_setup::updates::now_utc().replace(':', "");
        if !before.as_deref().is_some_and(|b| b.contains(&stamp)) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    os::run_backup().map_err(|e| {
        format!(
            "the backup failed, so nothing was changed: {e}\n(its log: {})",
            os::BACKUP_LOG
        )
    })?;
    let newest = backups()
        .into_iter()
        .next()
        .map(|b| b.name)
        .filter(|n| Some(n) != before.as_ref())
        .ok_or("the backup job ran but wrote no new backup, so nothing was changed")?;
    out.say(format!("    backup {newest}"));
    Ok(newest)
}

fn starts_with_age(path: &Path) -> bool {
    let mut magic = [0u8; 19];
    std::fs::File::open(path)
        .and_then(|mut f| f.read_exact(&mut magic))
        .is_ok()
        && &magic == b"age-encryption.org/"
}

/// `age` and `age-keygen` from the running release.
fn tool(name: &str) -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| {
            p.parent()
                .map(|d| d.join(format!("{name}{}", std::env::consts::EXE_SUFFIX)))
        })
        .filter(|p| p.is_file())
        .unwrap_or_else(|| PathBuf::from(name))
}

/// A file in the state folder, which only an administrator can read; removed when dropped.
struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Puts the dump in `file` in place of Sovrel's database. Sovrel must be stopped.
///
/// The database is restored whole (`pg_restore --create`), so tables a newer release added go
/// too. The current one is renamed aside first and dropped only once the restore worked; if it
/// fails, it is renamed back. `key` is the age secret key itself: it goes to `age` on standard
/// input and is never written to disk.
pub fn restore_dump(file: &Path, key: Option<&str>, port: u16, out: &Out) -> Res<()> {
    let mut _plain = None;
    let dump: PathBuf = if starts_with_age(file) {
        let key = key.ok_or("this backup is encrypted: the backup secret key is needed")?;
        let tmp = os::state_dir().join(format!(".restore-{}.dump", std::process::id()));
        _plain = Some(Scratch(tmp.clone()));
        cmd::run_with_input(
            Command::new(tool("age"))
                .args(["-d", "-i", "-", "-o"])
                .arg(&tmp)
                .arg(file),
            &format!("{key}\n"),
        )
        .map_err(|_| "the backup didn't decrypt with that key")?;
        tmp
    } else {
        file.to_path_buf()
    };
    if !cmd::ok(
        Command::new(os::pg_tool(port, "pg_restore"))
            .arg("--list")
            .arg(&dump),
    ) {
        return Err("the file isn't a pg_dump custom-format dump".into());
    }

    out.say("    putting the database aside");
    psql_superuser(
        port,
        &format!(
            "DROP DATABASE IF EXISTS {ASIDE} WITH (FORCE);\n\
             SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE datname = '{db}' AND pid <> pg_backend_pid();\n\
             ALTER DATABASE {db} RENAME TO {ASIDE};\n",
            db = r::DB
        ),
    )?;
    out.say("    restoring");
    let input = std::fs::File::open(&dump).map_err(|e| format!("{}: {e}", dump.display()))?;
    let restored = os::as_superuser(port, "pg_restore")?
        .args(["--create", "--exit-on-error", "-d", "postgres"])
        .stdin(input)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output();
    let err = match restored {
        Ok(o) if o.status.success() => None,
        Ok(o) => Some(String::from_utf8_lossy(&o.stderr).trim().to_string()),
        Err(e) => Some(e.to_string()),
    };
    if let Some(e) = err {
        let back = psql_superuser(
            port,
            &format!(
                "DROP DATABASE IF EXISTS {db} WITH (FORCE);\nALTER DATABASE {ASIDE} RENAME TO {db};\n",
                db = r::DB
            ),
        );
        let tail: Vec<&str> = e.lines().rev().take(6).collect();
        return Err(match back {
            Ok(_) => format!(
                "pg_restore failed, and the database is back as it was:\n{}",
                tail.into_iter().rev().collect::<Vec<_>>().join("\n")
            ),
            Err(b) => format!(
                "pg_restore failed ({}), and putting the database back failed too: {b}. It is named {ASIDE} now.",
                tail.first().unwrap_or(&"")
            ),
        });
    }
    psql_superuser(
        port,
        &format!("DROP DATABASE IF EXISTS {ASIDE} WITH (FORCE);\n"),
    )?;
    Ok(())
}

/// A copy of the database taken just before an update, encrypted to a key made for this run
/// only. The key is never written anywhere; it and the copy are gone when the run ends.
pub struct RollbackCopy {
    key: BackupKey,
    file: Scratch,
}

impl RollbackCopy {
    pub fn take(port: u16, out: &Out) -> Res<Self> {
        out.say("    taking a rollback copy of the database");
        let pid = std::process::id();
        let key = sovrel_setup::backup_key(&tool("age-keygen").to_string_lossy())?;
        let file = Scratch(os::state_dir().join(format!("rollback-{pid}.dump.age")));
        let mut dump = Command::new(os::pg_tool(port, "pg_dump"));
        os::as_owner(&mut dump, port)?;
        let mut dump = dump
            .args(["-Fc", "-d", r::DB])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("pg_dump: {e}"))?;
        let encrypted = Command::new(tool("age"))
            .arg("-r")
            .arg(&key.recipient)
            .arg("-o")
            .arg(&file.0)
            .stdin(dump.stdout.take().ok_or("pg_dump gave no output")?)
            .stderr(Stdio::piped())
            .output()
            .map_err(|e| format!("age: {e}"))?;
        let dumped = dump.wait_with_output().map_err(|e| e.to_string())?;
        if !dumped.status.success() || !encrypted.status.success() {
            return Err(format!(
                "the rollback copy failed: {}{}",
                String::from_utf8_lossy(&dumped.stderr).trim(),
                String::from_utf8_lossy(&encrypted.stderr).trim()
            ));
        }
        let size = std::fs::metadata(&file.0).map(|m| m.len()).unwrap_or(0);
        if size < 64 {
            return Err("the rollback copy came out empty".into());
        }
        Ok(Self { key, file })
    }

    pub fn restore(&self, port: u16, out: &Out) -> Res<()> {
        restore_dump(&self.file.0, Some(&self.key.secret), port, out)
    }
}

// ---------------------------------------------------------------------------------------------
// Sovrel's service
// ---------------------------------------------------------------------------------------------

/// The local port Sovrel answers health checks on.
pub fn local_port() -> u16 {
    std::fs::read_to_string(os::env_file())
        .ok()
        .and_then(|t| sovrel_setup::envfile::get(&t, r::KEY_PORT))
        .and_then(|p| p.parse().ok())
        .unwrap_or(8080)
}

/// Restarts Sovrel and waits until it is healthy.
pub fn start(limit: Duration) -> Res<()> {
    let log = || format!("Its last log lines:\n{}", os::app_log_tail());
    os::restart_app().map_err(|e| format!("{e}\n{}", log()))?;
    let port = local_port();
    let deadline = Instant::now() + limit;
    let mut crashes = os::Crashes::default();
    while !cmd::healthy(port) {
        // A crashing Sovrel is restarted every few seconds; three times is enough to know.
        let n = crashes.count();
        if n >= 3 {
            return Err(format!("Sovrel stopped {n} times on start. {}", log()));
        }
        if Instant::now() > deadline {
            return Err(format!(
                "Sovrel wasn't healthy within {} seconds. {}",
                limit.as_secs(),
                log()
            ));
        }
        std::thread::sleep(Duration::from_secs(2));
    }
    Ok(())
}

pub fn stop() -> Res<()> {
    os::stop_app()
}

/// `sovrel migrate` with `release`'s binary, as the schema owner.
pub fn migrate(release: &str, port: u16) -> Res<String> {
    cmd::run(
        Command::new(super::release::dir(release).join(os::EXE))
            .arg("migrate")
            .env("DATABASE_MIGRATE_URL", os::owner_url(port)?)
            .env_remove("DATABASE_URL"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backup_names() {
        assert!(valid_backup_name("sovrel-2026-12-13T030000Z.dump.age"));
        assert!(valid_backup_name("before-restore.dump"));
        for bad in [
            "",
            ".hidden.dump",
            "../x.dump",
            "a/b.dump.age",
            "x.sql",
            "x y.dump",
        ] {
            assert!(!valid_backup_name(bad), "{bad}");
        }
    }
}
