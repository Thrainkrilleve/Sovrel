// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! `sovrel doctor` on a bare-metal host: the release, the settings and their permissions, the
//! services, health, the edge's socket, backups, the clock and the disk. Each check is one line;
//! any failure makes the exit code 1. Slice 9 adds the update and rollback records.

use std::process::Command;
use std::time::SystemTime;

use sovrel_setup::Https;

use super::render as r;
use super::sys;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Ok,
    Warn,
    Fail,
}

pub type Check = (Level, String);

pub fn line(c: &Check) -> String {
    let tag = match c.0 {
        Level::Ok => "ok  ",
        Level::Warn => "warn",
        Level::Fail => "FAIL",
    };
    format!("{tag}  {}", c.1)
}

fn ok(v: &mut Vec<Check>, s: impl Into<String>) {
    v.push((Level::Ok, s.into()));
}
fn warn(v: &mut Vec<Check>, s: impl Into<String>) {
    v.push((Level::Warn, s.into()));
}
fn fail(v: &mut Vec<Check>, s: impl Into<String>) {
    v.push((Level::Fail, s.into()));
}

/// A path's mode, owner and group must be exactly these.
fn owned(v: &mut Vec<Check>, path: &str, mode: u32, owner: &str, group: &str) {
    match sys::stat(path) {
        None => fail(v, format!("{path} is missing")),
        Some((m, o, g)) if m == mode && o == owner && g == group => {
            ok(v, format!("{path}: {owner}:{group}, {mode:o}"))
        }
        Some((m, o, g)) => fail(
            v,
            format!(
                "{path} is {o}:{g}, {m:o}; it should be {owner}:{group}, {mode:o} (sovrel setup puts it right)"
            ),
        ),
    }
}

pub fn checks() -> Vec<Check> {
    let mut v = Vec::new();
    if !sys::is_root() {
        fail(&mut v, "run it as root: sudo sovrel doctor");
        return v;
    }

    // The release.
    match std::fs::read_link(format!("{}/current", r::PREFIX)) {
        Ok(t) => ok(
            &mut v,
            format!(
                "release: {} (sovrel {})",
                t.display(),
                env!("CARGO_PKG_VERSION")
            ),
        ),
        Err(_) => fail(&mut v, format!("{}/current is missing", r::PREFIX)),
    }
    let glibc = sys::run(Command::new("getconf").arg("GNU_LIBC_VERSION")).unwrap_or_default();
    let rel = sys::os_release();
    let name = sys::os_value(&rel, "PRETTY_NAME");
    let tested = matches!(
        (
            sys::os_value(&rel, "ID").as_str(),
            sys::os_value(&rel, "VERSION_ID").as_str()
        ),
        ("debian", "12") | ("debian", "13") | ("ubuntu", "24.04") | ("ubuntu", "26.04")
    );
    if tested {
        ok(&mut v, format!("host: {name}, {}", glibc.trim()));
    } else {
        warn(
            &mut v,
            format!(
                "host: {name}, {} — works, but isn't a tested release",
                glibc.trim()
            ),
        );
    }

    // Settings and secrets.
    let Ok(env) = std::fs::read_to_string(r::ENV_FILE) else {
        fail(
            &mut v,
            format!("{} is missing: run sovrel setup", r::ENV_FILE),
        );
        return v;
    };
    owned(&mut v, r::ENV_FILE, 0o640, "root", r::USER);
    owned(&mut v, r::BACKUP_ENV, 0o640, "root", r::BACKUP_USER);
    owned(&mut v, r::CREDS, 0o700, "root", "root");
    for name in [r::CRED_VAULT, r::CRED_EVE_SECRET, r::CRED_SETUP_TOKEN] {
        owned(
            &mut v,
            &format!("{}/{name}", r::CREDS),
            0o600,
            "root",
            "root",
        );
    }
    owned(&mut v, r::BACKUPS, 0o700, r::BACKUP_USER, r::BACKUP_USER);
    let get = |k: &str| sovrel_setup::envfile::get(&env, k).unwrap_or_default();
    let https = Https::parse(&get(r::KEY_HTTPS)).unwrap_or(Https::None);
    let port: u16 = get(r::KEY_PORT).parse().unwrap_or(8080);

    // Services.
    let pg_major: u32 = get(r::KEY_PG_MAJOR).parse().unwrap_or(r::PG_MAJOR);
    let pg = format!("postgresql@{pg_major}-main.service");
    let mut units = vec![
        ("sovrel.service", true),
        (pg.as_str(), true),
        ("sovrel-backup.timer", true),
    ];
    if https == Https::Caddy {
        units.push(("caddy.service", true));
    }
    let tunnel_token = sys::exists(&format!("{}/{}", r::CREDS, r::CRED_TUNNEL));
    if https == Https::Tunnel {
        units.push(("sovrel-cloudflared.service", tunnel_token));
        if tunnel_token {
            owned(
                &mut v,
                &format!("{}/{}", r::CREDS, r::CRED_TUNNEL),
                0o600,
                "root",
                "root",
            );
        } else {
            warn(
                &mut v,
                "no tunnel connector token yet: sovrel setup --tunnel-token … (or --cloudflare-api-token …)",
            );
        }
    }
    for (unit, needed) in units {
        if !needed {
            continue;
        }
        match (sys::unit_active(unit), sys::unit_enabled(unit)) {
            (true, true) => ok(&mut v, format!("{unit}: running, starts at boot")),
            (true, false) => warn(&mut v, format!("{unit}: running, but won't start at boot")),
            (false, _) => fail(
                &mut v,
                format!("{unit} isn't running (journalctl -u {unit})"),
            ),
        }
    }

    // Health and the edge.
    if sys::healthy(port) {
        ok(
            &mut v,
            format!("health: http://127.0.0.1:{port}/api/v1/health answers 200"),
        );
    } else {
        fail(
            &mut v,
            format!("health: http://127.0.0.1:{port}/api/v1/health doesn't answer 200"),
        );
    }
    let edge = match https {
        Https::Caddy => Some((r::CADDY_SOCK_DIR, r::CADDY_SOCK, "caddy")),
        Https::Tunnel => Some((r::TUNNEL_SOCK_DIR, r::TUNNEL_SOCK, r::TUNNEL_USER)),
        _ => None,
    };
    if let Some((dir, sock, group)) = edge {
        owned(&mut v, dir, 0o2750, r::USER, group);
        owned(&mut v, sock, 0o660, r::USER, group);
    }

    // Backups.
    let newest = std::fs::read_dir(r::BACKUPS)
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("sovrel-"))
        .filter_map(|e| e.metadata().ok()?.modified().ok())
        .max();
    match newest.and_then(|t| SystemTime::now().duration_since(t).ok()) {
        None => warn(&mut v, format!("no backup in {} yet", r::BACKUPS)),
        Some(age) if age.as_secs() > 50 * 3600 => fail(
            &mut v,
            format!(
                "the newest backup is {} hours old (journalctl -u sovrel-backup)",
                age.as_secs() / 3600
            ),
        ),
        Some(age) => ok(
            &mut v,
            format!("newest backup: {} hours old", age.as_secs() / 3600),
        ),
    }

    // Clock and disk.
    match sys::run(Command::new("timedatectl").args(["show", "-p", "NTPSynchronized", "--value"])) {
        Ok(s) if s.trim() == "yes" => ok(&mut v, "clock: synchronised"),
        _ => warn(
            &mut v,
            "clock: not synchronised (timedatectl); EVE sign-in needs the right time",
        ),
    }
    // The release, its units and updates.
    if let Ok(site) = super::setup::installed_site() {
        let hour = super::setup::installed_backup_hour().unwrap_or(3);
        let stale: Vec<&str> = super::setup::unit_files(&site, hour)
            .into_iter()
            .filter(|(name, text)| {
                std::fs::read_to_string(format!("{}/{name}", r::UNITS))
                    .ok()
                    .as_ref()
                    != Some(text)
            })
            .map(|(name, _)| name)
            .collect();
        if stale.is_empty() {
            ok(&mut v, "unit files: as this release writes them");
        } else {
            warn(
                &mut v,
                format!(
                    "unit files: {} differ from what this release writes (sovrel setup puts them back)",
                    stale.join(", ")
                ),
            );
        }
    }
    let releases = super::release::on_disk();
    ok(&mut v, format!("releases on disk: {}", releases.join(", ")));
    match super::ops::load_record() {
        Some(l) if l.result == "rolled back" => warn(
            &mut v,
            format!(
                "last update: {} → {} failed and was rolled back at {}: {}",
                l.from, l.to, l.at, l.message
            ),
        ),
        Some(l) => ok(
            &mut v,
            format!(
                "last update: {} → {}, {} ({}, {})",
                l.from, l.to, l.result, l.by, l.at
            ),
        ),
        None => {}
    }
    let policy = std::fs::read_to_string(super::ops::POLICY)
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|j| j.get("policy")?.as_str().map(str::to_string))
        .unwrap_or_else(|| "off".into());
    let timer = sys::unit_enabled("sovrel-update.timer");
    match (policy.as_str(), timer) {
        ("off", false) => ok(&mut v, "automatic updates: off"),
        ("off", true) => warn(
            &mut v,
            "automatic updates: off, but sovrel-update.timer is enabled (sovrel update policy off)",
        ),
        (p, true) => ok(&mut v, format!("automatic updates: {p}")),
        (p, false) => warn(
            &mut v,
            format!(
                "automatic updates: {p}, but sovrel-update.timer isn't enabled (sovrel update policy {p})"
            ),
        ),
    }

    match sys::free_bytes(r::VAR) {
        Some(b) if b < 2 << 30 => fail(
            &mut v,
            format!("disk: {} MiB free under {}", b >> 20, r::VAR),
        ),
        Some(b) => ok(
            &mut v,
            format!("disk: {} GiB free under {}", b >> 30, r::VAR),
        ),
        None => warn(
            &mut v,
            format!("disk: can't read the free space under {}", r::VAR),
        ),
    }
    v
}

pub fn main(args: &[String]) -> i32 {
    if args.iter().any(|a| a == "-h" || a == "--help") {
        println!("sovrel doctor: check this bare-metal install. Exit code 1 when a check fails.");
        return 0;
    }
    let all = checks();
    for c in &all {
        println!("{}", line(c));
    }
    i32::from(all.iter().any(|c| c.0 == Level::Fail))
}
