// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! The installer's automatic-update policy and its last update, for the IT page. The
//! `sovrel-installer` image writes them to `system_config` ('update.last') after each update,
//! rollback and policy change (crates/installer/src/history.rs). Sovrel reads them, and writes one
//! thing: `paused`, the IT page's switch, which the hourly check on the server reads before it
//! does anything (`SWITCH_SQL` in crates/setup/src/updates.rs).

use serde::{Deserialize, Serialize};
use sqlx::PgPool;

const KEY: &str = "update.last";

#[derive(Serialize, Deserialize, Default, Debug, PartialEq)]
#[serde(default)]
pub struct LastUpdate {
    pub from: String,
    pub to: String,
    /// UTC, as the installer writes it.
    pub at: String,
    /// `updated`, `rolled back` (failed and put back in the same run) or `undone` (rolled back
    /// later by hand).
    pub result: String,
    /// `hand` or `auto`.
    pub by: String,
    pub recreated: Vec<String>,
    pub undone_at: Option<String>,
    /// Why it failed, when it did.
    pub message: String,
}

#[derive(Serialize, Deserialize, Default, Debug, PartialEq)]
#[serde(default)]
pub struct InstallerUpdate {
    /// `off`, `patch` or `all`. `None` until the installer has written a policy.
    pub policy: Option<String>,
    /// `HH:MM-HH:MM`, UTC.
    pub window: Option<String>,
    /// Turned off on the IT page. The policy and the schedule stay on the server.
    pub paused: bool,
    pub last: Option<LastUpdate>,
    /// A Linux install's PostgreSQL major, and the one kept after `sovrel upgrade postgres`.
    pub postgres: Option<Postgres>,
}

#[derive(Serialize, Deserialize, Default, Debug, PartialEq)]
#[serde(default)]
pub struct Postgres {
    pub major: u32,
    pub kept: Option<u32>,
}

fn parse(v: serde_json::Value) -> InstallerUpdate {
    serde_json::from_value(v).unwrap_or_default()
}

/// The stored record; empty for an install the installer never updated.
pub async fn load(db: &PgPool) -> InstallerUpdate {
    let v: Option<serde_json::Value> =
        sqlx::query_scalar("SELECT value FROM system_config WHERE key = $1")
            .bind(KEY)
            .fetch_optional(db)
            .await
            .ok()
            .flatten();
    v.map(parse).unwrap_or_default()
}

/// Turns automatic updates off, or on again. `false`, with nothing changed, when no policy is set
/// on the server: the page can't start what was never set up there.
pub async fn switch(tx: &mut sqlx::PgConnection, on: bool) -> Result<bool, sqlx::Error> {
    let done = sqlx::query(
        "UPDATE system_config
         SET value = value || jsonb_build_object('paused', $2::boolean), updated_at = NOW()
         WHERE key = $1 AND value->>'policy' IN ('patch', 'all')",
    )
    .bind(KEY)
    .bind(!on)
    .execute(tx)
    .await?;
    Ok(done.rows_affected() == 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_the_installer_writes() {
        let v = serde_json::json!({
            "policy": "patch",
            "window": "03:00-05:00",
            "last": {
                "from": "v0.6.7", "to": "v0.6.8", "at": "2026-12-20T03:12:09Z",
                "result": "updated", "by": "auto", "recreated": ["sovrel", "backup"],
                "backup": "sovrel-2026-12-20T031200Z.dump.age",
                "migrations_before": "59|59", "migrations_after": "60|60",
                "undone_at": null, "message": ""
            }
        });
        let u = parse(v);
        assert_eq!(u.policy.as_deref(), Some("patch"));
        assert!(!u.paused);
        let last = u.last.unwrap();
        assert_eq!(last.by, "auto");
        assert_eq!(last.recreated, vec!["sovrel", "backup"]);
        assert_eq!(u.postgres, None);
    }

    #[test]
    fn reads_what_upgrade_postgres_writes() {
        let u = parse(serde_json::json!({ "postgres": { "major": 19, "kept": 18 } }));
        assert_eq!(
            u.postgres,
            Some(Postgres {
                major: 19,
                kept: Some(18)
            })
        );
        let u = parse(serde_json::json!({ "postgres": { "major": 19, "kept": null } }));
        assert_eq!(u.postgres.unwrap().kept, None);
    }

    #[test]
    fn tolerates_partial_and_odd_values() {
        assert_eq!(parse(serde_json::json!({ "policy": "off" })).last, None);
        assert!(parse(serde_json::json!({ "policy": "patch", "paused": true })).paused);
        assert_eq!(
            parse(serde_json::json!("nonsense")),
            InstallerUpdate::default()
        );
    }

    /// The page's switch against a real database, read back with the query the server uses.
    #[tokio::test]
    async fn the_switch_needs_a_policy_and_the_server_reads_it() {
        let Some(url) = std::env::var("DATABASE_URL").ok() else {
            eprintln!("DATABASE_URL not set; skipping");
            return;
        };
        let _lock = crate::exclusive_db_test(&url).await;
        let db = sqlx::PgPool::connect(&url).await.expect("connect");
        sqlx::migrate!("../../migrations")
            .run(&db)
            .await
            .expect("migrate");
        let mut tx = db.begin().await.unwrap();
        let set = "INSERT INTO system_config (key, value) VALUES ('update.last', $1)
                   ON CONFLICT (key) DO UPDATE SET value = system_config.value || EXCLUDED.value";
        let off = async |tx: &mut sqlx::PgConnection| {
            let answer: String = sqlx::query_scalar(sovrel_setup::updates::SWITCH_SQL)
                .fetch_one(tx)
                .await
                .unwrap();
            sovrel_setup::updates::switched_off(Ok(answer)).unwrap()
        };
        sqlx::query("DELETE FROM system_config WHERE key = 'update.last'")
            .execute(&mut *tx)
            .await
            .unwrap();
        // Nothing set up on the server, or set to off there: the switch does nothing.
        assert!(!switch(&mut tx, true).await.unwrap());
        assert!(!off(&mut tx).await);
        sqlx::query(set)
            .bind(serde_json::json!({ "policy": "off", "window": null }))
            .execute(&mut *tx)
            .await
            .unwrap();
        assert!(!switch(&mut tx, true).await.unwrap());
        // With a policy it turns updates off and on, and leaves the rest alone.
        sqlx::query(set)
            .bind(serde_json::json!({ "policy": "patch", "window": "03:00-05:00" }))
            .execute(&mut *tx)
            .await
            .unwrap();
        assert!(switch(&mut tx, false).await.unwrap());
        assert!(off(&mut tx).await);
        let v: serde_json::Value =
            sqlx::query_scalar("SELECT value FROM system_config WHERE key = 'update.last'")
                .fetch_one(&mut *tx)
                .await
                .unwrap();
        let u = parse(v);
        assert!(u.paused);
        assert_eq!(u.policy.as_deref(), Some("patch"));
        assert_eq!(u.window.as_deref(), Some("03:00-05:00"));
        assert!(switch(&mut tx, true).await.unwrap());
        assert!(!off(&mut tx).await);
        // An update's record keeps the switch as it is.
        assert!(switch(&mut tx, false).await.unwrap());
        sqlx::query(set)
            .bind(serde_json::json!({ "last": { "from": "v0.7.0", "to": "v0.7.1" } }))
            .execute(&mut *tx)
            .await
            .unwrap();
        assert!(off(&mut tx).await);
        tx.rollback().await.unwrap();
    }
}
