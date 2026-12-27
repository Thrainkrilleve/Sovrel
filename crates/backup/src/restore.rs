// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! Restores one backup into the database named by `PGDATABASE`, as `restore.sh` did.
//!
//! An age file is decrypted with the identity at `BACKUP_AGE_IDENTITY_FILE` (default
//! `/run/secrets/backup.key`), mounted for this command only. On a database that never ran
//! Sovrel's init script, `sovrel_app` is created first so the dump's grants succeed; it gets
//! `POSTGRES_APP_PASSWORD` when that is set. Other client sessions stop the restore unless
//! `RESTORE_FORCE=1`. The database is emptied first, in the same transaction, so what a newer
//! release added is gone too and a failed restore changes nothing. The decrypted dump is written next to the source (or in the backup folder)
//! and removed when the restore ends, whatever happens.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::settings::{Env, Settings};

fn say(msg: &str) {
    println!("restore: {msg}");
}

/// Removes the decrypted dump when the restore ends.
struct Scratch(Option<PathBuf>);

impl Drop for Scratch {
    fn drop(&mut self) {
        if let Some(p) = &self.0 {
            let _ = std::fs::remove_file(p);
        }
    }
}

fn psql_value(sql: &str) -> Result<String, String> {
    let out = Command::new("psql")
        .args(["-X", "-A", "-t", "-v", "ON_ERROR_STOP=1", "-c", sql])
        .stderr(Stdio::inherit())
        .output()
        .map_err(|e| format!("psql: {e}"))?;
    if !out.status.success() {
        return Err("a query on the database failed".into());
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Runs SQL from standard input, with psql variables.
fn psql_script(sql: &str, vars: &[(&str, &str)]) -> Result<(), String> {
    let mut c = Command::new("psql");
    c.args(["-q", "-X", "-v", "ON_ERROR_STOP=1"]);
    for (k, v) in vars {
        c.arg("-v").arg(format!("{k}={v}"));
    }
    let mut child = c
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|e| format!("psql: {e}"))?;
    if let Some(mut i) = child.stdin.take() {
        i.write_all(sql.as_bytes()).map_err(|e| e.to_string())?;
    }
    match child.wait() {
        Ok(s) if s.success() => Ok(()),
        _ => Err("a statement on the database failed".into()),
    }
}

/// Everything Sovrel has is in `public`. `pg_restore --clean` drops only what the dump names, so
/// a table a newer release added stays: its foreign keys then stop the restore, and without any
/// it would stop that release's migration later. The new schema is as initdb makes it.
const EMPTY: &str = "SET client_min_messages = warning;
DROP SCHEMA IF EXISTS public CASCADE;
CREATE SCHEMA public AUTHORIZATION pg_database_owner;
COMMENT ON SCHEMA public IS 'standard public schema';
GRANT USAGE ON SCHEMA public TO PUBLIC;
";

/// Empties the database and loads `dump`, in one transaction. `pg_restore` writes SQL, which goes
/// to `psql`; COMMIT is sent only once `pg_restore` has written all of it without an error.
fn replace_all(db: &str, dump: &Path) -> Result<(), String> {
    let mut to = Command::new("psql")
        .args(["-q", "-X", "-v", "ON_ERROR_STOP=1", "-d", db])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .map_err(|e| format!("psql: {e}"))?;
    let mut from = Command::new("pg_restore")
        .args(["--clean", "--if-exists", "-f", "-"])
        .arg(dump)
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| {
            let _ = to.kill();
            let _ = to.wait();
            format!("pg_restore: {e}")
        })?;
    let (Some(mut sql), Some(mut out)) = (to.stdin.take(), from.stdout.take()) else {
        return Err("no pipe to psql".into());
    };
    let sent = sql
        .write_all(format!("BEGIN;\n{EMPTY}").as_bytes())
        .and_then(|_| std::io::copy(&mut out, &mut sql));
    // Closed before waiting, so a pg_restore still writing to a psql that stopped ends too.
    drop(out);
    let read = from.wait().is_ok_and(|s| s.success());
    let committed = sent.is_ok() && read && sql.write_all(b"\nCOMMIT;\n").is_ok();
    // Without the COMMIT, psql reaches the end of its input and the transaction is undone.
    drop(sql);
    let loaded = to.wait().is_ok_and(|s| s.success());
    if committed && loaded {
        Ok(())
    } else {
        Err("pg_restore failed; the database was left as it was".into())
    }
}

fn writable(dir: &Path) -> bool {
    let probe = dir.join(".sovrel-restore-probe");
    let ok = std::fs::write(&probe, b"").is_ok();
    let _ = std::fs::remove_file(&probe);
    ok
}

fn starts_with_age(path: &Path) -> bool {
    let mut magic = [0u8; 19];
    std::fs::File::open(path)
        .and_then(|mut f| f.read_exact(&mut magic))
        .is_ok()
        && &magic == b"age-encryption.org/"
}

pub fn restore(s: &Settings, env: Env, src: &Path) -> Result<(), String> {
    if !src.is_file() {
        return Err("file not found".into());
    }
    let db = env("PGDATABASE").unwrap_or_default();
    if db.is_empty() || !db.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        return Err("PGDATABASE must be letters, digits, or underscore".into());
    }
    let app_pass = env("POSTGRES_APP_PASSWORD");
    if let Some(p) = &app_pass
        && !p.bytes().all(|b| b.is_ascii_alphanumeric())
    {
        return Err("POSTGRES_APP_PASSWORD must be letters and digits".into());
    }

    let mut scratch = Scratch(None);
    let dump: PathBuf = if starts_with_age(src) {
        let id = PathBuf::from(
            env("BACKUP_AGE_IDENTITY_FILE").unwrap_or_else(|| "/run/secrets/backup.key".into()),
        );
        let Ok(key) = std::fs::read_to_string(&id) else {
            return Err(format!(
                "mount the age identity at {} (or set BACKUP_AGE_IDENTITY_FILE).\nrestore: that file is the secret key from age-keygen. It is not stored on the server for the daily job, and it is not VAULT_MASTER_KEYS.",
                id.display()
            ));
        };
        if !key.contains("AGE-SECRET-KEY-") {
            return Err("the identity file has no age secret key. The file was not logged.".into());
        }
        drop(key);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if let Ok(m) = std::fs::metadata(&id) {
                let mode = m.permissions().mode() & 0o777;
                if mode != 0o600 && mode != 0o400 {
                    eprintln!(
                        "restore: the identity file mode is {mode:o}. Prefer 600, and delete the copy from the server when this restore is done."
                    );
                }
            }
        }
        let here = src
            .parent()
            .filter(|d| !d.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let work = if writable(here) {
            here.join(".sovrel-restore.partial")
        } else if writable(&s.dir) {
            s.dir.join(".sovrel-restore.partial")
        } else {
            return Err(format!(
                "nowhere to write the decrypted dump (the source directory and {} are not writable)",
                s.dir.display()
            ));
        };
        let _ = std::fs::remove_file(&work);
        scratch.0 = Some(work.clone());
        let out = Command::new("age")
            .env("AGE_PQC_REQUIRED", "YES")
            .arg("-d")
            .arg("-i")
            .arg(&id)
            .arg("-o")
            .arg(&work)
            .arg(src)
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .output()
            .map_err(|e| format!("age: {e}"))?;
        if !out.status.success() {
            let t = String::from_utf8_lossy(&out.stderr);
            return Err(if t.contains("AGE-SECRET-KEY-") {
                "decryption failed (details withheld)".into()
            } else {
                format!(
                    "decryption failed: {}",
                    crate::plan::one_line(&t)
                        .chars()
                        .take(200)
                        .collect::<String>()
                        .trim()
                )
            });
        }
        work
    } else {
        eprintln!(
            "restore: this file is not age-encrypted. It is a plaintext dump, and it is readable by anyone who has the file."
        );
        src.to_path_buf()
    };

    let readable = Command::new("pg_restore")
        .arg("--list")
        .arg(&dump)
        .stdout(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    if !readable {
        return Err("the file is not a pg_dump custom-format dump".into());
    }
    if !Command::new("pg_isready")
        .arg("-q")
        .status()
        .is_ok_and(|s| s.success())
    {
        return Err("the database is not reachable".into());
    }
    let busy = psql_value(
        "SELECT count(*) FROM pg_stat_activity
         WHERE datname = current_database()
           AND pid <> pg_backend_pid()
           AND backend_type = 'client backend'
           AND usename IS DISTINCT FROM session_user",
    )?;
    if busy != "0" && !busy.is_empty() && env("RESTORE_FORCE").as_deref() != Some("1") {
        return Err(
            "other clients are connected. Stop Sovrel first (docker compose stop sovrel), or set RESTORE_FORCE=1."
                .into(),
        );
    }
    if psql_value("SELECT 1 FROM pg_roles WHERE rolname = 'sovrel_app'")? != "1" {
        match &app_pass {
            Some(p) => {
                psql_script(
                    "CREATE ROLE sovrel_app LOGIN PASSWORD :'app_pass';\n",
                    &[("app_pass", p)],
                )?;
                say("created sovrel_app");
            }
            None => {
                psql_script("CREATE ROLE sovrel_app LOGIN;\n", &[])?;
                eprintln!(
                    "restore: created sovrel_app with no password. Set one before starting Sovrel."
                );
            }
        }
    }
    psql_script(
        "GRANT CONNECT ON DATABASE :\"dbname\" TO sovrel_app;\n",
        &[("dbname", &db)],
    )?;
    replace_all(&db, &dump)?;
    say("done");
    say(
        "the age identity only decrypted the file. ESI tokens inside still need the same VAULT_MASTER_KEYS that was in use when the dump was taken. Start Sovrel with that key.",
    );
    Ok(())
}
