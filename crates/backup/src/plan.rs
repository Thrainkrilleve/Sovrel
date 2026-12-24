// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! The rules, without files or the network: which names are daily backups, which of them
//! retention deletes, whether the service is healthy, and when the next run is.

use chrono::{DateTime, NaiveDateTime, Utc};

use crate::settings::MIN_KEEP;

/// The stamp of a daily backup's name (`sovrel-YYYY-MM-DDTHHMMSSZ.dump` or `.dump.age`).
/// Any other name is not a daily backup, so retention never deletes it.
pub fn daily_stamp(name: &str) -> Option<&str> {
    let rest = name.strip_prefix("sovrel-")?;
    let stamp = rest.get(..18)?;
    let tail = &rest[18..];
    if tail != ".dump" && tail != ".dump.age" {
        return None;
    }
    let ok = stamp.bytes().enumerate().all(|(i, b)| match i {
        4 | 7 => b == b'-',
        10 => b == b'T',
        17 => b == b'Z',
        _ => b.is_ascii_digit(),
    });
    ok.then_some(stamp)
}

pub fn is_daily(name: &str) -> bool {
    daily_stamp(name).is_some()
}

/// When a daily backup was taken, from its name.
pub fn stamp_time(stamp: &str) -> Option<DateTime<Utc>> {
    NaiveDateTime::parse_from_str(stamp, "%Y-%m-%dT%H%M%SZ")
        .ok()
        .map(|t| t.and_utc())
}

/// The name of a daily backup taken at `t`.
pub fn daily_name(t: DateTime<Utc>, encrypted: bool) -> String {
    format!(
        "sovrel-{}.dump{}",
        t.format("%Y-%m-%dT%H%M%SZ"),
        if encrypted { ".age" } else { "" }
    )
}

/// One line, safe for a log, a Discord message and the status row: no line breaks, at most
/// 300 characters.
pub fn one_line(s: &str) -> String {
    s.chars()
        .map(|c| if c == '\r' || c == '\n' { ' ' } else { c })
        .take(300)
        .collect()
}

/// Daily names, newest first. Other names are left out.
fn newest_first<'a>(names: impl IntoIterator<Item = &'a str>) -> Vec<(&'a str, &'a str)> {
    let mut v: Vec<(&str, &str)> = names
        .into_iter()
        .filter_map(|n| daily_stamp(n).map(|s| (s, n)))
        .collect();
    v.sort_by(|a, b| b.cmp(a));
    v
}

/// Local retention: daily backups whose file is older than `keep_days`, except the newest
/// three. `files` are names with their age in seconds.
pub fn local_prune(files: &[(String, u64)], keep_days: u32) -> Vec<String> {
    let limit = u64::from(keep_days) * 86_400;
    newest_first(files.iter().map(|(n, _)| n.as_str()))
        .into_iter()
        .skip(MIN_KEEP)
        .filter(|(_, n)| files.iter().any(|(f, age)| f == n && *age > limit))
        .map(|(_, n)| n.to_string())
        .collect()
}

/// Remote retention: past `keep_count`, or older than `keep_days` by the name's stamp (0 turns
/// the day limit off). The newest three always stay.
pub fn remote_prune(
    names: &[String],
    now: DateTime<Utc>,
    keep_days: u32,
    keep_count: Option<usize>,
) -> Vec<String> {
    newest_first(names.iter().map(String::as_str))
        .into_iter()
        .enumerate()
        .filter(|(i, (stamp, _))| {
            let n = i + 1;
            if n <= MIN_KEEP {
                return false;
            }
            let over_count = keep_count.is_some_and(|c| n > c);
            let too_old = keep_days > 0
                && stamp_time(stamp)
                    .is_some_and(|t| (now - t).num_seconds() > i64::from(keep_days) * 86_400);
            over_count || too_old
        })
        .map(|(_, (_, n))| n.to_string())
        .collect()
}

/// The healthcheck. `mark` is what the last run left (ok, failed or refuse); `daily_ages` are
/// the ages in seconds of the daily backups in the folder.
pub fn health(mark: Option<&str>, daily_ages: &[u64]) -> Result<(), String> {
    match mark.map(str::trim) {
        Some("refuse") => {
            return Err("backup encryption is not set up (BACKUP_AGE_RECIPIENT)".into());
        }
        Some("failed") => return Err("the last backup failed: docker compose logs backup".into()),
        _ => {}
    }
    if daily_ages.is_empty() || daily_ages.iter().any(|a| *a < 36 * 3600) {
        Ok(())
    } else {
        Err("no backup in the last 36 hours".into())
    }
}

/// Seconds until the next `hour`:00 UTC; a whole day when that is now.
pub fn until_next(now_secs: u64, hour: u32) -> u64 {
    let day = 86_400;
    let wait = (u64::from(hour) * 3600 + day - now_secs % day) % day;
    if wait == 0 { day } else { wait }
}

/// Seconds until the next try after this many failures in a row. The first is tried again soon:
/// on a new install the first backup can meet the database while its tables are being made.
pub fn retry_after(failures: u32) -> u64 {
    if failures <= 1 { 30 } else { 3600 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(
            daily_stamp("sovrel-2026-12-13T030000Z.dump.age"),
            Some("2026-12-13T030000Z")
        );
        assert!(is_daily("sovrel-2026-12-13T030000Z.dump"));
        for n in [
            "sovrel-kept-copy.dump",
            "sovrel-2026-12-13T030000Z.dump.age.aside",
            "sovrel-2026-12-13T0300Z.dump",
            "x/sovrel-2026-12-13T030000Z.dump",
            "sovrel-2026-12-13 030000Z.dump",
            "sovrel-",
        ] {
            assert!(!is_daily(n), "{n}");
        }
        let t = stamp_time("2026-12-13T030000Z").unwrap();
        assert_eq!(daily_name(t, true), "sovrel-2026-12-13T030000Z.dump.age");
        assert_eq!(one_line("a\r\nb"), "a  b");
        assert_eq!(one_line(&"x".repeat(400)).len(), 300);
    }

    #[test]
    fn local_retention() {
        let day = 86_400;
        let files: Vec<(String, u64)> = vec![
            ("sovrel-2000-01-01T000000Z.dump.age".into(), 9000 * day),
            ("sovrel-kept-copy.dump".into(), 9000 * day),
            ("sovrel-2026-12-01T000000Z.dump.age".into(), 30 * day),
            ("sovrel-2026-12-02T000000Z.dump.age".into(), 30 * day),
            ("sovrel-2026-12-03T000000Z.dump.age".into(), 0),
        ];
        // The newest three stay even when old; the fourth goes.
        assert_eq!(
            local_prune(&files, 14),
            ["sovrel-2000-01-01T000000Z.dump.age"]
        );
        assert!(local_prune(&files, 10_000).is_empty());
    }

    #[test]
    fn remote_retention() {
        let now = stamp_time("2026-12-20T000000Z").unwrap();
        let names: Vec<String> = [
            "sovrel-2000-01-01T000000Z.dump.age",
            "sovrel-2000-01-02T000000Z.dump.age",
            "sovrel-2000-01-03T000000Z.dump.age",
            "sovrel-kept-copy.dump.age",
            "sovrel-2026-12-19T000000Z.dump.age",
        ]
        .map(String::from)
        .to_vec();
        assert_eq!(
            remote_prune(&names, now, 14, None),
            ["sovrel-2000-01-01T000000Z.dump.age"]
        );
        assert!(remote_prune(&names, now, 0, None).is_empty());
        assert_eq!(remote_prune(&names, now, 0, Some(3)).len(), 1);
    }

    #[test]
    fn healthcheck() {
        assert!(health(None, &[]).is_ok());
        assert!(health(Some("ok\n"), &[10]).is_ok());
        assert!(
            health(Some("refuse"), &[])
                .unwrap_err()
                .contains("not set up")
        );
        assert!(health(Some("failed"), &[]).unwrap_err().contains("failed"));
        assert!(
            health(Some("ok"), &[40 * 3600])
                .unwrap_err()
                .contains("36 hours")
        );
        assert!(health(Some("ok"), &[40 * 3600, 3600]).is_ok());
    }

    #[test]
    fn schedule() {
        assert_eq!(until_next(0, 3), 3 * 3600);
        assert_eq!(until_next(3 * 3600, 3), 86_400);
        assert_eq!(until_next(4 * 3600, 3), 23 * 3600);
        assert_eq!(retry_after(1), 30);
        assert_eq!(retry_after(2), 3600);
        assert_eq!(retry_after(9), 3600);
    }
}
