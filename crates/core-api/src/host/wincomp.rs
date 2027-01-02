// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! `sovrel components`: PostgreSQL (minor versions), Caddy and cloudflared on Windows, which has
//! no package manager to keep them current. Each Sovrel release names the exact versions it was
//! tested with, and their SHA-256 ([`super::win`]); this moves an install to them. Updates run it
//! after they finish, so a scheduled one stays inside its window.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use sovrel_winsvc::{CADDY, External, TUNNEL};

use super::cmd::{self, Res};
use super::flow::Out;
use super::ops;
use super::pgmove;
use super::update::confirm;
use super::win::{self, Pg};
use super::winops::{self as os, EXE};
use super::winrender as r;

const HELP: &str = "\
sovrel components: PostgreSQL, Caddy and cloudflared on this machine.

  sovrel components                   what is installed, and what this release was tested with
  sovrel components update [--yes]    move them to those versions

Each download is checked against the SHA-256 in this release before it runs. PostgreSQL only
moves to a newer minor version here: a backup first, then its installer, with Sovrel stopped for
a few minutes. For another major version: sovrel upgrade postgres. `sovrel update` runs this too,
after a new release is up.
";

/// What an automatic run couldn't install, so the hourly check doesn't stop Sovrel each time.
fn failed_file() -> PathBuf {
    os::state_dir().join("components-failed")
}

enum Kind {
    Postgres(Pg, u32),
    /// The vendor's program under `components\`, with its service.
    Edge(&'static External, &'static win::Download),
}

struct Component {
    name: &'static str,
    installed: String,
    tested: &'static str,
    /// Why it isn't updated here.
    left: Option<&'static str>,
    kind: Kind,
}

impl Component {
    fn outdated(&self) -> bool {
        self.left.is_none() && r::newer(self.tested, &self.installed)
    }
}

/// EnterpriseDB's version with its packaging number, or the program's own without.
fn pg_version(pg: &Pg, major: u32) -> String {
    [
        (
            format!(r"SOFTWARE\PostgreSQL\Installations\postgresql-x64-{major}"),
            "Version",
        ),
        (
            format!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\PostgreSQL {major}"),
            "DisplayVersion",
        ),
    ]
    .iter()
    .filter_map(|(key, name)| sovrel_winsvc::registry_value(key, name))
    .find(|v| v.starts_with(&format!("{major}.")))
    .or_else(|| {
        let said = cmd::run(Command::new(pg.bin.join("postgres.exe")).arg("--version")).ok()?;
        said.split_whitespace()
            .find(|w| w.starts_with(&format!("{major}.")))
            .map(str::to_string)
    })
    .unwrap_or_else(|| "unknown".into())
}

/// The versions of a vendor's program under `components\`, newest first.
fn placed(name: &str) -> Vec<(String, PathBuf)> {
    let prefix = format!("{}-", name.to_lowercase());
    let dir = win::component_dir(&win::CADDY)
        .ok()
        .and_then(|d| d.parent().map(Path::to_path_buf))
        .unwrap_or_default();
    let mut v: Vec<(String, PathBuf)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let version = e.file_name().to_str()?.strip_prefix(&prefix)?.to_string();
            let exe = e.path().join(format!("{}.exe", name.to_lowercase()));
            exe.is_file().then_some((version, exe))
        })
        .collect();
    v.sort_by(|a, b| {
        if r::newer(&a.0, &b.0) {
            std::cmp::Ordering::Less
        } else {
            std::cmp::Ordering::Greater
        }
    });
    v
}

fn components() -> Res<Vec<Component>> {
    let mut v = Vec::new();
    let (major, _) = pgmove::installed()?;
    if let (Some(pg), Some(d)) = (Pg::find(major), win::postgresql(major)) {
        v.push(Component {
            name: d.name,
            installed: pg_version(&pg, major),
            tested: d.version,
            left: (!win::superuser_file().is_file())
                .then_some("setup didn't install this server, so it is yours to update"),
            kind: Kind::Postgres(pg, major),
        });
    }
    for (svc, d) in [(&CADDY, &win::CADDY), (&TUNNEL, &win::CLOUDFLARED)] {
        if sovrel_winsvc::state(svc.name).is_some() {
            v.push(Component {
                name: d.name,
                installed: placed(d.name)
                    .into_iter()
                    .next()
                    .map_or_else(|| "none".into(), |(version, _)| version),
                tested: d.version,
                left: None,
                kind: Kind::Edge(svc, d),
            });
        }
    }
    Ok(v)
}

/// What `sovrel components update` would move, for `sovrel doctor`.
pub fn outdated() -> Vec<String> {
    components()
        .unwrap_or_default()
        .iter()
        .filter(|c| c.outdated())
        .map(|c| format!("{} {} (tested with {})", c.name, c.installed, c.tested))
        .collect()
}

fn update_postgres(pg: &Pg, major: u32, out: &Out) -> Res<()> {
    let d = win::postgresql(major).ok_or("no installer for this major")?;
    // Everything that can fail without stopping Sovrel comes first.
    let installer = d.fetch(out)?;
    let password = os::superuser_password()?;
    ops::backup_now(out)?;
    out.say("    stopping Sovrel");
    ops::stop()?;
    // Its programs must not be in use.
    let _ = sovrel_winsvc::stop(sovrel_winsvc::BACKUP.name, Duration::from_secs(90));
    let ran = win::run_installer(&installer, major, pg.port, &password, out);
    let up = os::start_server(pg, out)
        .and_then(|()| sovrel_winsvc::grant_backup_rx(&pg.bin))
        .and_then(|()| {
            out.say("    starting Sovrel");
            ops::start(Duration::from_secs(180))
        });
    os::restart_others();
    ran?;
    up
}

/// Puts the new program in place and restarts its service. If it doesn't stay up, the one before
/// goes back.
fn update_edge(svc: &External, d: &win::Download, out: &Out) -> Res<()> {
    let before = placed(d.name).into_iter().next();
    let was_running = sovrel_winsvc::state(svc.name).is_some_and(|s| s.running);
    let register = |exe: &Path| {
        if svc.name == CADDY.name {
            win::register_caddy(exe)
        } else {
            win::register_tunnel(exe)
        }
    };
    let new = if svc.name == CADDY.name {
        win::place_caddy(out)?
    } else {
        win::place_cloudflared(out)?
    };
    let tried = register(&new).and_then(|()| {
        if !was_running {
            return Ok(());
        }
        if win::stop_edge(svc)? {
            out.say(format!(
                "    {} didn't stop in time, so it was ended",
                d.name
            ));
        }
        win::restart_edge(svc)?;
        stays_up(svc.name)
    });
    if let Err(e) = tried {
        // Also so that the next look finds the version that runs.
        let _ = win::stop_edge(svc);
        if let Some(dir) = new.parent() {
            let _ = std::fs::remove_dir_all(dir);
        }
        if let Some((version, exe)) = before {
            register(&exe)?;
            if was_running {
                win::restart_edge(svc)?;
            }
            return Err(format!("{e}\n{} {version} is back", d.name));
        }
        return Err(e);
    }
    for (version, exe) in placed(d.name) {
        if version != d.version
            && let Some(dir) = exe.parent()
        {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
    Ok(())
}

fn stays_up(service: &str) -> Res<()> {
    let until = Instant::now() + Duration::from_secs(8);
    while Instant::now() < until {
        if !sovrel_winsvc::state(service).is_some_and(|s| s.running) {
            return Err(format!("the {service} service stopped after it started"));
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    Ok(())
}

fn update(auto: bool, yes: bool, out: &Out) -> Res<()> {
    let todo: Vec<Component> = components()?
        .into_iter()
        .filter(Component::outdated)
        .collect();
    if todo.is_empty() {
        if !auto {
            out.say("PostgreSQL, Caddy and cloudflared are as this release was tested.");
        }
        return Ok(());
    }
    let what = todo
        .iter()
        .map(|c| format!("{} {} → {}", c.name, c.installed, c.tested))
        .collect::<Vec<_>>()
        .join(", ");
    if auto && win::read(&failed_file()).is_some_and(|t| t == what) {
        out.say(format!(
            "Not trying again by itself: {what} (sovrel components update)"
        ));
        return Ok(());
    }
    out.say(format!("Updating {what}"));
    if todo.iter().any(|c| matches!(c.kind, Kind::Postgres(..))) {
        out.say("PostgreSQL: a backup first, then Sovrel is down for a few minutes.");
    }
    if !auto && !yes && !confirm("Go ahead?") {
        return Err("nothing changed".into());
    }
    let mut failed = Vec::new();
    for c in &todo {
        out.say(format!("{} {}", c.name, c.tested));
        let done = match &c.kind {
            Kind::Postgres(pg, major) => update_postgres(pg, *major, out),
            Kind::Edge(svc, d) => update_edge(svc, d, out),
        };
        let word = match done {
            Ok(()) => "updated",
            Err(e) => {
                out.say(format!("    failed: {e}"));
                failed.push(format!("{}: {e}", c.name));
                "failed"
            }
        };
        ops::log_line(&format!(
            "{} {} -> {}: {word}",
            c.name, c.installed, c.tested
        ));
    }
    if failed.is_empty() {
        let _ = std::fs::remove_file(failed_file());
        ops::notify(&format!("Sovrel's components updated: {what}."), out);
        out.say("Done.");
        return Ok(());
    }
    let _ = os::write_private(&failed_file(), what.as_bytes());
    let failed = failed.join("\n");
    ops::notify(
        &format!("Updating Sovrel's components ({what}) failed: {failed}"),
        out,
    );
    Err(failed)
}

/// After an update, and at the scheduled check: `release`'s own program does it, since it knows
/// the versions. False when something failed.
pub fn update_components(release: &str, out: &Out) -> bool {
    let exe = super::release::dir(release).join(EXE);
    let ran = Command::new(exe)
        .args(["components", "update", "--auto"])
        .status();
    match ran {
        Ok(s) if s.success() => true,
        Ok(_) => {
            out.say("    warning: PostgreSQL, Caddy or cloudflared wasn't updated (above); Sovrel itself is fine. Try again with: sovrel components update");
            false
        }
        Err(e) => {
            out.say(format!(
                "    warning: couldn't look for component updates: {e}"
            ));
            false
        }
    }
}

/// `sovrel components [update]`
pub fn main(args: &[String]) -> i32 {
    let has = |names: &[&str]| args.iter().any(|a| names.contains(&a.as_str()));
    if has(&["-h", "--help", "help"]) {
        print!("{HELP}");
        return 0;
    }
    if let Some(bad) = args
        .iter()
        .find(|a| !["update", "-y", "--yes", "--auto"].contains(&a.as_str()))
    {
        eprintln!("sovrel components: unknown option {bad}\n\n{HELP}");
        return 2;
    }
    let out = Out::default();
    let done = ops::require_install().and_then(|()| {
        if has(&["update"]) {
            return update(has(&["--auto"]), has(&["-y", "--yes"]), &out);
        }
        for c in components()? {
            let note = match c.left {
                Some(why) => format!("  ({why})"),
                None if c.outdated() => "  (sovrel components update)".into(),
                None => String::new(),
            };
            out.say(format!(
                "{:<12} {:<12} tested with {}{note}",
                c.name, c.installed, c.tested
            ));
        }
        Ok(())
    });
    match done {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("sovrel components: {e}");
            1
        }
    }
}
