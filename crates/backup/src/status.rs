// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! The result of each run, in `system_config` (`backup.status`), for the IT page. Written with
//! `psql` (the connection comes from the PG* variables), with every value passed as a psql
//! variable, never put into the SQL text.

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use crate::plan::one_line;

/// What one run did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    pub ok: bool,
    pub file: String,
    pub bytes: u64,
    pub reason: String,
    pub encrypted: bool,
    /// ok, failed, off or skipped.
    pub offsite: &'static str,
    pub offsite_reason: String,
}

const SQL: &str = r#"INSERT INTO system_config (key, value, updated_at)
VALUES ('backup.status', jsonb_build_object(
        'ok', :'ok' = 'ok',
        'at', to_char(NOW() AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS"Z"'),
        'file', :'file',
        'bytes', (:'bytes')::bigint,
        'reason', :'reason',
        'keep_days', (:'keep')::int,
        'hour_utc', (:'hour')::int,
        'disk_total_bytes', NULLIF(:'total_kb', '')::bigint * 1024,
        'disk_free_bytes', NULLIF(:'free_kb', '')::bigint * 1024,
        'encrypted', :'encrypted' = '1',
        'offsite', :'offsite',
        'offsite_reason', :'offsite_reason',
        'last_ok_at', CASE WHEN :'ok' = 'ok'
            THEN to_char(NOW() AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS"Z"') END,
        'last_ok_file', CASE WHEN :'ok' = 'ok' THEN :'file' END,
        'last_ok_bytes', CASE WHEN :'ok' = 'ok' THEN (:'bytes')::bigint END,
        'last_ok_encrypted', CASE WHEN :'ok' = 'ok' THEN (:'encrypted' = '1') END,
        'last_ok_offsite', CASE WHEN :'ok' = 'ok' THEN :'offsite' END),
    NOW())
ON CONFLICT (key) DO UPDATE SET
    value = CASE WHEN EXCLUDED.value->>'ok' = 'true' THEN EXCLUDED.value
        ELSE EXCLUDED.value
            || jsonb_build_object(
                'last_ok_at', system_config.value->'last_ok_at',
                'last_ok_file', system_config.value->'last_ok_file',
                'last_ok_bytes', system_config.value->'last_ok_bytes',
                'last_ok_encrypted', system_config.value->'last_ok_encrypted',
                'last_ok_offsite', system_config.value->'last_ok_offsite') END,
    updated_at = NOW();
"#;

/// The size and free space of the filesystem holding `dir`, in KiB.
pub fn disk_kb(dir: &Path) -> Option<(u64, u64)> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        let c = std::ffi::CString::new(dir.as_os_str().as_bytes()).ok()?;
        let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
        // SAFETY: `c` is a valid C string and `s` a writable statvfs.
        if unsafe { libc::statvfs(c.as_ptr(), &mut s) } != 0 {
            return None;
        }
        let unit = s.f_frsize as u64;
        Some((
            s.f_blocks as u64 * unit / 1024,
            s.f_bavail as u64 * unit / 1024,
        ))
    }
    #[cfg(not(unix))]
    {
        let _ = dir;
        None
    }
}

/// The psql variables for one outcome.
pub fn vars(
    o: &Outcome,
    keep_days: u32,
    hour: u32,
    disk: Option<(u64, u64)>,
) -> Vec<(&'static str, String)> {
    let (total, free) = disk.map_or((String::new(), String::new()), |(t, f)| {
        (t.to_string(), f.to_string())
    });
    vec![
        ("ok", if o.ok { "ok" } else { "failed" }.into()),
        ("file", o.file.clone()),
        ("bytes", o.bytes.to_string()),
        ("reason", one_line(&o.reason)),
        ("keep", keep_days.to_string()),
        ("hour", hour.to_string()),
        ("total_kb", total),
        ("free_kb", free),
        ("encrypted", if o.encrypted { "1" } else { "0" }.into()),
        ("offsite", o.offsite.into()),
        ("offsite_reason", one_line(&o.offsite_reason)),
    ]
}

/// Writes the status row. Returns false when the database couldn't take it.
pub fn record(o: &Outcome, keep_days: u32, hour: u32, dir: &Path) -> bool {
    let mut c = Command::new("psql");
    c.args(["-q", "-X", "-v", "ON_ERROR_STOP=1"]);
    for (k, v) in vars(o, keep_days, hour, disk_kb(dir)) {
        c.arg("-v").arg(format!("{k}={v}"));
    }
    let Ok(mut child) = c
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::inherit())
        .spawn()
    else {
        return false;
    };
    let wrote = child
        .stdin
        .take()
        .is_some_and(|mut s| s.write_all(SQL.as_bytes()).is_ok());
    child.wait().is_ok_and(|s| s.success()) && wrote
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn variables() {
        let o = Outcome {
            ok: false,
            file: String::new(),
            bytes: 0,
            reason: "pg_dump\nfailed".into(),
            encrypted: false,
            offsite: "skipped",
            offsite_reason: String::new(),
        };
        let v = vars(&o, 14, 3, None);
        let get = |k: &str| v.iter().find(|(n, _)| *n == k).unwrap().1.clone();
        assert_eq!(get("ok"), "failed");
        assert_eq!(get("reason"), "pg_dump failed");
        assert_eq!(get("total_kb"), "");
        assert_eq!(get("encrypted"), "0");
        let v = vars(
            &Outcome {
                ok: true,
                encrypted: true,
                ..o
            },
            14,
            3,
            Some((10, 4)),
        );
        assert!(v.contains(&("ok", "ok".into())));
        assert!(v.contains(&("free_kb", "4".into())));
    }
}
