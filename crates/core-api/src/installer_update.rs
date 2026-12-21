// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! The installer's automatic-update policy and its last update, for the IT page. The
//! `sovrel-installer` image writes them to `system_config` ('update.last') after each update,
//! rollback and policy change (crates/installer/src/history.rs); Sovrel only reads them.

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
        assert_eq!(
            parse(serde_json::json!("nonsense")),
            InstallerUpdate::default()
        );
    }
}
