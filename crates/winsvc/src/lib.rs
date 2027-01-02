// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! Sovrel's Windows services (docs/design/bare-metal.md, slice 12).
//!
//! Two native services, both logging on as `NT AUTHORITY\LocalService` (no password). Each
//! service SID type is unrestricted, so the service manager still puts that service's own
//! `NT SERVICE\<name>` SID on the process token:
//!
//! - **Sovrel**: `sovrel.exe serve --service`.
//! - **SovrelBackup**: `sovrel-backup.exe service`.
//!
//! `LocalService` already has a profile (`C:\Windows\ServiceProfiles\LocalService`), so Windows
//! never copies `C:\Users\Default` for these services. Isolation between the two services, and
//! from other `LocalService` processes, is the per-service SID on `C:\ProgramData\Sovrel`.
//!
//! The service manager passes no settings, so a service reads its own file from
//! `C:\ProgramData\Sovrel` ([`prepare`]), the Windows counterpart of systemd's `EnvironmentFile=`
//! and `LoadCredential=`: `sovrel.env` or `backup.env`, and secrets from its own folder under
//! `credentials\`. Its output goes to daily files in `logs\` (14 days kept), and start, stop and
//! failure also to the Windows Event Log. `sovrel service install` creates the folders with
//! explicit ACLs (inheritance off, since `ProgramData` is readable by every user), grants
//! Users and the two service SIDs read and execute on every file of the release (an
//! inheritable ACE on the folder does not reach files already unpacked), and registers both
//! services to run `current\`; setup (slice 13) calls the same code.
//!
//! The rules that need no Windows (SIDs, the settings file, log names) build everywhere, so their
//! tests run on Linux CI too.

use std::path::{Path, PathBuf};

#[cfg(windows)]
mod sys;
#[cfg(windows)]
pub use sys::{
    Start, State, Stop, account, dress, free_bytes, grant_backup_rx, install, install_external,
    is_admin, layout_problems, log_to, point_junction, prepare, process_alive, registry_value,
    remove, remove_external, report_event, run, set_start, start, state, stop, stop_or_end, uptime,
};

/// The folder the services should run from. Prefer `...\Sovrel\current` when that junction
/// exists, so a later `sovrel update` that repoints it is enough; otherwise the folder of
/// this program.
pub fn programs_dir(exe_dir: &Path) -> PathBuf {
    let name = exe_dir.file_name().and_then(|n| n.to_str()).unwrap_or("");
    if name.eq_ignore_ascii_case("current") {
        return exe_dir.to_path_buf();
    }
    if exe_dir
        .parent()
        .and_then(|p| p.file_name())
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case("releases"))
        && let Some(prefix) = exe_dir.parent().and_then(Path::parent)
    {
        let current = prefix.join("current");
        if current.is_dir() {
            return current;
        }
    }
    exe_dir.to_path_buf()
}

/// The install prefix (`C:\Program Files\Sovrel`) when `bin` is `current` or a versioned
/// release folder; otherwise `bin` itself.
pub fn release_root(bin: &Path) -> PathBuf {
    let name = bin.file_name().and_then(|n| n.to_str()).unwrap_or("");
    if name.eq_ignore_ascii_case("current") {
        return bin.parent().unwrap_or(bin).to_path_buf();
    }
    if bin
        .parent()
        .and_then(|p| p.file_name())
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case("releases"))
    {
        return bin
            .parent()
            .and_then(Path::parent)
            .unwrap_or(bin)
            .to_path_buf();
    }
    bin.to_path_buf()
}

/// The same rights as a directory SDDL, without inheritance flags, for a file inside it.
pub fn file_sddl(dir_sddl: &str) -> String {
    dir_sddl.replace("OICI", "")
}

/// One daily log file: Administrators and SYSTEM full, and the service that writes it modify.
/// A log no service writes (automatic updates') is for Administrators and SYSTEM only.
pub fn log_file_sddl(key: &str) -> String {
    let base = "D:P(A;;FA;;;SY)(A;;FA;;;BA)";
    match SERVICES.iter().find(|s| s.key == key) {
        Some(s) => format!("{base}(A;;{MODIFY};;;{})", service_sid(s.name)),
        None => base.to_string(),
    }
}

/// One of Sovrel's services.
#[derive(Debug)]
pub struct Service {
    /// The service name, and so its SID `NT SERVICE\<name>` and its Event Log source.
    pub name: &'static str,
    pub display: &'static str,
    pub description: &'static str,
    /// The program in the release folder, and the arguments the service manager starts it with.
    pub exe: &'static str,
    pub args: &'static [&'static str],
    /// Its settings file in the data folder.
    pub env_file: &'static str,
    /// Its folder under `credentials\`, and the stem of its log files.
    pub key: &'static str,
    /// Settings it gets unless its file sets them: a path under the data folder.
    pub defaults: &'static [(&'static str, &'static str)],
}

pub const APP: Service = Service {
    name: "Sovrel",
    display: "Sovrel",
    description: "Sovrel, the EVE Online alliance and corporation tools (docs: Windows).",
    exe: "sovrel.exe",
    args: &["serve", "--service"],
    env_file: "sovrel.env",
    key: "sovrel",
    defaults: &[],
};

pub const BACKUP: Service = Service {
    name: "SovrelBackup",
    display: "Sovrel backup",
    description: "Sovrel's daily encrypted database backup, at BACKUP_HOUR (UTC).",
    exe: "sovrel-backup.exe",
    args: &["service"],
    env_file: "backup.env",
    key: "backup",
    defaults: &[
        ("SOVREL_BACKUP_DIR", "backups"),
        ("SOVREL_BACKUP_STATE", "backup-state"),
    ],
};

pub const SERVICES: [&Service; 2] = [&APP, &BACKUP];

/// A vendor's program that setup runs as a service of its own beside Sovrel's two. It logs on
/// as LocalService with its own service SID too.
#[derive(Debug)]
pub struct External {
    pub name: &'static str,
    pub display: &'static str,
    pub description: &'static str,
}

pub const CADDY: External = External {
    name: "SovrelCaddy",
    display: "Sovrel web server (Caddy)",
    description: "Caddy: HTTPS for Sovrel with its own certificate, on ports 80 and 443.",
};

pub const TUNNEL: External = External {
    name: "SovrelTunnel",
    display: "Sovrel tunnel (cloudflared)",
    description: "The Cloudflare Tunnel connector for Sovrel.",
};

pub const EXTERNALS: [&External; 2] = [&CADDY, &TUNNEL];

/// Days of daily log files kept.
pub const LOG_DAYS: i64 = 14;

/// `C:\ProgramData\Sovrel`, from `%ProgramData%`.
pub fn data_root() -> PathBuf {
    let base = std::env::var_os("ProgramData")
        .filter(|v| !v.is_empty())
        .map_or_else(|| PathBuf::from(r"C:\ProgramData"), PathBuf::from);
    base.join("Sovrel")
}

/// The SID of `NT SERVICE\<name>`: `S-1-5-80-` and the SHA-1 of the upper-case name in UTF-16LE
/// as five little-endian numbers. It exists from the service's creation, so ACLs can name it
/// without asking Windows.
pub fn service_sid(name: &str) -> String {
    use sha1::{Digest, Sha1};
    let utf16: Vec<u8> = name
        .to_uppercase()
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    let hash = Sha1::digest(&utf16);
    let parts: Vec<String> = hash
        .as_chunks::<4>()
        .0
        .iter()
        .map(|c| u32::from_le_bytes(*c).to_string())
        .collect();
    format!("S-1-5-80-{}", parts.join("-"))
}

/// One folder or file under the data folder and who may use it, as SDDL. Every entry is
/// protected (`P`: nothing inherited from `ProgramData`), and gives SYSTEM and Administrators
/// full control. `OICI`: inherited by what's created inside.
#[derive(Debug, PartialEq, Eq)]
pub struct Entry {
    /// Relative to the data folder; "" is the folder itself.
    pub path: &'static str,
    pub dir: bool,
    pub sddl: String,
}

/// Read and execute.
const READ: &str = "FR";
/// Read, write, delete; no change of permissions or owner.
const MODIFY: &str = "0x1301bf";

/// The data folder's layout and ACLs, in creation order (parents first).
pub fn layout() -> Vec<Entry> {
    let app = service_sid(APP.name);
    let backup = service_sid(BACKUP.name);
    let caddy = service_sid(CADDY.name);
    let tunnel = service_sid(TUNNEL.name);
    let dir = |path, extra: &[(&str, &str)]| Entry {
        path,
        dir: true,
        sddl: sddl("OICI", extra),
    };
    let file = |path, extra: &[(&str, &str)]| Entry {
        path,
        dir: false,
        sddl: sddl("", extra),
    };
    vec![
        // Services may list and traverse the data folder; children keep their own protected ACLs.
        Entry {
            path: "",
            dir: true,
            sddl: format!(
                "D:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;;{READ};;;{app})(A;;{READ};;;{backup})"
            ),
        },
        file(APP.env_file, &[(READ, &app)]),
        file(BACKUP.env_file, &[(READ, &backup)]),
        dir("credentials", &[]),
        dir(r"credentials\sovrel", &[(READ, &app)]),
        dir(r"credentials\backup", &[(READ, &backup)]),
        dir(r"credentials\tunnel", &[(READ, &tunnel)]),
        // The password of the PostgreSQL superuser setup made. No service reads it.
        dir(r"credentials\postgres", &[]),
        // Caddy reads its configuration and writes only its certificates and log.
        dir("caddy", &[(READ, &caddy)]),
        dir(r"caddy\data", &[(MODIFY, &caddy)]),
        // cloudflared's log.
        dir("tunnel", &[(MODIFY, &tunnel)]),
        // Setup runs installers from here as Administrator, so nobody else may write to it.
        dir("downloads", &[]),
        dir("backups", &[(MODIFY, &backup)]),
        dir("backup-state", &[(MODIFY, &backup)]),
        dir("state", &[]),
        // Both services may list the folder and create their own files. Rights on a log file
        // itself are set per file ([`log_file_sddl`]), so one service cannot rewrite the other's.
        Entry {
            path: "logs",
            dir: true,
            sddl: format!(
                "D:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;;FRFWFX;;;{app})(A;;FRFWFX;;;{backup})"
            ),
        },
    ]
}

fn sddl(inherit: &str, extra: &[(&str, &str)]) -> String {
    let mut s = format!("D:P(A;{inherit};FA;;;SY)(A;{inherit};FA;;;BA)");
    for (rights, sid) in extra {
        s.push_str(&format!("(A;{inherit};{rights};;;{sid})"));
    }
    s
}

/// A settings file: `KEY=value` lines, `#` comments and blank lines skipped, one pair of
/// matching quotes around a value removed. The same format `sovrel setup` writes on Linux.
pub fn parse_env(text: &str) -> Result<Vec<(String, String)>, String> {
    let mut out = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let line = line.trim().trim_start_matches('\u{feff}');
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            return Err(format!("line {}: expected KEY=value", n + 1));
        };
        let key = key.trim();
        if key.is_empty() || !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            return Err(format!("line {}: {key:?} isn't a setting name", n + 1));
        }
        let value = value.trim();
        let value = ['"', '\'']
            .iter()
            .find_map(|q| value.strip_prefix(*q).and_then(|v| v.strip_suffix(*q)))
            .unwrap_or(value);
        out.push((key.to_string(), value.to_string()));
    }
    Ok(out)
}

/// The log file for a day: `sovrel-2026-12-21.log`.
pub fn log_name(key: &str, day: chrono::NaiveDate) -> String {
    format!("{key}-{}.log", day.format("%Y-%m-%d"))
}

/// The log files of `key` older than [`LOG_DAYS`] on `today`, among `names`.
pub fn stale_logs<'a>(names: &'a [String], key: &str, today: chrono::NaiveDate) -> Vec<&'a str> {
    let oldest = today - chrono::Duration::days(LOG_DAYS - 1);
    names
        .iter()
        .filter_map(|n| {
            let day = n
                .strip_prefix(key)?
                .strip_prefix('-')?
                .strip_suffix(".log")?;
            let day = chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d").ok()?;
            (day < oldest).then_some(n.as_str())
        })
        .collect()
}

/// Whether the settings file itself set `PGPASSWORD`. A Windows service inherits the machine
/// environment, and libpq uses `PGPASSWORD` without opening `PGPASSFILE`. GitHub's Windows
/// runners set machine-wide `PGPASSWORD=root`, which is the wrong password for `sovrel_owner`.
/// Keep `PGPASSWORD` only when `backup.env` (or `sovrel.env`) set it.
pub fn settings_set_pgpassword<'a, I>(keys: I) -> bool
where
    I: IntoIterator<Item = &'a str>,
{
    keys.into_iter()
        .any(|k| k.eq_ignore_ascii_case("PGPASSWORD"))
}

/// `PATH` for a service: `SOVREL_PATH`'s folders (PostgreSQL's tools, say), then the program's
/// own folder (`age.exe` sits beside it), then what the service manager gave.
pub fn service_path(extra: Option<&str>, own: &Path, path: Option<&str>) -> String {
    let mut parts: Vec<String> = Vec::new();
    for p in extra.into_iter().flat_map(|e| e.split(';')) {
        if !p.trim().is_empty() {
            parts.push(p.trim().to_string());
        }
    }
    parts.push(own.display().to_string());
    if let Some(p) = path.filter(|p| !p.is_empty()) {
        parts.push(p.to_string());
    }
    parts.join(";")
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    #[test]
    fn service_sids_match_windows() {
        // Windows' own service accounts, as `sc.exe showsid` prints them.
        assert_eq!(
            service_sid("TrustedInstaller"),
            "S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464"
        );
        // Case doesn't matter to Windows.
        assert_eq!(
            service_sid("trustedinstaller"),
            service_sid("TrustedInstaller")
        );
        assert_ne!(service_sid(APP.name), service_sid(BACKUP.name));
    }

    #[test]
    fn layout_keeps_each_secret_to_its_service() {
        let app = service_sid(APP.name);
        let backup = service_sid(BACKUP.name);
        let l = layout();
        let get = |p: &str| l.iter().find(|e| e.path == p).unwrap();
        for e in &l {
            assert!(e.sddl.starts_with("D:P(A;"), "{} inherits", e.path);
            for sid in ["WD", "AU", "BU", "S-1-1-0", "S-1-5-11", "S-1-5-32-545"] {
                assert!(
                    !e.sddl.contains(&format!(";;;{sid})")),
                    "{} lets {sid} in",
                    e.path
                );
            }
        }
        assert!(get(r"credentials\sovrel").sddl.contains(&app));
        assert!(!get(r"credentials\sovrel").sddl.contains(&backup));
        assert!(get(r"credentials\backup").sddl.contains(&backup));
        assert!(!get(r"credentials\backup").sddl.contains(&app));
        assert!(!get("backups").sddl.contains(&app));
        let (caddy, tunnel) = (service_sid(CADDY.name), service_sid(TUNNEL.name));
        for e in &l {
            // The edges reach their own folders only.
            assert_eq!(e.sddl.contains(&caddy), e.path.starts_with("caddy"));
            assert_eq!(
                e.sddl.contains(&tunnel),
                matches!(e.path, "tunnel" | r"credentials\tunnel")
            );
        }
        assert!(!get("caddy").sddl.contains(MODIFY));
        for admin_only in ["downloads", "state", r"credentials\postgres"] {
            assert!(!get(admin_only).sddl.contains("S-1-5-80"));
        }
        assert!(get("").sddl.contains(&app) && get("").sddl.contains(&backup));
        assert!(
            !get("").sddl.contains("OICI;FR;;;")
                && !get("").sddl.contains(&format!("OICI;{READ};;;"))
        );
        assert!(!get("credentials").sddl.contains("S-1-5-80"));
        assert!(get("logs").sddl.contains("FRFWFX") && !get("logs").sddl.contains(MODIFY));
        assert!(
            log_file_sddl("sovrel").contains(&app) && !log_file_sddl("sovrel").contains(&backup)
        );
        assert!(
            log_file_sddl("backup").contains(&backup) && !log_file_sddl("backup").contains(&app)
        );
        assert!(!log_file_sddl("update").contains("S-1-5-80"));
        assert_eq!(
            file_sddl(&get("backups").sddl),
            get("backups").sddl.replace("OICI", "")
        );
        assert!(get(APP.env_file).sddl.contains(&app) && !get(APP.env_file).dir);
        // Parents before children.
        let pos = |p: &str| l.iter().position(|e| e.path == p).unwrap();
        assert!(pos("credentials") < pos(r"credentials\sovrel"));
        assert_eq!(pos(""), 0);
    }

    #[test]
    fn settings_files() {
        let text = "\u{feff}# comment\n\nPUBLIC_URL=https://example.test\nA = \"quoted value\"\nB='x'\nC=\nD=a=b\n";
        let got = parse_env(text).unwrap();
        assert_eq!(
            got,
            vec![
                ("PUBLIC_URL".into(), "https://example.test".into()),
                ("A".into(), "quoted value".into()),
                ("B".into(), "x".into()),
                ("C".into(), String::new()),
                ("D".into(), "a=b".into()),
            ]
        );
        assert!(parse_env("no equals sign").unwrap_err().contains("line 1"));
        assert!(parse_env("OK=1\nBAD KEY=2").unwrap_err().contains("line 2"));
        // A lone quote is kept as it is.
        assert_eq!(parse_env("E=\"x").unwrap()[0].1, "\"x");
    }

    #[test]
    fn log_files_roll_daily_and_expire() {
        let day = NaiveDate::from_ymd_opt(2026, 12, 21).unwrap();
        assert_eq!(log_name("sovrel", day), "sovrel-2026-12-21.log");
        let names: Vec<String> = [
            "sovrel-2026-12-21.log",
            "sovrel-2026-12-08.log",
            "sovrel-2026-12-07.log",
            "sovrel-2025-01-01.log",
            "backup-2025-01-01.log",
            "sovrel-notes.log",
            "sovrelx-2025-01-01.log",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        assert_eq!(
            stale_logs(&names, "sovrel", day),
            vec!["sovrel-2026-12-07.log", "sovrel-2025-01-01.log"]
        );
    }

    #[test]
    fn settings_pgpassword_is_opt_in() {
        assert!(!settings_set_pgpassword(["PGHOST", "PGPASSFILE", "PGUSER"]));
        assert!(settings_set_pgpassword(["PGPASSFILE", "PGPASSWORD"]));
        assert!(settings_set_pgpassword(["pgpassword"]));
    }

    #[test]
    fn service_path_order() {
        let own = Path::new(r"C:\Program Files\Sovrel\releases\v0.7.0");
        assert_eq!(
            service_path(Some(r"C:\pg\bin; ;D:\x"), own, Some(r"C:\Windows\system32")),
            r"C:\pg\bin;D:\x;C:\Program Files\Sovrel\releases\v0.7.0;C:\Windows\system32"
        );
        assert_eq!(
            service_path(None, own, None),
            r"C:\Program Files\Sovrel\releases\v0.7.0"
        );
    }

    #[test]
    fn programs_dir_prefers_the_current_junction() {
        let tmp = std::env::temp_dir().join(format!(
            "sovrel-winsvc-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let release = tmp.join("releases").join("v0.7.0");
        std::fs::create_dir_all(&release).unwrap();
        assert_eq!(programs_dir(&release), release);
        let current = tmp.join("current");
        std::fs::create_dir(&current).unwrap();
        assert_eq!(programs_dir(&release), current);
        assert_eq!(programs_dir(&current), current);
        assert_eq!(release_root(&current), tmp);
        assert_eq!(release_root(&release), tmp);
        let other = tmp.join("elsewhere");
        std::fs::create_dir(&other).unwrap();
        assert_eq!(programs_dir(&other), other);
        assert_eq!(release_root(&other), other);
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
