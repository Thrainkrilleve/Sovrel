// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! What an add-on read and wrote through the WIT 0.1.3 and later calls, counted per day
//! (`addon_usage`), and its own audit-log entries (`host.audit`).
//!
//! Counting is how an admin sees an add-on's reach without the audit log filling up with a job
//! that reads every five minutes: the admin card shows the last 7 days. Counts are kept 30
//! days. A count that can't be written is only traced; it never fails the call.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use super::org::Who;
use crate::AppState;

pub const FLEET_READS: &str = "fleet_reads";
pub const PAP_ROWS: &str = "pap_rows";
pub const PAGE_READS: &str = "page_reads";
pub const STRUCTURE_ROWS: &str = "structure_rows";
pub const AUDIT_ENTRIES: &str = "audit_entries";

/// Audit entries per add-on per minute.
pub const AUDIT_PER_MINUTE: u32 = 120;
const MAX_TARGET: usize = 200;
const MAX_DETAIL: usize = 4096;
const KEEP_DAYS: i32 = 30;

pub async fn count(db: &PgPool, addon: Uuid, what: &str, n: i64) {
    let res = sqlx::query(
        "INSERT INTO addon_usage (addon_id, what, count) VALUES ($1, $2, $3)
         ON CONFLICT (addon_id, day, what) DO UPDATE SET count = addon_usage.count + EXCLUDED.count",
    )
    .bind(addon)
    .bind(what)
    .bind(n)
    .execute(db)
    .await;
    if let Err(e) = res {
        tracing::warn!(error = %e, %addon, what, "Add-on usage wasn't counted");
    }
}

/// The last 7 days, per add-on: `what` → total.
#[derive(Serialize, Default, Debug, PartialEq)]
pub struct Week {
    pub fleet_reads: i64,
    pub pap_rows: i64,
    pub page_reads: i64,
    pub structure_rows: i64,
    pub audit_entries: i64,
}

pub async fn weeks(db: &PgPool) -> Result<HashMap<Uuid, Week>, sqlx::Error> {
    let rows: Vec<(Uuid, String, i64)> = sqlx::query_as(
        "SELECT addon_id, what, SUM(count)::BIGINT FROM addon_usage
         WHERE day > CURRENT_DATE - 7 GROUP BY addon_id, what",
    )
    .fetch_all(db)
    .await?;
    let mut out: HashMap<Uuid, Week> = HashMap::new();
    for (addon, what, n) in rows {
        let w = out.entry(addon).or_default();
        match what.as_str() {
            FLEET_READS => w.fleet_reads = n,
            PAP_ROWS => w.pap_rows = n,
            PAGE_READS => w.page_reads = n,
            STRUCTURE_ROWS => w.structure_rows = n,
            AUDIT_ENTRIES => w.audit_entries = n,
            _ => {}
        }
    }
    Ok(out)
}

pub async fn purge(db: &PgPool) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM addon_usage WHERE day < CURRENT_DATE - $1")
        .bind(KEEP_DAYS)
        .execute(db)
        .await?;
    Ok(())
}

/// `action` as written: lowercase letters, digits, `_` and `.`, not starting or ending with a
/// dot and with no empty part.
fn valid_action(a: &str) -> bool {
    (1..=64).contains(&a.len())
        && a.bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_' || c == b'.')
        && a.split('.').all(|p| !p.is_empty())
}

/// Checks an entry and returns what goes in `metadata`. Pure.
fn entry(
    slug: &str,
    action: &str,
    target: &str,
    detail: &str,
) -> Result<(String, serde_json::Value), String> {
    if !valid_action(action) {
        return Err(
            "An audit action is 1 to 64 lowercase letters, digits, '_' and '.', like \
             \"coins.granted\""
                .into(),
        );
    }
    if target.chars().count() > MAX_TARGET || target.chars().any(char::is_control) {
        return Err(format!(
            "An audit target is at most {MAX_TARGET} characters of plain text"
        ));
    }
    if detail.len() > MAX_DETAIL {
        return Err(format!("An audit detail is at most {MAX_DETAIL} bytes"));
    }
    let detail = if detail.trim().is_empty() {
        serde_json::Value::Object(Default::default())
    } else {
        match serde_json::from_str::<serde_json::Value>(detail) {
            Ok(v @ serde_json::Value::Object(_)) => v,
            _ => return Err("An audit detail is a JSON object, or empty".into()),
        }
    };
    Ok((
        format!("addon.{slug}.{action}"),
        json!({ "slug": slug, "target": target, "detail": detail }),
    ))
}

/// Takes one entry from the add-on's allowance for this minute.
fn take(addon: Uuid) -> bool {
    static ENTRIES: OnceLock<Mutex<HashMap<Uuid, (Instant, u32)>>> = OnceLock::new();
    let mut entries = ENTRIES
        .get_or_init(Mutex::default)
        .lock()
        .expect("audit count lock");
    let now = Instant::now();
    let e = entries.entry(addon).or_insert((now, 0));
    if now.duration_since(e.0) >= Duration::from_secs(60) {
        *e = (now, 0);
    }
    e.1 += 1;
    e.1 <= AUDIT_PER_MINUTE
}

/// `host.audit`: an entry under `addon.<slug>.`, so an add-on can never write one that looks
/// like Sovrel's own or another add-on's. The actor is the pilot making the request (none in a
/// job); the target is the add-on.
pub async fn audit(
    state: &AppState,
    who: &Who,
    action: &str,
    target: &str,
    detail: &str,
) -> Result<(), String> {
    let (action, metadata) = entry(&who.slug, action, target, detail)?;
    if !take(who.addon_id) {
        return Err(format!(
            "More than {AUDIT_PER_MINUTE} audit entries this minute; try again shortly"
        ));
    }
    sqlx::query(
        "INSERT INTO audit_logs (actor_account_id, action, target_type, target_id, metadata)
         VALUES ($1, $2, 'addon', $3, $4)",
    )
    .bind(who.caller)
    .bind(&action)
    .bind(who.addon_id.to_string())
    .bind(metadata)
    .execute(&state.db)
    .await
    .map_err(|_| "The audit log isn't available right now".to_string())?;
    count(&state.db, who.addon_id, AUDIT_ENTRIES, 1).await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries_stay_under_the_addons_name() {
        let (action, meta) = entry("rewards", "coins.granted", "account 1", r#"{"n":5}"#).unwrap();
        assert_eq!(action, "addon.rewards.coins.granted");
        assert_eq!(meta["detail"]["n"], 5);
        assert_eq!(meta["target"], "account 1");
        let (_, empty) = entry("rewards", "x", "", "  ").unwrap();
        assert_eq!(empty["detail"], json!({}));
    }

    #[test]
    fn bad_entries_are_refused() {
        for action in [
            "",
            "Coins",
            "a..b",
            ".a",
            "a.",
            "a b",
            "a/b",
            &"a".repeat(65),
        ] {
            assert!(entry("s", action, "", "").is_err(), "{action:?}");
        }
        assert!(entry("s", "a", &"t".repeat(201), "").is_err());
        assert!(entry("s", "a", "line\nbreak", "").is_err());
        assert!(entry("s", "a", "", "[1]").is_err());
        assert!(entry("s", "a", "", "not json").is_err());
        assert!(entry("s", "a", "", &format!("{{\"x\":\"{}\"}}", "y".repeat(5000))).is_err());
    }
}
