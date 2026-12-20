// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! What `update`, `rollback` and `restore` share on a Linux host: the database, backups, the
//! rollback copy, the update record and its log, the Discord notice, and starting Sovrel.
//!
//! Root reaches the database as `sovrel_owner` over the socket (peer authentication; setup maps
//! root to that role), and as `postgres` (through `runuser`) only to swap whole databases in a
//! restore.

use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use sovrel_setup::updates::{self, LastUpdate};

use super::render as r;
use super::setup::Out;
use super::sys::{self, Res};

pub const RECORD: &str = "/var/lib/sovrel/state/last-update.json";
pub const LOG: &str = "/var/lib/sovrel/state/updates.log";
pub const POLICY: &str = "/var/lib/sovrel/state/update-policy.json";
pub const NOTICE: &str = "/var/lib/sovrel/state/auto-notice";
/// The database's name while a restore puts another in its place.
const ASIDE: &str = "sovrel_before_restore";

/// For commands that change the install: root, and an install to change.
pub fn require_install() -> Res<()> {
    if !sys::is_root() {
        return Err("run it as root (sudo)".into());
    }
    if !sys::exists(r::ENV_FILE) || super::release::current().is_none() {
        return Err(format!(
            "Sovrel isn't installed on this host ({} or {} is missing). Install it first: sovrel setup",
            r::ENV_FILE,
            super::release::CURRENT
        ));
    }
    Ok(())
}

/// The PostgreSQL port, from `DATABASE_URL` in `sovrel.env`.
pub fn pg_port() -> Res<u16> {
    let text = std::fs::read_to_string(r::ENV_FILE)
        .map_err(|e| format!("can't read {}: {e}", r::ENV_FILE))?;
    let url = sovrel_setup::envfile::get(&text, "DATABASE_URL").unwrap_or_default();
    port_in_url(&url).ok_or_else(|| format!("DATABASE_URL in {} names no port", r::ENV_FILE))
}

fn port_in_url(url: &str) -> Option<u16> {
    url.split(['?', '&'])
        .find_map(|p| p.strip_prefix("port="))
        .and_then(|p| p.parse().ok())
}

/// A PostgreSQL program of the cluster on `port`, so its version matches the server's.
pub fn pg_tool(port: u16, tool: &str) -> String {
    let major = sys::run(Command::new("pg_lsclusters").arg("--no-header"))
        .ok()
        .and_then(|out| {
            out.lines().find_map(|l| {
                let f: Vec<&str> = l.split_whitespace().collect();
                (f.get(2) == Some(&port.to_string().as_str()))
                    .then(|| f.first().map(|s| s.to_string()))
                    .flatten()
            })
        });
    match major {
        Some(m) if Path::new(&format!("/usr/lib/postgresql/{m}/bin/{tool}")).is_file() => {
            format!("/usr/lib/postgresql/{m}/bin/{tool}")
        }
        _ => tool.to_string(),
    }
}

/// psql as `sovrel_owner` on Sovrel's database; the SQL arrives on standard input.
pub fn psql_owner(port: u16, sql: &str) -> Res<String> {
    sys::run_with_input(
        Command::new(pg_tool(port, "psql"))
            .args([
                "-X",
                "-q",
                "-A",
                "-t",
                "-v",
                "ON_ERROR_STOP=1",
                "-h",
                "/run/postgresql",
            ])
            .arg("-p")
            .arg(port.to_string())
            .args(["-U", r::OWNER_ROLE, "-d", r::DB]),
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

pub fn load_record() -> Option<LastUpdate> {
    serde_json::from_str(&std::fs::read_to_string(RECORD).ok()?).ok()
}

/// Keeps the record, and hands it to the IT page. Failures only warn: the work is done.
pub fn save_record(rec: &LastUpdate, out: &Out) {
    let text = serde_json::to_string_pretty(rec).unwrap_or_default();
    if let Err(e) = sys::write_file(RECORD, text.as_bytes(), "root", "root", 0o600, true) {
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
    let mut text = std::fs::read_to_string(LOG).unwrap_or_default();
    text.push_str(&format!("{} {line}\n", updates::now_utc()));
    let _ = sys::write_file(LOG, text.as_bytes(), "root", "root", 0o600, true);
}

/// Whether an update has finished on this host before.
pub fn hand_update_done() -> bool {
    std::fs::read_to_string(LOG).is_ok_and(|t| t.lines().any(|l| l.contains(": updated")))
}

/// Tells the operations Discord webhook (`OPS_DISCORD_WEBHOOK` in `backup.env`), when one is set.
pub fn notify(message: &str, out: &Out) {
    let text = std::fs::read_to_string(r::BACKUP_ENV).unwrap_or_default();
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
    if std::fs::read_to_string(NOTICE).is_ok_and(|v| v.trim() == version) {
        return;
    }
    notify(message, out);
    let _ = sys::write_file(NOTICE, version.as_bytes(), "root", "root", 0o600, true);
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
    let mut v: Vec<Backup> = std::fs::read_dir(r::BACKUPS)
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

/// Runs the backup job now (`sovrel-backup.service`, which also copies it off the server when
/// that is set up) and returns the new backup's name.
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
    sys::systemctl(&["start", "sovrel-backup.service"]).map_err(|e| {
        format!("the backup failed, so nothing was changed: {e}\n(journalctl -u sovrel-backup)")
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
        .and_then(|p| p.parent().map(|d| d.join(name)))
        .filter(|p| p.is_file())
        .unwrap_or_else(|| PathBuf::from(name))
}

/// A file only root can read, removed when dropped.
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
/// fails, it is renamed back.
pub fn restore_dump(file: &Path, key: Option<&Path>, port: u16, out: &Out) -> Res<()> {
    let mut _plain = None;
    let dump: PathBuf = if starts_with_age(file) {
        let key = key.ok_or("this backup is encrypted: the backup secret key is needed")?;
        let tmp = PathBuf::from(r::STATE).join(format!(".restore-{}.dump", std::process::id()));
        _plain = Some(Scratch(tmp.clone()));
        let done = Command::new(tool("age"))
            .arg("-d")
            .arg("-i")
            .arg(key)
            .arg("-o")
            .arg(&tmp)
            .arg(file)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        if !done {
            return Err("the backup didn't decrypt with that key".into());
        }
        tmp
    } else {
        file.to_path_buf()
    };
    if !sys::ok(
        Command::new(pg_tool(port, "pg_restore"))
            .arg("--list")
            .arg(&dump),
    ) {
        return Err("the file isn't a pg_dump custom-format dump".into());
    }

    out.say("    putting the database aside");
    sys::psql_postgres(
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
    let restored = Command::new("runuser")
        .args(["-u", "postgres", "--"])
        .arg(pg_tool(port, "pg_restore"))
        .args(["--create", "--exit-on-error", "-d", "postgres", "-p"])
        .arg(port.to_string())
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
        let back = sys::psql_postgres(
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
    sys::psql_postgres(
        port,
        &format!("DROP DATABASE IF EXISTS {ASIDE} WITH (FORCE);\n"),
    )?;
    Ok(())
}

/// A copy of the database taken just before an update, encrypted to a key made for this run
/// only. The key is in memory-backed storage (`/dev/shm`); both are gone when the run ends.
pub struct RollbackCopy {
    key: Scratch,
    file: Scratch,
}

impl RollbackCopy {
    pub fn take(port: u16, out: &Out) -> Res<Self> {
        out.say("    taking a rollback copy of the database");
        let shm = Path::new("/dev/shm");
        let key_dir = if shm.is_dir() {
            shm
        } else {
            Path::new(r::STATE)
        };
        let pid = std::process::id();
        let key = Scratch(key_dir.join(format!("sovrel-rollback-{pid}.key")));
        let file = Scratch(PathBuf::from(r::STATE).join(format!("rollback-{pid}.dump.age")));
        let made = sys::run(Command::new(tool("age-keygen")).arg("-o").arg(&key.0))
            .and_then(|_| sys::run(Command::new(tool("age-keygen")).arg("-y").arg(&key.0)))?;
        let recipient = made.trim().to_string();
        let mut dump = Command::new(pg_tool(port, "pg_dump"))
            .args(["-Fc", "-h", "/run/postgresql", "-p"])
            .arg(port.to_string())
            .args(["-U", r::OWNER_ROLE, "-d", r::DB])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("pg_dump: {e}"))?;
        let encrypted = Command::new(tool("age"))
            .arg("-r")
            .arg(&recipient)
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
        restore_dump(&self.file.0, Some(&self.key.0), port, out)
    }
}

// ---------------------------------------------------------------------------------------------
// Sovrel's service
// ---------------------------------------------------------------------------------------------

/// The local port Sovrel answers health checks on.
pub fn local_port() -> u16 {
    std::fs::read_to_string(r::ENV_FILE)
        .ok()
        .and_then(|t| sovrel_setup::envfile::get(&t, r::KEY_PORT))
        .and_then(|p| p.parse().ok())
        .unwrap_or(8080)
}

/// Restarts Sovrel and waits until it is healthy.
pub fn start(limit: Duration) -> Res<()> {
    sys::systemctl(&["restart", "sovrel.service"])?;
    let port = local_port();
    let deadline = Instant::now() + limit;
    while !sys::healthy(port) {
        // systemd restarts a crashing Sovrel every few seconds; three times is enough to know.
        let restarts: u32 = sys::run(Command::new("systemctl").args([
            "show",
            "-p",
            "NRestarts",
            "--value",
            "sovrel.service",
        ]))
        .ok()
        .and_then(|n| n.trim().parse().ok())
        .unwrap_or(0);
        if Instant::now() > deadline || restarts >= 3 {
            let log = sys::run(Command::new("journalctl").args([
                "-u",
                "sovrel.service",
                "-n",
                "20",
                "--no-pager",
            ]))
            .unwrap_or_default();
            return Err(if restarts >= 3 {
                format!("Sovrel stopped {restarts} times on start. Its last log lines:\n{log}")
            } else {
                format!(
                    "Sovrel wasn't healthy within {} seconds. Its last log lines:\n{log}",
                    limit.as_secs()
                )
            });
        }
        std::thread::sleep(Duration::from_secs(2));
    }
    Ok(())
}

pub fn stop() -> Res<()> {
    sys::systemctl(&["stop", "sovrel.service"]).map(|_| ())
}

/// Has `release`'s own `sovrel setup --units` write the unit files it expects, so they match the
/// binary that runs them.
pub fn write_units(release: &str) -> Res<()> {
    let exe = super::release::dir(release).join("sovrel");
    sys::run(Command::new(exe).args(["setup", "--units"])).map(|_| ())
}

/// `sovrel migrate` with `release`'s binary, as the schema owner.
pub fn migrate(release: &str, port: u16) -> Res<String> {
    sys::run(
        Command::new(super::release::dir(release).join("sovrel"))
            .arg("migrate")
            .env("DATABASE_MIGRATE_URL", r::database_url(r::OWNER_ROLE, port))
            .env_remove("DATABASE_URL"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn port_from_url() {
        assert_eq!(
            port_in_url("postgresql:///sovrel?host=/run/postgresql&port=5433&user=sovrel_app"),
            Some(5433)
        );
        assert_eq!(
            port_in_url("postgresql:///sovrel?host=/run/postgresql"),
            None
        );
    }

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
