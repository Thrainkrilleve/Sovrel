// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! Restore one backup into this install's database, and list the backups there are.
//!
//! The work is `restore.sh` in the backup image (see docs/wiki/Backups.md): decrypt, check the
//! dump, create `sovrel_app` when it is missing, and `pg_restore` in one transaction, so a
//! failed restore leaves the database as it was. Around it, this takes a backup of the database
//! as it is now (so a wrong restore can be undone), stops Sovrel, and starts it again.
//!
//! The backup secret key reaches the container on standard input and is written to
//! `/dev/shm`, the container's memory-backed storage. It is never an argument, an environment
//! variable or a file on the host, and it is gone when the container ends.

use serde::Serialize;

use crate::docker::{self, Ctx, Res};
use crate::envfile;
use crate::ops;
use crate::report::Report;

/// One backup file in the backup folder.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Backup {
    pub name: String,
    pub bytes: u64,
    /// `.dump.age`: needs the backup secret key. A plain `.dump` is readable by anyone.
    pub encrypted: bool,
}

/// What a finished restore hands back.
#[derive(Debug, Serialize)]
pub struct Outcome {
    pub restored: String,
    /// The backup taken just before, which undoes this restore.
    pub before: Option<String>,
}

/// A backup name `restore.sh` will accept: a plain file name in the backup folder, ending in
/// `.dump` or `.dump.age`. No path, so it can't reach outside that folder.
pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 200
        && !name.starts_with('.')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
        && (name.ends_with(".dump") || name.ends_with(".dump.age"))
}

/// An age secret key as `age-keygen` writes it: `AGE-SECRET-KEY-` and Bech32 in capitals.
pub fn valid_key(key: &str) -> bool {
    key.starts_with("AGE-SECRET-KEY-")
        && key.len() <= 8192
        && key
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '-')
}

/// The backups in the backup folder, newest first. Daily names carry their time, so they
/// sort by name; a file placed there by hand sorts among them by its name.
pub fn list(ctx: &Ctx) -> Res<Vec<Backup>> {
    if !ctx.installed() {
        return Err("there's no install in this folder yet".into());
    }
    let env = ctx.read(&ctx.env_file())?;
    let dir = envfile::get(&env, "BACKUP_DIR")
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "./backups".into());
    let mut v = if envfile::is_absolute_host_path(&dir) {
        // A folder elsewhere on the host: only the backup container sees it.
        let out = docker::capture(ctx.compose()?.args([
            "run",
            "--rm",
            "--no-deps",
            "-T",
            "--entrypoint",
            "sh",
            "backup",
            "-c",
            "cd /backups && for f in *; do [ -f \"$f\" ] && printf '%s %s\\n' \"$(stat -c %s \"$f\")\" \"$f\"; done; true",
        ]))?;
        parse_listing(&out)
    } else {
        let path = ctx.work.join(dir.trim_start_matches("./"));
        match std::fs::read_dir(&path) {
            Ok(entries) => entries
                .filter_map(Result::ok)
                .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
                .filter_map(|e| {
                    let name = e.file_name().to_string_lossy().into_owned();
                    valid_name(&name).then(|| Backup {
                        encrypted: name.ends_with(".age"),
                        bytes: e.metadata().map(|m| m.len()).unwrap_or(0),
                        name,
                    })
                })
                .collect(),
            Err(_) => Vec::new(),
        }
    };
    v.sort_by(|a, b| b.name.cmp(&a.name));
    Ok(v)
}

/// `size name` lines from the backup container.
fn parse_listing(out: &str) -> Vec<Backup> {
    out.lines()
        .filter_map(|l| {
            let (bytes, name) = l.trim().split_once(' ')?;
            valid_name(name).then(|| Backup {
                name: name.to_string(),
                bytes: bytes.parse().unwrap_or(0),
                encrypted: name.ends_with(".age"),
            })
        })
        .collect()
}

/// Replaces the database with the backup `name`. `key` is the backup secret key, needed for
/// an encrypted backup.
pub fn run(ctx: &Ctx, name: &str, key: Option<&str>, r: &dyn Report) -> Res<Outcome> {
    run_then(ctx, name, key, &|| Ok(()), r)
}

/// Like [`run`], with `before_start` once the database is restored and before Sovrel starts.
/// `rollback` puts the old release's files back there: until then the compose file names the
/// newer release, so it is that one's restore program that runs.
pub fn run_then(
    ctx: &Ctx,
    name: &str,
    key: Option<&str>,
    before_start: &dyn Fn() -> Res<()>,
    r: &dyn Report,
) -> Res<Outcome> {
    if !valid_name(name) {
        return Err(format!(
            "\"{name}\" isn't a backup name. Use a file name from the backup folder, ending in .dump.age or .dump."
        ));
    }
    let backups = list(ctx)?;
    let Some(backup) = backups.iter().find(|b| b.name == name) else {
        return Err(format!(
            "there's no backup named {name} in the backup folder"
        ));
    };
    let key = key.map(str::trim).filter(|k| !k.is_empty());
    if backup.encrypted {
        match key {
            None => {
                return Err(format!(
                    "{name} is encrypted. The backup secret key is needed to restore it."
                ));
            }
            Some(k) if !valid_key(k) => {
                return Err(
                    "that isn't a backup secret key. It starts with AGE-SECRET-KEY-.".into(),
                );
            }
            Some(_) => {}
        }
    } else {
        r.warn(&format!(
            "{name} isn't encrypted. Anyone who had the file could read it."
        ));
    }
    let env = ctx.read(&ctx.env_file())?;
    if !ops::has_backup_key(&env) {
        return Err("this install has no backup key, so the database can't be backed up before it is replaced. Set up the backup key first.".into());
    }

    // The database has to run for the backup and the restore; Sovrel doesn't.
    let running = |svc: &str| {
        ops::services(ctx).map(|s| s.iter().any(|x| x.service == svc && x.state == "running"))
    };
    if !running("postgres")? {
        r.step("Starting the database");
        docker::run(
            ctx.compose()?
                .args(["up", "-d", "--wait", "--wait-timeout", "120", "postgres"]),
            r,
        )?;
    }

    r.step("Backing up the database as it is now");
    let before = ops::backup_now_named(ctx, r)?;
    match &before {
        Some(b) => r.info(&format!(
            "If this restore turns out to be the wrong one, restore {b} to undo it."
        )),
        None => r.warn("couldn't tell which file that backup was written to. It is the newest one in the backup folder."),
    }

    r.step("Stopping Sovrel");
    docker::run(ctx.compose()?.args(["stop", "sovrel"]), r)?;

    r.step(&format!("Restoring {name}"));
    // $1 is the file name, checked above and again by restore.sh. The key, when there is one,
    // arrives on standard input.
    let script = "umask 077; \
        if [ -n \"$SOVREL_KEY\" ]; then cat > /dev/shm/backup.key || exit 1; \
        export BACKUP_AGE_IDENTITY_FILE=/dev/shm/backup.key; fi; \
        /usr/local/bin/restore.sh \"/backups/$1\"; s=$?; rm -f /dev/shm/backup.key; exit $s";
    let mut cmd = ctx.compose()?;
    cmd.args(["run", "--rm", "--no-deps", "-T"]);
    if backup.encrypted {
        cmd.args(["-e", "SOVREL_KEY=1"]);
    }
    cmd.args([
        "--entrypoint",
        "sh",
        "backup",
        "-c",
        script,
        "restore",
        name,
    ]);
    let input = key.filter(|_| backup.encrypted).map(|k| format!("{k}\n"));
    let restored = docker::run_input(&mut cmd, input.as_deref().map(str::as_bytes), r);
    if restored.is_ok() {
        before_start()?;
    }

    // Start Sovrel again either way: a failed restore changed nothing, since it runs in one
    // transaction.
    r.step("Starting Sovrel");
    // ops::up runs the migrations again first: a restored database can be behind the image.
    let started = ops::up(ctx, 300, r);

    let undo = before
        .as_deref()
        .map(|b| format!(" To undo it, restore {b}."))
        .unwrap_or_default();
    match (restored, started) {
        (Ok(()), Ok(())) => {
            r.ok(&format!("Restored {name}. Sovrel is running and healthy."));
            r.info("ESI tokens in the restored database need the VAULT_MASTER_KEYS that was in use when the backup was taken. If pilots are asked to sign in again, .env has a different vault key.");
            ops::append_log(ctx, "restores.log", &format!("restored {name}"), r);
            ops::notify(
                ctx,
                &format!("Sovrel: the database was restored from {name}.{undo}"),
                r,
            );
            Ok(Outcome {
                restored: name.to_string(),
                before,
            })
        }
        (Ok(()), Err(e)) => {
            ops::append_log(
                ctx,
                "restores.log",
                &format!("restored {name}, Sovrel did not start"),
                r,
            );
            ops::notify(
                ctx,
                &format!(
                    "Sovrel: the database was restored from {name}, but Sovrel did not start.{undo}"
                ),
                r,
            );
            Err(format!(
                "{name} was restored, but Sovrel didn't start: {e}. Its log says why. A backup made by a newer Sovrel needs that release; restoring {} puts the database back.",
                before.as_deref().unwrap_or("the backup taken just before")
            ))
        }
        (Err(e), started) => {
            ops::append_log(ctx, "restores.log", &format!("restore of {name} failed"), r);
            let state = if started.is_ok() {
                "The database is unchanged and Sovrel is running again."
            } else {
                "The database is unchanged, but Sovrel didn't start again. Use Start."
            };
            Err(format!(
                "the restore failed: {e}. {state} The lines above say why."
            ))
        }
    }
}

/// Bytes as a short size, such as "5.2 MB".
pub fn size(bytes: u64) -> String {
    if bytes >= 1_000_000_000 {
        format!("{:.1} GB", bytes as f64 / 1e9)
    } else if bytes >= 1_000_000 {
        format!("{:.1} MB", bytes as f64 / 1e6)
    } else {
        format!("{} kB", bytes.div_ceil(1000))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert!(valid_name("sovrel-2026-12-13T030000Z.dump.age"));
        assert!(valid_name("sovrel-2026-12-13T030000Z.dump"));
        assert!(valid_name("before-deploy.dump"));
        assert!(!valid_name("../etc/passwd.dump"));
        assert!(!valid_name("a/b.dump"));
        assert!(!valid_name(".sovrel-restore.partial"));
        assert!(!valid_name(".hidden.dump"));
        assert!(!valid_name("notes.txt"));
        assert!(!valid_name("x.dump; rm -rf /"));
        assert!(!valid_name(""));
    }

    #[test]
    fn keys() {
        assert!(valid_key("AGE-SECRET-KEY-PQ-1QQQQ9Z"));
        assert!(!valid_key("age-secret-key-1abc"));
        assert!(!valid_key("AGE-SECRET-KEY-1ABC\nX"));
        assert!(!valid_key("AGE-SECRET-KEY-1ABC $(id)"));
        assert!(!valid_key("1:abcdef"));
    }

    #[test]
    fn listing() {
        let v = parse_listing(
            "5200000 sovrel-2026-12-13T030000Z.dump.age\n12 notes.txt\n40 old.dump\n0 .sovrel-restore.partial\n",
        );
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].bytes, 5_200_000);
        assert!(v[0].encrypted);
        assert!(!v[1].encrypted);
    }

    #[test]
    fn sizes() {
        assert_eq!(size(5_200_000), "5.2 MB");
        assert_eq!(size(900), "1 kB");
        assert_eq!(size(2_500_000_000), "2.5 GB");
    }
}
