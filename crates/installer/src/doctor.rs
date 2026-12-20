// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! `doctor`: checks an install and says what is wrong and what to do. Exit code 0 means
//! nothing failed (warnings are allowed).
//!
//! The settings checks need no network and run before every `start`, which refuses to start
//! on a failure. Only what stops Sovrel from starting fails there (the compose settings, the
//! database passwords, the vault key, an empty `PUBLIC_URL`); the rest warns. The full run also checks the services, the site's address from outside the
//! app, disk space, the backups, the clock and the images' signatures.

use std::process::Command;

use serde::Serialize;

use crate::docker::{self, Ctx, Res};
use crate::envfile;
use crate::history;
use crate::ops;
use crate::report::Report;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Ok,
    Info,
    Warn,
    Fail,
}

#[derive(Debug, Clone, Serialize)]
pub struct Check {
    pub name: &'static str,
    pub level: Level,
    pub text: String,
}

#[derive(Debug, Default, Serialize)]
pub struct Findings {
    pub checks: Vec<Check>,
}

impl Findings {
    fn add(&mut self, name: &'static str, level: Level, text: impl Into<String>) {
        self.checks.push(Check {
            name,
            level,
            text: text.into(),
        });
    }
    pub fn failed(&self) -> bool {
        self.checks.iter().any(|c| c.level == Level::Fail)
    }
    pub fn show(&self, r: &dyn Report) {
        for c in &self.checks {
            let line = format!("{:<10} {}", c.name, c.text);
            match c.level {
                Level::Ok => r.ok(&line),
                Level::Info => r.info(&line),
                Level::Warn => r.warn(&line),
                Level::Fail => r.error(&line),
            }
        }
    }
}

/// A vault key list as Sovrel reads it: `1:<64 hex>`, more than one separated by commas.
pub fn valid_vault_keys(raw: &str) -> bool {
    let mut seen = Vec::new();
    let mut any = false;
    for entry in raw.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let Some((v, hex)) = entry.split_once(':') else {
            return false;
        };
        let Ok(v) = v.parse::<i16>() else {
            return false;
        };
        if seen.contains(&v) || hex.len() != 64 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
            return false;
        }
        seen.push(v);
        any = true;
    }
    any
}

/// What is wrong with PUBLIC_URL, if anything: `(fail, text)`.
pub fn public_url_problem(url: &str) -> Option<(bool, String)> {
    let u = url.trim().trim_end_matches('/');
    if u.is_empty() {
        return Some((true, "PUBLIC_URL is empty. Set it to the address pilots use, such as https://auth.example.com.".into()));
    }
    let local = ["http://localhost", "http://127.0.0.1", "http://[::1]"]
        .iter()
        .any(|p| u == *p || u.starts_with(&format!("{p}:")) || u.starts_with(&format!("{p}/")));
    if !u.starts_with("https://") && !local {
        return Some((
            false,
            format!(
                "PUBLIC_URL ({u}) should start with https://. Only an address on this computer (http://localhost) works over http: sign-in cookies need HTTPS."
            ),
        ));
    }
    let rest = u.split_once("://").map(|(_, r)| r).unwrap_or_default();
    if rest.contains('/') || rest.contains('?') || rest.contains('#') {
        return Some((
            false,
            format!(
                "PUBLIC_URL ({u}) has a path. Sovrel expects only the address, such as https://auth.example.com."
            ),
        ));
    }
    None
}

/// The checks that need no network and no running services: run before every start.
pub fn settings(ctx: &Ctx) -> Findings {
    let mut f = Findings::default();
    if let Err(e) = docker::docker_ready() {
        f.add("docker", Level::Fail, e);
        return f;
    }
    f.add("docker", Level::Ok, "Docker answers.");
    if !ctx.installed() {
        f.add(
            "install",
            Level::Fail,
            "There's no install in this folder (no .env and docker-compose.yml).",
        );
        return f;
    }
    let env = match ctx.read(&ctx.env_file()) {
        Ok(e) => e,
        Err(e) => {
            f.add("install", Level::Fail, e);
            return f;
        }
    };
    match ctx.current_version() {
        Some(v) => f.add("install", Level::Ok, format!("Sovrel {v}.")),
        None => f.add(
            "install",
            Level::Info,
            "The compose file names no Sovrel release (built on this host?).",
        ),
    }
    if ctx.is_git() {
        f.add(
            "install",
            Level::Info,
            "This folder is a git checkout; update it with git, not the installer.",
        );
    }

    // Compose checks every ${X:?} setting and the file itself.
    match ctx
        .compose()
        .and_then(|mut c| docker::capture(c.args(["config", "--quiet"])))
    {
        Ok(_) => f.add(
            "settings",
            Level::Ok,
            "docker-compose.yml and .env read cleanly.",
        ),
        Err(e) => f.add(
            "settings",
            Level::Fail,
            format!("docker compose can't read the install: {e}"),
        ),
    }
    let get = |k: &str| {
        envfile::get(&env, k)
            .map(|v| v.trim().to_string())
            .unwrap_or_default()
    };
    for k in ["EVE_CLIENT_ID", "EVE_CLIENT_SECRET"] {
        if get(k).is_empty() {
            f.add(
                "eve",
                Level::Warn,
                format!("{k} is empty, so EVE sign-in won't work. Copy it from your application at developers.eveonline.com."),
            );
        }
    }
    for k in ["POSTGRES_PASSWORD", "POSTGRES_APP_PASSWORD"] {
        let v = get(k);
        if v.is_empty() || !v.chars().all(|c| c.is_ascii_alphanumeric()) {
            f.add(
                "database",
                Level::Fail,
                format!("{k} must be set, with letters and digits only."),
            );
        }
    }
    if valid_vault_keys(&get("VAULT_MASTER_KEYS")) {
        f.add("vault", Level::Ok, "VAULT_MASTER_KEYS is well formed.");
    } else {
        f.add("vault", Level::Fail, "VAULT_MASTER_KEYS isn't in the form 1:<64 hex digits>. Sovrel won't start. Put back the key from your password manager; a new one makes stored ESI tokens unreadable.");
    }
    let url = get("PUBLIC_URL");
    match public_url_problem(&url) {
        None => f.add(
            "address",
            Level::Ok,
            format!("PUBLIC_URL is {url}. Your EVE application's callback must be exactly {}/sso/callback.", url.trim_end_matches('/')),
        ),
        Some((true, t)) => f.add("address", Level::Fail, t),
        Some((false, t)) => f.add("address", Level::Warn, t),
    }
    if ops::has_backup_key(&env) {
        f.add(
            "backups",
            Level::Ok,
            "Backups are encrypted to a key this server doesn't hold.",
        );
    } else {
        f.add(
            "backups",
            Level::Warn,
            "There's no backup key, so no backups are written and updates are refused. Run backup-key.",
        );
    }
    if get("BACKUP_ALLOW_PLAINTEXT") == "1" {
        f.add(
            "backups",
            Level::Warn,
            "BACKUP_ALLOW_PLAINTEXT=1 writes unencrypted backups. It is for development only.",
        );
    }
    f
}

/// Everything: the settings, then the checks that need the services or the network.
pub fn run(ctx: &Ctx) -> Findings {
    let mut f = settings(ctx);
    if !ctx.installed()
        || f.checks
            .iter()
            .any(|c| c.name == "docker" && c.level == Level::Fail)
    {
        return f;
    }
    let env = ctx.read(&ctx.env_file()).unwrap_or_default();
    services(ctx, &mut f);
    let running = |svc: &str| {
        ops::services(ctx)
            .map(|v| v.iter().any(|s| s.service == svc && s.state == "running"))
            .unwrap_or(false)
    };
    if running("backup") {
        reachable(ctx, &env, &mut f);
        backup_disk(ctx, &mut f);
        clock(ctx, &mut f);
    } else {
        f.add("network", Level::Info, "The backup service isn't running, so the address, backup folder and clock weren't checked.");
    }
    if running("postgres") {
        last_backup(ctx, &mut f);
        db_disk(ctx, &mut f);
    }
    work_disk(ctx, &mut f);
    signatures(ctx, &mut f);
    f
}

fn services(ctx: &Ctx, f: &mut Findings) {
    let list = match ops::services(ctx) {
        Ok(l) => l,
        Err(e) => {
            f.add("services", Level::Fail, e);
            return;
        }
    };
    if list.is_empty() {
        f.add("services", Level::Warn, "Sovrel isn't running. Run start.");
        return;
    }
    let mut bad = Vec::new();
    for s in &list {
        if s.state != "running" {
            bad.push(format!(
                "{} is {}",
                s.service,
                if s.state.is_empty() {
                    "not running"
                } else {
                    &s.state
                }
            ));
        } else if s.health == "unhealthy" {
            bad.push(format!("{} is unhealthy", s.service));
        }
    }
    if bad.is_empty() {
        f.add(
            "services",
            Level::Ok,
            format!("{} services running.", list.len()),
        );
    } else {
        f.add(
            "services",
            Level::Fail,
            format!(
                "{}. Run logs, or docker compose logs <service>.",
                bad.join("; ")
            ),
        );
    }
}

/// Runs `script` in the backup container, which has curl, df and the backup folder.
fn in_backup(ctx: &Ctx, script: &str) -> Res<String> {
    docker::capture(
        ctx.compose()?
            .args(["exec", "-T", "backup", "sh", "-c", script]),
    )
}

fn reachable(ctx: &Ctx, env: &str, f: &mut Findings) {
    let url = envfile::get(env, "PUBLIC_URL").unwrap_or_default();
    let url = url.trim().trim_end_matches('/');
    if !url.starts_with("https://") {
        return;
    }
    // From a container on this server, through the public address: the way EVE sends pilots
    // back after sign-in. The URL is passed as an argument, never into the script.
    let out = ctx.compose().and_then(|mut c| {
        docker::capture(c.args([
            "exec",
            "-T",
            "backup",
            "curl",
            "-sS",
            "-o",
            "/dev/null",
            "-m",
            "15",
            "-w",
            "%{http_code}",
            &format!("{url}/health"),
        ]))
    });
    match out.as_deref().map(str::trim) {
        Ok("200") => f.add("address", Level::Ok, format!("{url} answers from the internet side.")),
        Ok(code) => f.add("address", Level::Warn, format!("{url}/health answered {code}, not 200. Check the tunnel or proxy.")),
        Err(e) => f.add("address", Level::Warn, format!("{url} didn't answer from this server ({e}). Some routers can't reach their own public address; check from a phone off Wi-Fi.")),
    }
}

/// `total_kb free_kb` from `df -Pk`.
fn parse_df(out: &str) -> Option<(u64, u64)> {
    let line = out.lines().nth(1)?;
    let cols: Vec<&str> = line.split_whitespace().collect();
    Some((cols.get(1)?.parse().ok()?, cols.get(3)?.parse().ok()?))
}

fn disk(f: &mut Findings, name: &'static str, what: &str, out: Res<String>) {
    let Some((total, free)) = out.ok().as_deref().and_then(parse_df) else {
        f.add(
            name,
            Level::Info,
            format!("Couldn't read the free space on {what}."),
        );
        return;
    };
    let gb = free as f64 / 1_048_576.0;
    let pct = (free * 100).checked_div(total).unwrap_or(100);
    let text = format!("{gb:.1} GB free on {what} ({pct}%).");
    let level = if gb < 0.5 {
        Level::Fail
    } else if gb < 2.0 || pct < 10 {
        Level::Warn
    } else {
        Level::Ok
    };
    f.add(name, level, text);
}

fn backup_disk(ctx: &Ctx, f: &mut Findings) {
    match in_backup(ctx, "t=/backups/.sovrel-doctor; touch \"$t\" && rm -f \"$t\" && echo ok") {
        Ok(o) if o.trim() == "ok" => f.add("backups", Level::Ok, "The backup folder is writable."),
        _ => f.add("backups", Level::Fail, "The backup service can't write to the backup folder (BACKUP_DIR). Check it exists and the disk is mounted."),
    }
    disk(
        f,
        "disk",
        "the backup folder's disk",
        in_backup(ctx, "df -Pk /backups"),
    );
}

fn db_disk(ctx: &Ctx, f: &mut Findings) {
    let out = ctx.compose().and_then(|mut c| {
        docker::capture(c.args(["exec", "-T", "postgres", "df", "-Pk", "/var/lib/postgresql"]))
    });
    disk(f, "disk", "the database's disk", out);
}

fn work_disk(ctx: &Ctx, f: &mut Findings) {
    let out = docker::capture(Command::new("df").arg("-Pk").arg(&ctx.work));
    disk(f, "disk", "the install folder's disk", out);
}

fn last_backup(ctx: &Ctx, f: &mut Findings) {
    let out = ctx.compose().and_then(|mut c| {
        docker::capture(c.args([
            "exec",
            "-T",
            "postgres",
            "sh",
            "-c",
            "psql -X -U \"$POSTGRES_USER\" -d \"$POSTGRES_DB\" -tAc \"SELECT value::text FROM system_config WHERE key = 'backup.status'\"",
        ]))
    });
    let Ok(text) = out else {
        f.add(
            "backups",
            Level::Info,
            "Couldn't read the last backup's result from the database.",
        );
        return;
    };
    let v: serde_json::Value = serde_json::from_str(text.trim()).unwrap_or_default();
    if v.is_null() {
        f.add("backups", Level::Warn, "No backup has run yet. Run backup.");
        return;
    }
    let s = |k: &str| {
        v.get(k)
            .and_then(|x| x.as_str())
            .unwrap_or_default()
            .to_string()
    };
    if v.get("ok").and_then(|x| x.as_bool()) == Some(false) {
        f.add(
            "backups",
            Level::Fail,
            format!(
                "The last backup failed: {}. docker compose logs backup says more.",
                s("reason")
            ),
        );
    }
    let last_ok = s("last_ok_at");
    match history::parse_utc(&last_ok) {
        Some(t) => {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs() as i64)
                .unwrap_or(t);
            let hours = (now - t) / 3600;
            if hours > 36 {
                f.add(
                    "backups",
                    Level::Warn,
                    format!("The last good backup is {hours} hours old ({last_ok})."),
                );
            } else {
                f.add(
                    "backups",
                    Level::Ok,
                    format!("Last good backup {last_ok} ({}).", s("last_ok_file")),
                );
            }
        }
        None => f.add("backups", Level::Warn, "There has been no good backup yet."),
    }
    match s("offsite").as_str() {
        "ok" => f.add("offsite", Level::Ok, "The last backup was copied off-site."),
        "failed" => f.add("offsite", Level::Warn, format!("The last backup wasn't copied off-site: {}.", s("offsite_reason"))),
        "off" | "" => f.add("offsite", Level::Info, "No off-site copy is set up. A disk failure on this server would take the backups with it."),
        other => f.add("offsite", Level::Info, format!("Off-site copy: {other}.")),
    }
}

/// An HTTP `Date:` value (`Sat, 20 Dec 2026 00:35:24 GMT`) as seconds since 1970.
pub fn parse_http_date(v: &str) -> Option<i64> {
    let parts: Vec<&str> = v.split_whitespace().collect();
    let [_, day, mon, year, time, _] = parts.as_slice() else {
        return None;
    };
    let m = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ]
    .iter()
    .position(|x| x == mon)? as i64
        + 1;
    let t: Vec<i64> = time.split(':').filter_map(|x| x.parse().ok()).collect();
    let [h, mi, s] = t.as_slice() else {
        return None;
    };
    Some(
        history::days_from_civil(year.parse().ok()?, m, day.parse().ok()?) * 86400
            + h * 3600
            + mi * 60
            + s,
    )
}

fn clock(ctx: &Ctx, f: &mut Findings) {
    // EVE's sign-in tokens carry times; a clock far off makes sign-ins fail.
    let out = in_backup(
        ctx,
        "curl -sSI -m 10 https://esi.evetech.net/ 2>/dev/null | tr -d '\\r' | sed -n 's/^[Dd]ate: //p'",
    );
    let theirs = out.ok().as_deref().map(str::trim).and_then(parse_http_date);
    let ours = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .ok();
    match (theirs, ours) {
        (Some(t), Some(o)) => {
            let off = (o - t).abs();
            if off > 300 {
                f.add("clock", Level::Fail, format!("This server's clock is {off} seconds off. EVE sign-ins will fail. Turn on time sync (timedatectl set-ntp true)."));
            } else if off > 30 {
                f.add(
                    "clock",
                    Level::Warn,
                    format!("This server's clock is {off} seconds off. Turn on time sync."),
                );
            } else {
                f.add("clock", Level::Ok, "The clock agrees with EVE's servers.");
            }
        }
        _ => f.add(
            "clock",
            Level::Info,
            "Couldn't reach EVE's servers to compare the clock.",
        ),
    }
}

fn signatures(ctx: &Ctx, f: &mut Findings) {
    let log = crate::report::Collect::default();
    match crate::update::verify_compose(ctx, &ctx.compose_file(), &log) {
        Ok(()) => {
            let lines = log.lines();
            let signed = lines.iter().filter(|l| l.starts_with("Signed")).count();
            let other: Vec<&String> = lines.iter().filter(|l| !l.starts_with("Signed")).collect();
            f.add(
                "images",
                Level::Ok,
                format!("{signed} Sovrel images signed by the release workflow."),
            );
            for l in other {
                f.add("images", Level::Info, l.clone());
            }
        }
        Err(e) => f.add(
            "images",
            Level::Fail,
            format!("{e}. Don't start images that fail this check; reinstall from the release."),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vault_keys() {
        let k = "a".repeat(64);
        assert!(valid_vault_keys(&format!("1:{k}")));
        assert!(valid_vault_keys(&format!("1:{k},2:{}", "B".repeat(64))));
        assert!(!valid_vault_keys(&format!("1:{k},1:{k}")));
        assert!(!valid_vault_keys("1:abc"));
        assert!(!valid_vault_keys(""));
        assert!(!valid_vault_keys(&format!("x:{k}")));
        assert!(!valid_vault_keys(&format!("1:{}", "g".repeat(64))));
    }

    #[test]
    fn public_urls() {
        assert!(public_url_problem("https://auth.example.com").is_none());
        assert!(public_url_problem("https://auth.example.com/").is_none());
        assert!(public_url_problem("http://localhost:8080").is_none());
        assert_eq!(
            public_url_problem("http://auth.example.com").map(|p| p.0),
            Some(false)
        );
        assert_eq!(
            public_url_problem("http://localhostx.org").map(|p| p.0),
            Some(false)
        );
        assert_eq!(public_url_problem("").map(|p| p.0), Some(true));
        assert_eq!(
            public_url_problem("https://example.com/auth").map(|p| p.0),
            Some(false)
        );
    }

    #[test]
    fn http_dates() {
        assert_eq!(
            parse_http_date("Sun, 20 Dec 2026 00:35:24 GMT"),
            Some(1_797_726_924)
        );
        assert_eq!(parse_http_date("garbage"), None);
    }

    #[test]
    fn df_output() {
        let out = "Filesystem 1024-blocks Used Available Capacity Mounted on\n/dev/sda1 100000 40000 60000 40% /backups\n";
        assert_eq!(parse_df(out), Some((100_000, 60_000)));
        assert_eq!(parse_df(""), None);
    }
}
