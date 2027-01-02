// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! `sovrel doctor` on Windows: the programs, permissions, services, database, health, the edge,
//! updates, backups, clock and disk.

use std::process::Command;
use std::time::{Duration, SystemTime};

use sovrel_setup::Https;

use super::check::{Check, fail, ok, warn};
use super::cmd;
use super::win::{self, Pg};
use super::winrender as r;

/// Sovrel's services start a little after Windows does (delayed start, about two minutes).
const STARTING: Duration = Duration::from_secs(5 * 60);

/// A stopped service that Windows is about to start by itself.
fn still_starting(s: sovrel_winsvc::State, uptime: Duration) -> bool {
    !s.running && s.auto && uptime < STARTING
}

pub fn checks() -> Vec<Check> {
    let mut v = Vec::new();
    if !win::is_admin() {
        fail(
            &mut v,
            "run it in an administrator PowerShell: sovrel doctor",
        );
        return v;
    }
    if !win::installed() {
        fail(
            &mut v,
            format!(
                "no settings in {}: sovrel setup hasn't finished here",
                win::env_file()
            ),
        );
        return v;
    }
    let site = match win::installed_site() {
        Ok(s) => s,
        Err(e) => {
            fail(&mut v, e);
            return v;
        }
    };
    if let Ok(dir) = win::programs() {
        ok(
            &mut v,
            format!("sovrel {} in {}", env!("CARGO_PKG_VERSION"), dir.display()),
        );
    }
    match win::tested_windows() {
        Ok(name) => ok(&mut v, format!("host: {name}")),
        Err(name) => warn(&mut v, format!("host: {}", win::untested(&name))),
    }

    // Permissions and secrets.
    let problems = sovrel_winsvc::layout_problems();
    if problems.is_empty() {
        ok(
            &mut v,
            format!(
                "permissions on {}: as setup sets them",
                win::root().display()
            ),
        );
    }
    for p in problems {
        fail(&mut v, format!("{p} (sovrel setup puts it right)"));
    }
    for (folder, name) in [
        ("sovrel", r::CRED_VAULT),
        ("sovrel", r::CRED_EVE_SECRET),
        ("sovrel", "database-url"),
        ("backup", "pgpass"),
    ] {
        let path = win::cred(folder, name);
        if !path.is_file() {
            fail(&mut v, format!("{} is missing", path.display()));
        }
    }

    // Services.
    let pg = Pg::find(site.pg_major);
    let mut services = vec![sovrel_winsvc::APP.name, sovrel_winsvc::BACKUP.name];
    match &pg {
        Some(pg) => services.insert(0, &pg.service),
        None => fail(
            &mut v,
            format!("PostgreSQL {} isn't installed", site.pg_major),
        ),
    }
    if site.https == Https::Caddy {
        services.push(sovrel_winsvc::CADDY.name);
    }
    if site.https == Https::Tunnel {
        if win::tunnel_token_file().is_file() {
            services.push(sovrel_winsvc::TUNNEL.name);
        } else {
            warn(
                &mut v,
                "no tunnel connector token yet: sovrel setup --tunnel-token … (or --cloudflare-api-token …)",
            );
        }
    }
    let uptime = sovrel_winsvc::uptime();
    // Sovrel's own service isn't up yet, so it can't answer either.
    let app_starting =
        sovrel_winsvc::state(sovrel_winsvc::APP.name).is_some_and(|s| still_starting(s, uptime));
    for name in services {
        match sovrel_winsvc::state(name) {
            Some(s) if still_starting(s, uptime) => warn(
                &mut v,
                format!(
                    "{name} isn't running yet: Windows started {} s ago, and it starts about two minutes after. Run sovrel doctor again then",
                    uptime.as_secs()
                ),
            ),
            Some(s) if s.running && s.auto => {
                ok(&mut v, format!("{name}: running, starts with Windows"));
            }
            Some(s) if s.running => warn(
                &mut v,
                format!("{name}: running, but doesn't start with Windows"),
            ),
            Some(_) => fail(
                &mut v,
                format!(
                    "{name} isn't running (its log is in {}, or Event Viewer)",
                    win::root().display()
                ),
            ),
            None => fail(
                &mut v,
                format!("the {name} service is missing (sovrel setup puts it back)"),
            ),
        }
    }

    // The database, health and the edge.
    if let Some(pg) = &pg {
        if pg.stored_passwords_work() {
            ok(
                &mut v,
                format!(
                    "database: {} and {} sign in on port {}",
                    r::APP_ROLE,
                    r::OWNER_ROLE,
                    pg.port
                ),
            );
        } else {
            fail(
                &mut v,
                "database: Sovrel's roles can't sign in with their stored passwords (sovrel setup puts them back)",
            );
        }
    }
    let health = format!("http://127.0.0.1:{}/api/v1/health", site.port);
    if cmd::healthy(site.port) {
        ok(&mut v, format!("health: {health} answers 200"));
    } else if app_starting {
        warn(&mut v, "health: Sovrel is still starting with Windows");
    } else {
        fail(&mut v, format!("health: {health} doesn't answer 200"));
    }
    if let Some(edge) = r::edge_port(site.https, site.port) {
        if cmd::healthy(edge) {
            ok(&mut v, format!("edge: 127.0.0.1:{edge} answers"));
        } else if !app_starting {
            fail(
                &mut v,
                format!("edge: 127.0.0.1:{edge} doesn't answer (LISTEN in sovrel.env)"),
            );
        }
    }
    if site.https == Https::Caddy {
        for (name, ..) in win::FIREWALL {
            if win::firewall_rule_exists(name) {
                ok(&mut v, format!("firewall: the rule {name} is there"));
            } else {
                warn(
                    &mut v,
                    format!("firewall: no rule {name} (sovrel setup adds it)"),
                );
            }
        }
    }

    // Updates.
    super::update::checks(&mut v);
    let old = super::wincomp::outdated();
    if !old.is_empty() {
        warn(
            &mut v,
            format!("{} (sovrel components update)", old.join(", ")),
        );
    }

    // Backups, clock and disk.
    match win::newest_backup().and_then(|t| SystemTime::now().duration_since(t).ok()) {
        None => warn(&mut v, "no backup yet"),
        Some(age) if age.as_secs() > 50 * 3600 => fail(
            &mut v,
            format!(
                "the newest backup is {} hours old (see logs\\backup-*.log)",
                age.as_secs() / 3600
            ),
        ),
        Some(age) => ok(
            &mut v,
            format!("newest backup: {} hours old", age.as_secs() / 3600),
        ),
    }
    // The answer names a time server, or one of these two clocks when nothing sets the time.
    match cmd::run(Command::new(win::system32("w32tm.exe")).args(["/query", "/source"])) {
        Ok(s) if !s.contains("CMOS") && !s.contains("Free-running") => {
            ok(&mut v, format!("clock: set by {}", s.trim()));
        }
        _ => warn(
            &mut v,
            "clock: Windows doesn't set it from a time server (w32tm /query /source); EVE sign-in needs the right time",
        ),
    }
    match sovrel_winsvc::free_bytes(&win::root()) {
        Some(b) if b < 2 << 30 => fail(&mut v, format!("disk: {} MiB free", b >> 20)),
        Some(b) => ok(&mut v, format!("disk: {} GiB free", b >> 30)),
        None => warn(&mut v, "disk: can't read the free space"),
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use sovrel_winsvc::State;

    #[test]
    fn a_service_windows_has_not_started_yet_is_no_failure() {
        let st = |running, auto| State { running, auto };
        let soon = Duration::from_secs(40);
        assert!(still_starting(st(false, true), soon));
        // Long after the start, or never set to start: something is wrong.
        assert!(!still_starting(st(false, true), STARTING));
        assert!(!still_starting(st(false, false), soon));
        assert!(!still_starting(st(true, true), soon));
    }
}
