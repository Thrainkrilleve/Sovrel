// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! Update rules shared by the installer image (Docker) and `sovrel update` (bare metal): the
//! automatic-update policy and window, and the record of the last update, which the IT page
//! reads from `system_config` 'update.last' the same way for both kinds of install.

use serde::{Deserialize, Serialize};

/// Which releases an install may move to by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Policy {
    Off,
    Patch,
    All,
}

impl Policy {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim() {
            "off" | "" => Some(Policy::Off),
            "patch" => Some(Policy::Patch),
            "all" => Some(Policy::All),
            _ => None,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Policy::Off => "off",
            Policy::Patch => "patch",
            Policy::All => "all",
        }
    }
    /// Whether this policy lets an install on `current` move to `target` by itself. Never to an
    /// older one: the newest release is older than a test release (v0.7.0-rc.1).
    pub fn allows(self, current: &semver::Version, target: &semver::Version) -> bool {
        if target <= current {
            return false;
        }
        match self {
            Policy::Off => false,
            Policy::Patch => current.major == target.major && current.minor == target.minor,
            Policy::All => true,
        }
    }
}

/// `HH:MM-HH:MM` as minutes after midnight, UTC. The end may be before the start, for a window
/// across midnight.
pub fn parse_window(s: &str) -> Option<(u32, u32)> {
    let (a, b) = s.trim().split_once('-')?;
    let m = |t: &str| {
        let (h, m) = t.trim().split_once(':')?;
        let (h, m): (u32, u32) = (h.parse().ok()?, m.parse().ok()?);
        (h < 24 && m < 60 && t.trim().len() == 5).then_some(h * 60 + m)
    };
    let (a, b) = (m(a)?, m(b)?);
    (a != b).then_some((a, b))
}

pub fn in_window(window: (u32, u32), minute: u32) -> bool {
    let (a, b) = window;
    if a < b {
        (a..b).contains(&minute)
    } else {
        minute >= a || minute < b
    }
}

fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Minutes after midnight, UTC, now.
pub fn minute_now_utc() -> u32 {
    (now_secs().rem_euclid(86_400) / 60) as u32
}

/// What the last update did.
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(default)]
pub struct LastUpdate {
    pub from: String,
    pub to: String,
    /// UTC, `2026-12-20T03:12:09Z`.
    pub at: String,
    /// `updated`, `rolled back` (failed and put back in the same run), `undone` (a rollback
    /// afterwards), or [`STARTED`].
    pub result: String,
    /// `hand` or `auto`.
    pub by: String,
    /// The services whose image changed (Docker), or the units restarted (bare metal).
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

/// Written just before an update changes anything, and replaced when it ends. Finding it later
/// means the run was cut off, by a reboot or a closed terminal.
pub const STARTED: &str = "started";

/// The update failed and was put back in the same run.
pub const ROLLED_BACK: &str = "rolled back";

/// Added to the Discord message when an automatic update fails.
pub const NOT_AGAIN: &str =
    "Automatic updates skip this release from now on. To try it again, run the update by hand.";

/// Reads the IT page's switch: `true` when someone turned automatic updates off there. Setting a
/// policy on the server turns them on again.
pub const SWITCH_SQL: &str = "SELECT coalesce((SELECT value->>'paused' FROM system_config WHERE key = 'update.last'), 'false')";

pub const SWITCHED_OFF: &str = "Automatic updates are turned off on Sovrel's IT page.";

/// Whether the switch is off, from what [`SWITCH_SQL`] answered. No clear answer is an error, so
/// nothing is installed when it can't be known.
pub fn switched_off(answer: Result<String, String>) -> Result<bool, String> {
    let why = match answer.as_ref().map(|a| a.trim()) {
        Ok("true") => return Ok(true),
        Ok("false") => return Ok(false),
        Ok(other) => format!("unexpected answer {other:?}"),
        Err(e) => e.clone(),
    };
    Err(format!(
        "can't tell whether automatic updates are turned off on the IT page, so nothing was updated: {why}"
    ))
}

impl LastUpdate {
    /// It started and never finished. An automatic update finishes it even with the switch off:
    /// it was allowed when it started, and the database may be down until it ends.
    pub fn unfinished(&self) -> bool {
        self.result == STARTED && self.undone_at.is_none()
    }

    /// The update was cut off after it switched to the new release, `current`.
    pub fn cut_off(&self, current: &str) -> bool {
        self.result == STARTED && self.undone_at.is_none() && self.to == current
    }

    /// The record looks the same while the update still runs. An automatic update keeps away
    /// for an hour, longer than any update takes.
    pub fn may_be_running(&self) -> bool {
        self.result == STARTED && hours_since(&self.at).is_some_and(|h| h < 1)
    }

    /// Why an automatic update leaves `target` alone, when it was tried here before. The check
    /// runs every hour and each try stops Sovrel for a while, so a release that failed, or that
    /// someone rolled back, waits for a person or for a newer release.
    pub fn already_tried(&self, target: &str) -> Option<&'static str> {
        if self.to != target {
            None
        } else if self.undone_at.is_some() {
            Some("it was rolled back by hand")
        } else if self.result == ROLLED_BACK {
            Some("it failed here and was rolled back")
        } else {
            None
        }
    }

    /// The update changed the database, so undoing it means restoring the backup.
    pub fn ran_migrations(&self) -> bool {
        self.migrations_before != self.migrations_after
    }
}

/// UTC now, `YYYY-MM-DDTHH:MM:SSZ`.
pub fn now_utc() -> String {
    format_utc(now_secs())
}

/// Seconds since 1970 as `YYYY-MM-DDTHH:MM:SSZ`.
pub fn format_utc(secs: i64) -> String {
    let days = secs.div_euclid(86_400);
    let s = secs.rem_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        s / 3600,
        s % 3600 / 60,
        s % 60
    )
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

/// Hours between `at` (`YYYY-MM-DDTHH:MM:SSZ`) and now.
pub fn hours_since(at: &str) -> Option<i64> {
    Some((now_secs() - parse_utc(at)?) / 3600)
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

/// The date `days` after 1970-01-01.
pub fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (
        if m <= 2 {
            yoe + era * 400 + 1
        } else {
            yoe + era * 400
        },
        m,
        d,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_switch_fails_closed() {
        assert_eq!(switched_off(Ok("true\n".into())), Ok(true));
        assert_eq!(switched_off(Ok("false\r\n".into())), Ok(false));
        for odd in ["", "off", "true false"] {
            assert!(switched_off(Ok(odd.into())).is_err(), "{odd:?}");
        }
        let e = switched_off(Err("no connection".into())).unwrap_err();
        assert!(e.contains("nothing was updated") && e.contains("no connection"));
    }

    #[test]
    fn only_a_cut_off_update_is_unfinished() {
        let mut l = LastUpdate {
            result: STARTED.into(),
            ..Default::default()
        };
        assert!(l.unfinished());
        l.undone_at = Some("2027-01-01T00:00:00Z".into());
        assert!(!l.unfinished());
        l.undone_at = None;
        l.result = "updated".into();
        assert!(!l.unfinished());
    }

    fn v(s: &str) -> semver::Version {
        semver::Version::parse(s).unwrap()
    }

    #[test]
    fn policies() {
        assert!(Policy::Patch.allows(&v("0.6.8"), &v("0.6.9")));
        assert!(!Policy::Patch.allows(&v("0.6.8"), &v("0.7.0")));
        assert!(!Policy::Patch.allows(&v("0.6.8"), &v("1.6.9")));
        assert!(Policy::All.allows(&v("0.6.8"), &v("1.0.0")));
        assert!(!Policy::Off.allows(&v("0.6.8"), &v("0.6.9")));
        for p in [Policy::Patch, Policy::All] {
            assert!(!p.allows(&v("0.7.0-rc.1"), &v("0.6.8")));
            assert!(!p.allows(&v("0.6.9"), &v("0.6.8")));
            assert!(p.allows(&v("0.7.0-rc.1"), &v("0.7.0")));
        }
        assert_eq!(Policy::parse("patch"), Some(Policy::Patch));
        assert_eq!(Policy::parse(""), Some(Policy::Off));
        assert_eq!(Policy::parse("weekly"), None);
    }

    #[test]
    fn windows() {
        assert_eq!(parse_window("03:00-05:00"), Some((180, 300)));
        assert_eq!(parse_window("23:30-01:00"), Some((1410, 60)));
        assert_eq!(parse_window("3:00-05:00"), None);
        assert_eq!(parse_window("03:00-03:00"), None);
        assert_eq!(parse_window("25:00-05:00"), None);
        assert_eq!(parse_window("03:00"), None);
        assert!(in_window((180, 300), 200));
        assert!(!in_window((180, 300), 300));
        assert!(in_window((1410, 60), 1430));
        assert!(in_window((1410, 60), 30));
        assert!(!in_window((1410, 60), 600));
    }

    #[test]
    fn utc_round_trip() {
        for at in [
            "1970-01-01T00:00:00Z",
            "2000-02-29T12:34:56Z",
            "2026-12-20T03:12:09Z",
            "2100-03-01T23:59:59Z",
        ] {
            assert_eq!(format_utc(parse_utc(at).unwrap()), at);
        }
        assert_eq!(parse_utc("2026-12-20 03:12:09"), None);
        assert_eq!(now_utc().len(), 20);
    }

    #[test]
    fn record_shape() {
        let r = LastUpdate {
            migrations_before: "60|60".into(),
            migrations_after: "61|61".into(),
            ..Default::default()
        };
        assert!(r.ran_migrations());
        assert!(!r.cut_off(""));
        let s = LastUpdate {
            from: "v0.6.9".into(),
            to: "v0.7.0".into(),
            result: STARTED.into(),
            ..Default::default()
        };
        assert!(s.cut_off("v0.7.0"));
        let running = LastUpdate {
            at: now_utc(),
            ..s.clone()
        };
        assert!(running.may_be_running());
        let old = LastUpdate {
            at: "2026-12-20T00:35:24Z".into(),
            ..s.clone()
        };
        assert!(!old.may_be_running());
        // Killed before the switch: the next update starts over.
        assert!(!s.cut_off("v0.6.9"));
        // Tried before: failed, or rolled back by hand. Only that release is skipped.
        let failed = LastUpdate {
            result: ROLLED_BACK.into(),
            ..s.clone()
        };
        assert!(failed.already_tried("v0.7.0").is_some());
        assert!(failed.already_tried("v0.7.1").is_none());
        let undone = LastUpdate {
            result: "undone".into(),
            undone_at: Some(now_utc()),
            ..s.clone()
        };
        assert!(undone.already_tried("v0.7.0").is_some());
        assert!(undone.already_tried("v0.7.1").is_none());
        assert!(s.already_tried("v0.7.0").is_none());
        let back: LastUpdate = serde_json::from_str(&serde_json::to_string(&r).unwrap()).unwrap();
        assert_eq!(back, r);
        let old: LastUpdate = serde_json::from_str(r#"{"from":"v0.6.8","to":"v0.6.9"}"#).unwrap();
        assert!(!old.ran_migrations());
    }
}
