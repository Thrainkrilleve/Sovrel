// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! The database backups' last result, for the IT page. The `backup` Compose service
//! (`docker/backup/backup.sh`) writes it to `system_config` ('backup.status') after each run;
//! Sovrel only reads it.

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;

const KEY: &str = "backup.status";
/// A good backup older than this is late: the service runs daily.
const STALE_AFTER_HOURS: i64 = 36;
/// The backup disk is low below this share of its size (percent)...
const LOW_DISK_PERCENT: i64 = 10;
/// ...or below this many of the last good backup's size.
const LOW_DISK_BACKUPS: i64 = 5;

/// What the backup script stores.
#[derive(Deserialize, Default)]
#[serde(default)]
struct Stored {
    ok: bool,
    at: Option<DateTime<Utc>>,
    reason: String,
    keep_days: Option<i64>,
    hour_utc: Option<i64>,
    last_ok_at: Option<DateTime<Utc>>,
    last_ok_file: Option<String>,
    last_ok_bytes: Option<i64>,
    disk_total_bytes: Option<i64>,
    disk_free_bytes: Option<i64>,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct BackupStatus {
    /// `none` (no backup service has reported), `ok`, `stale` (no good backup for 36 hours)
    /// or `failed` (the last run failed).
    pub state: &'static str,
    /// The last run, good or not.
    pub last_run_at: Option<DateTime<Utc>>,
    /// Why the last run failed.
    pub reason: Option<String>,
    pub last_ok_at: Option<DateTime<Utc>>,
    pub last_ok_file: Option<String>,
    pub last_ok_bytes: Option<i64>,
    pub keep_days: Option<i64>,
    pub hour_utc: Option<i64>,
    /// The backup folder's disk, as of the last run. `None` from a backup service that
    /// doesn't report it yet.
    pub disk_total_bytes: Option<i64>,
    pub disk_free_bytes: Option<i64>,
    /// Free space is under 10% of the disk, or under five backups' worth.
    pub disk_low: bool,
}

pub async fn load(db: &PgPool) -> BackupStatus {
    let value: Option<serde_json::Value> =
        sqlx::query_scalar("SELECT value FROM system_config WHERE key = $1")
            .bind(KEY)
            .fetch_optional(db)
            .await
            .ok()
            .flatten();
    from_value(value, Utc::now())
}

fn from_value(value: Option<serde_json::Value>, now: DateTime<Utc>) -> BackupStatus {
    let Some(stored) = value.and_then(|v| serde_json::from_value::<Stored>(v).ok()) else {
        return BackupStatus {
            state: "none",
            last_run_at: None,
            reason: None,
            last_ok_at: None,
            last_ok_file: None,
            last_ok_bytes: None,
            keep_days: None,
            hour_utc: None,
            disk_total_bytes: None,
            disk_free_bytes: None,
            disk_low: false,
        };
    };
    let fresh = stored
        .last_ok_at
        .is_some_and(|t| now - t <= Duration::hours(STALE_AFTER_HOURS));
    let state = if !stored.ok {
        "failed"
    } else if fresh {
        "ok"
    } else {
        "stale"
    };
    let disk_low = disk_is_low(
        stored.disk_total_bytes,
        stored.disk_free_bytes,
        stored.last_ok_bytes,
    );
    BackupStatus {
        state,
        last_run_at: stored.at,
        reason: (!stored.ok && !stored.reason.is_empty()).then_some(stored.reason),
        last_ok_at: stored.last_ok_at,
        last_ok_file: stored.last_ok_file,
        last_ok_bytes: stored.last_ok_bytes,
        keep_days: stored.keep_days,
        hour_utc: stored.hour_utc,
        disk_total_bytes: stored.disk_total_bytes,
        disk_free_bytes: stored.disk_free_bytes,
        disk_low,
    }
}

fn disk_is_low(total: Option<i64>, free: Option<i64>, last_backup: Option<i64>) -> bool {
    let (Some(total), Some(free)) = (total, free) else {
        return false;
    };
    let under_share =
        total > 0 && free.saturating_mul(100) < total.saturating_mul(LOW_DISK_PERCENT);
    let under_backups =
        last_backup.is_some_and(|b| b > 0 && free < b.saturating_mul(LOW_DISK_BACKUPS));
    under_share || under_backups
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn at(s: &str) -> DateTime<Utc> {
        s.parse().unwrap()
    }

    #[test]
    fn low_disk() {
        const G: i64 = 1 << 30;
        // Plenty of room.
        assert!(!disk_is_low(Some(900 * G), Some(300 * G), Some(5 << 20)));
        // Under 10% of the disk.
        assert!(disk_is_low(Some(900 * G), Some(80 * G), Some(5 << 20)));
        // Room for fewer than five more backups.
        assert!(disk_is_low(Some(900 * G), Some(200 * G), Some(50 * G)));
        // Not reported: no warning.
        assert!(!disk_is_low(None, None, Some(5 << 20)));
        assert!(!disk_is_low(Some(0), Some(0), None));
    }

    #[test]
    fn disk_space_is_read() {
        let v = json!({ "ok": true, "at": "2026-12-09T03:00:05Z",
                        "last_ok_at": "2026-12-09T03:00:05Z", "last_ok_bytes": 10,
                        "disk_total_bytes": 1000, "disk_free_bytes": 50 });
        let s = from_value(Some(v), at("2026-12-09T04:00:00Z"));
        assert_eq!(
            (s.disk_total_bytes, s.disk_free_bytes, s.disk_low),
            (Some(1000), Some(50), true)
        );
    }

    #[test]
    fn none_when_nothing_reported() {
        assert_eq!(from_value(None, Utc::now()).state, "none");
    }

    #[test]
    fn ok_then_stale_after_36_hours() {
        let v = json!({
            "ok": true, "at": "2026-12-08T03:00:05Z", "file": "sovrel-x.dump", "bytes": 10,
            "reason": "", "keep_days": 14, "hour_utc": 3,
            "last_ok_at": "2026-12-08T03:00:05Z", "last_ok_file": "sovrel-x.dump",
            "last_ok_bytes": 10
        });
        let s = from_value(Some(v.clone()), at("2026-12-09T12:00:00Z"));
        assert_eq!(s.state, "ok");
        assert_eq!(s.last_ok_bytes, Some(10));
        assert_eq!(s.reason, None);
        assert_eq!(
            from_value(Some(v), at("2026-12-09T16:00:00Z")).state,
            "stale"
        );
    }

    #[test]
    fn failed_keeps_the_last_good_backup() {
        let v = json!({
            "ok": false, "at": "2026-12-09T03:00:05Z", "file": "", "bytes": 0,
            "reason": "pg_dump failed", "keep_days": 14, "hour_utc": 3,
            "last_ok_at": "2026-12-08T03:00:05Z", "last_ok_file": "sovrel-x.dump",
            "last_ok_bytes": 10
        });
        let s = from_value(Some(v), at("2026-12-09T04:00:00Z"));
        assert_eq!(s.state, "failed");
        assert_eq!(s.reason.as_deref(), Some("pg_dump failed"));
        assert_eq!(s.last_ok_file.as_deref(), Some("sovrel-x.dump"));
    }

    #[test]
    fn failed_with_no_good_backup_ever() {
        let v = json!({ "ok": false, "at": "2026-12-09T03:00:05Z", "reason": "pg_dump failed",
                        "last_ok_at": null });
        let s = from_value(Some(v), at("2026-12-09T04:00:00Z"));
        assert_eq!(s.state, "failed");
        assert_eq!(s.last_ok_at, None);
    }
}
