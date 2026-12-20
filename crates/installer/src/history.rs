// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! What the last update did, and `rollback`, which undoes a finished one.
//!
//! A finished update keeps, in `.sovrel/` in the install folder:
//!
//! - `last-update.json`: from and to, when, by hand or automatic, the backup taken just
//!   before, and the migration count before and after;
//! - `previous/docker-compose.yml` and `previous/.env`: the files of the release it left.
//!
//! `rollback` puts those files back and starts the old release. When the update ran
//! migrations, the old release can't read the database as it is, so the backup taken before
//! the update is restored too, and everything written since is lost; it says so first.
//!
//! The record also goes to `system_config` ('update.last'), which the IT page reads, the same
//! way the backup service reports to it.

use std::path::PathBuf;
use std::process::Command;

use serde::{Deserialize, Serialize};

use crate::docker::{self, Ctx, Res};
use crate::ops;
use crate::report::Report;
use crate::restore;

/// What the last update did.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct LastUpdate {
    pub from: String,
    pub to: String,
    /// UTC, `2026-12-20T03:12:09Z`.
    pub at: String,
    /// `updated`, `rolled back` (failed and put back in the same run), or `undone` (a
    /// rollback afterwards).
    pub result: String,
    /// `hand` or `auto`.
    pub by: String,
    /// The services whose image changed.
    pub recreated: Vec<String>,
    /// The backup taken just before the update.
    pub backup: Option<String>,
    /// `count|highest` from `_sqlx_migrations`, before and after.
    pub migrations_before: String,
    pub migrations_after: String,
    /// When `rollback` undid it.
    pub undone_at: Option<String>,
    /// Why the update failed, when it did.
    pub message: String,
}

impl LastUpdate {
    /// The update changed the database, so undoing it means restoring the backup.
    pub fn ran_migrations(&self) -> bool {
        self.migrations_before != self.migrations_after
    }
}

fn dir(ctx: &Ctx) -> PathBuf {
    ctx.work.join(".sovrel")
}
fn record_file(ctx: &Ctx) -> PathBuf {
    dir(ctx).join("last-update.json")
}
fn previous(ctx: &Ctx) -> PathBuf {
    dir(ctx).join("previous")
}

/// UTC now, as the logs write it.
pub fn now_utc() -> String {
    docker::capture(Command::new("date").args(["-u", "+%Y-%m-%dT%H:%M:%SZ"]))
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

pub fn load(ctx: &Ctx) -> Option<LastUpdate> {
    let text = std::fs::read_to_string(record_file(ctx)).ok()?;
    serde_json::from_str(&text).ok()
}

fn ensure_dir(ctx: &Ctx, p: &std::path::Path) -> Res<()> {
    std::fs::create_dir_all(p).map_err(|e| format!("can't make {}: {e}", p.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        // previous/.env holds the same secrets as .env.
        let _ = std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o700));
    }
    docker::give_to_owner(ctx, p);
    Ok(())
}

/// Keeps the files of the release an update is leaving, so `rollback` can put them back.
pub fn keep_previous(ctx: &Ctx, env: &str, compose: &str) -> Res<()> {
    ensure_dir(ctx, &dir(ctx))?;
    ensure_dir(ctx, &previous(ctx))?;
    docker::write_file(ctx, &previous(ctx).join(".env"), env, true)?;
    docker::write_file(
        ctx,
        &previous(ctx).join("docker-compose.yml"),
        compose,
        false,
    )
}

/// Saves the record, and hands it to the IT page. Failures only warn: the update itself
/// is done by then.
pub fn save(ctx: &Ctx, rec: &LastUpdate, r: &dyn Report) {
    let saved = ensure_dir(ctx, &dir(ctx)).and_then(|_| {
        let text = serde_json::to_string_pretty(rec).map_err(|e| e.to_string())?;
        docker::write_file(ctx, &record_file(ctx), &text, false)
    });
    if let Err(e) = saved {
        r.warn(&format!("couldn't keep the update record: {e}"));
    }
    let value = serde_json::json!({ "last": rec });
    if put_status(ctx, &value).is_err() {
        r.warn("couldn't show the update on the IT page; the database didn't take it");
    }
}

/// Merges `value` into `system_config` 'update.last', which the IT page reads. Run as the
/// database owner inside the postgres container; the JSON arrives on standard input.
pub fn put_status(ctx: &Ctx, value: &serde_json::Value) -> Res<()> {
    let json = value.to_string();
    if json.contains("$sovrel$") {
        return Err("unexpected text in the record".into());
    }
    let sql = format!(
        "INSERT INTO system_config (key, value, updated_at) VALUES ('update.last', $sovrel${json}$sovrel$::jsonb, NOW()) \
         ON CONFLICT (key) DO UPDATE SET value = system_config.value || EXCLUDED.value, updated_at = NOW();\n"
    );
    let mut c = ctx.compose()?;
    c.args([
        "exec",
        "-T",
        "postgres",
        "sh",
        "-c",
        "psql -q -X -v ON_ERROR_STOP=1 -U \"$POSTGRES_USER\" -d \"$POSTGRES_DB\"",
    ]);
    docker::run_input(&mut c, Some(sql.as_bytes()), &crate::report::Quiet)
}

/// What `rollback` would do, for the menu, the page and `rollback --check`.
#[derive(Debug, Serialize)]
pub struct RollbackPlan {
    pub last: LastUpdate,
    /// The update ran migrations, so the backup is restored and later changes are lost.
    pub restores_backup: bool,
    /// The backup to restore, and whether it needs the secret key.
    pub backup: Option<String>,
    pub encrypted: bool,
    /// Hours since the update finished.
    pub hours: Option<i64>,
}

pub fn rollback_plan(ctx: &Ctx) -> Res<RollbackPlan> {
    if !ctx.installed() {
        return Err("there's no install in this folder".into());
    }
    let last = load(ctx).ok_or(
        "there's no finished update to undo: rollback needs an update made by this installer",
    )?;
    if last.result != "updated" || last.undone_at.is_some() {
        return Err(format!(
            "the last update ({} → {}) is {}, so there's nothing to roll back",
            last.from,
            last.to,
            if last.undone_at.is_some() {
                "already undone"
            } else {
                last.result.as_str()
            }
        ));
    }
    if ctx.current_version().as_deref() != Some(last.to.as_str()) {
        return Err(format!(
            "this folder runs {}, not {} as the last update left it. Roll back by hand (see Upgrading in the docs).",
            ctx.current_version()
                .unwrap_or_else(|| "an unknown release".into()),
            last.to
        ));
    }
    for f in [".env", "docker-compose.yml"] {
        if !previous(ctx).join(f).is_file() {
            return Err(format!(
                "the saved {f} of {} is missing from .sovrel/previous",
                last.from
            ));
        }
    }
    let restores_backup = last.ran_migrations();
    let mut encrypted = false;
    if restores_backup {
        let name = last.backup.clone().ok_or(
            "the update ran migrations, but which backup was taken before it isn't known. Restore it by hand: restore with no name lists them.",
        )?;
        let b = restore::list(ctx)?
            .into_iter()
            .find(|b| b.name == name)
            .ok_or_else(|| {
                format!(
                    "{name}, the backup taken before the update, is no longer in the backup folder"
                )
            })?;
        encrypted = b.encrypted;
    }
    Ok(RollbackPlan {
        hours: hours_since(&last.at),
        backup: last.backup.clone().filter(|_| restores_backup),
        encrypted,
        restores_backup,
        last,
    })
}

/// Hours between `at` (`YYYY-MM-DDTHH:MM:SSZ`) and now.
fn hours_since(at: &str) -> Option<i64> {
    let then = parse_utc(at)?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_secs() as i64;
    Some((now - then) / 3600)
}

/// `YYYY-MM-DDTHH:MM:SSZ` as seconds since 1970.
pub fn parse_utc(at: &str) -> Option<i64> {
    let b = at.as_bytes();
    if b.len() != 20 || b[4] != b'-' || b[10] != b'T' || b[19] != b'Z' {
        return None;
    }
    let n = |r: std::ops::Range<usize>| at.get(r)?.parse::<i64>().ok();
    Some(
        days_from_civil(n(0..4)?, n(5..7)?, n(8..10)?) * 86400
            + n(11..13)? * 3600
            + n(14..16)? * 60
            + n(17..19)?,
    )
}

/// Days since 1970-01-01 for a date in the proleptic Gregorian calendar.
pub fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Puts the release before the last update back. `key` is the backup secret key, needed when
/// the backup is restored and encrypted.
pub fn rollback(ctx: &Ctx, key: Option<&str>, r: &dyn Report) -> Res<()> {
    let plan = rollback_plan(ctx)?;
    let last = &plan.last;
    if plan.encrypted && key.map(str::trim).is_none_or(str::is_empty) {
        return Err(
            "the backup secret key is needed to restore the backup taken before the update".into(),
        );
    }
    let new_env = ctx.read(&ctx.env_file())?;
    let new_compose = ctx.read(&ctx.compose_file())?;
    let old_env = ctx.read(&previous(ctx).join(".env"))?;
    let old_compose = ctx.read(&previous(ctx).join("docker-compose.yml"))?;

    r.step(&format!("Checking {}'s images", last.from));
    crate::update::verify_compose(ctx, &previous(ctx).join("docker-compose.yml"), r)?;

    r.step(&format!(
        "Putting docker-compose.yml and .env back to {}",
        last.from
    ));
    docker::write_file(ctx, &ctx.env_file(), &old_env, true)?;
    docker::write_file(ctx, &ctx.compose_file(), &old_compose, false)?;
    let put_back = |why: String| -> String {
        let _ = docker::write_file(ctx, &ctx.env_file(), &new_env, true);
        let _ = docker::write_file(ctx, &ctx.compose_file(), &new_compose, false);
        let started = ctx.compose().and_then(|mut c| {
            docker::run(c.args(["up", "-d", "--wait", "--wait-timeout", "300"]), r)
        });
        match started {
            Ok(()) => format!("{why}. Sovrel is back on {} and running.", last.to),
            Err(e) => format!(
                "{why}. docker-compose.yml and .env are back to {}, but it didn't start: {e}",
                last.to
            ),
        }
    };

    let pulled = ctx
        .compose()
        .and_then(|mut c| docker::run(c.args(["pull", "--quiet", "--policy", "missing"]), r));
    if let Err(e) = pulled {
        return Err(put_back(format!(
            "couldn't download {}'s images: {e}",
            last.from
        )));
    }

    let result = if let Some(backup) = &plan.backup {
        // restore::run backs up the database as it is now, restores, and starts the release
        // the compose file names, which is the old one by now.
        restore::run(ctx, backup, key, r).map(|_| ())
    } else {
        r.info("The update ran no migrations, so the database stays as it is and nothing is lost.");
        r.step(&format!("Starting {}", last.from));
        ctx.compose().and_then(|mut c| {
            docker::run(c.args(["up", "-d", "--wait", "--wait-timeout", "300"]), r)
        })
    };
    if let Err(e) = result {
        let msg = put_back(format!("the rollback failed: {e}"));
        ops::append_log(
            ctx,
            "updates.log",
            &format!("{} -> {}: rollback failed", last.to, last.from),
            r,
        );
        return Err(msg);
    }

    let mut rec = last.clone();
    rec.undone_at = Some(now_utc());
    rec.result = "undone".into();
    save(ctx, &rec, r);
    ops::append_log(
        ctx,
        "updates.log",
        &format!("{} -> {}: undone by rollback", last.to, last.from),
        r,
    );
    let lost = if plan.restores_backup {
        format!(
            " The database was restored from {}; changes made after the update are gone.",
            plan.backup.as_deref().unwrap_or_default()
        )
    } else {
        String::new()
    };
    ops::notify(
        ctx,
        &format!(
            "Sovrel was rolled back from {} to {}.{lost}",
            last.to, last.from
        ),
        r,
    );
    r.ok(&format!(
        "Sovrel is back on {} and healthy.{lost}",
        last.from
    ));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        assert_eq!(parse_utc("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse_utc("2000-03-01T00:00:00Z"), Some(951_868_800));
        assert_eq!(parse_utc("2026-12-20T00:35:24Z"), Some(1_797_726_924));
        assert_eq!(parse_utc("2026-12-20 00:35:24"), None);
        assert_eq!(parse_utc(""), None);
    }

    #[test]
    fn migrations_decide_restore() {
        let mut u = LastUpdate {
            migrations_before: "59|59".into(),
            migrations_after: "60|60".into(),
            ..Default::default()
        };
        assert!(u.ran_migrations());
        u.migrations_after = "59|59".into();
        assert!(!u.ran_migrations());
    }
}
