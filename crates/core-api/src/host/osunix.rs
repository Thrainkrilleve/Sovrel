// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! Linux under [`super::ops`], [`super::update`] and [`super::release`]: where things are,
//! systemd, the database and the release's folder. [`super::winops`] is the same for Windows.
//!
//! Root reaches the database as `sovrel_owner` over the socket (peer authentication; setup maps
//! root to that role), and as `postgres` (through `runuser`) only to swap whole databases in a
//! restore.

use std::path::{Path, PathBuf};
use std::process::Command;

use super::flow::Out;
use super::render as r;
use super::sys::{self, Res};

pub const PLATFORM: &str = "Linux";
pub const SOVREL: &str = "sudo sovrel";
pub const AS_ADMIN: &str = "run it as root (sudo)";
pub const EXE: &str = "sovrel";
/// Where the backup job's log is.
pub const BACKUP_LOG: &str = "journalctl -u sovrel-backup";
/// What runs `update auto`.
pub const SCHEDULE: &str = "an hourly timer (sovrel-update.timer)";

/// Its name, for `sovrel doctor`.
pub const SCHEDULE_NAME: &str = UPDATE_TIMER;

/// Text written for Linux is right as it is here.
pub fn words(text: &str) -> String {
    text.to_string()
}

pub fn is_admin() -> bool {
    sys::is_root()
}

pub fn env_file() -> PathBuf {
    r::ENV_FILE.into()
}

pub fn backup_env() -> PathBuf {
    r::BACKUP_ENV.into()
}

/// A folder only root can read.
pub fn state_dir() -> PathBuf {
    r::STATE.into()
}

pub fn backups_dir() -> PathBuf {
    r::BACKUPS.into()
}

pub fn releases_dir() -> PathBuf {
    "/opt/sovrel/releases".into()
}

pub fn current_link() -> PathBuf {
    "/opt/sovrel/current".into()
}

pub fn free_bytes(path: &Path) -> Option<u64> {
    sys::free_bytes(&path.to_string_lossy())
}

/// Writes a file only root can read.
pub fn write_private(path: &Path, content: &[u8]) -> Res<()> {
    sys::write_file(
        &path.to_string_lossy(),
        content,
        "root",
        "root",
        0o600,
        true,
    )
    .map(|_| ())
}

// ---------------------------------------------------------------------------------------------
// The database
// ---------------------------------------------------------------------------------------------

/// The PostgreSQL port, from `DATABASE_URL` in `sovrel.env`.
pub fn pg_port() -> Res<u16> {
    let text = std::fs::read_to_string(r::ENV_FILE)
        .map_err(|e| format!("can't read {}: {e}", r::ENV_FILE))?;
    let url = sovrel_setup::envfile::get(&text, "DATABASE_URL").unwrap_or_default();
    port_in_url(&url).ok_or_else(|| format!("DATABASE_URL in {} names no port", r::ENV_FILE))
}

fn port_in_url(url: &str) -> Option<u16> {
    url.split(['?', '&'])
        .find_map(|p| p.strip_prefix("port="))
        .and_then(|p| p.parse().ok())
}

/// A PostgreSQL program of the cluster on `port`, so its version matches the server's.
pub fn pg_tool(port: u16, tool: &str) -> PathBuf {
    let major = sys::run(Command::new("pg_lsclusters").arg("--no-header"))
        .ok()
        .and_then(|out| {
            out.lines().find_map(|l| {
                let f: Vec<&str> = l.split_whitespace().collect();
                (f.get(2) == Some(&port.to_string().as_str()))
                    .then(|| f.first().map(|s| s.to_string()))
                    .flatten()
            })
        });
    match major {
        Some(m) if Path::new(&format!("/usr/lib/postgresql/{m}/bin/{tool}")).is_file() => {
            format!("/usr/lib/postgresql/{m}/bin/{tool}").into()
        }
        _ => tool.into(),
    }
}

/// Points a PostgreSQL program at the cluster on `port`, as `sovrel_owner`.
pub fn as_owner(cmd: &mut Command, port: u16) -> Res<()> {
    cmd.args(["-h", "/run/postgresql", "-p"])
        .arg(port.to_string())
        .args(["-U", r::OWNER_ROLE]);
    Ok(())
}

/// A PostgreSQL program as the `postgres` superuser of the cluster on `port`.
pub fn as_superuser(port: u16, tool: &str) -> Res<Command> {
    let mut c = Command::new("runuser");
    c.args(["-u", "postgres", "--"])
        .arg(pg_tool(port, tool))
        .arg("-p")
        .arg(port.to_string());
    Ok(c)
}

/// Whether a restore could reach the superuser: root always can.
pub fn superuser_ready() -> Res<()> {
    Ok(())
}

pub fn owner_url(port: u16) -> Res<String> {
    Ok(r::database_url(r::OWNER_ROLE, port))
}

// ---------------------------------------------------------------------------------------------
// Sovrel's units
// ---------------------------------------------------------------------------------------------

/// The backup job, which also copies the backup off the server when that is set up.
pub fn run_backup() -> Res<()> {
    sys::systemctl(&["start", "sovrel-backup.service"]).map(|_| ())
}

pub fn restart_app() -> Res<()> {
    sys::systemctl(&["restart", "sovrel.service"]).map(|_| ())
}

pub fn stop_app() -> Res<()> {
    sys::systemctl(&["stop", "sovrel.service"]).map(|_| ())
}

/// How often Sovrel stopped by itself since [`restart_app`].
#[derive(Default)]
pub struct Crashes(());

impl Crashes {
    pub fn count(&mut self) -> u32 {
        sys::run(Command::new("systemctl").args([
            "show",
            "-p",
            "NRestarts",
            "--value",
            "sovrel.service",
        ]))
        .ok()
        .and_then(|n| n.trim().parse().ok())
        .unwrap_or(0)
    }
}

pub fn app_log_tail() -> String {
    sys::run(Command::new("journalctl").args(["-u", "sovrel.service", "-n", "20", "--no-pager"]))
        .unwrap_or_default()
}

/// Has `release`'s own `sovrel setup --units` write the unit files it expects, so they match the
/// binary that runs them.
pub fn register(release: &str) -> Res<()> {
    let exe = super::release::dir(release).join(EXE);
    sys::run(Command::new(exe).args(["setup", "--units"]))?;
    sys::systemctl(&["daemon-reload"]).map(|_| ())
}

/// The other units, once Sovrel is up on a new release.
pub fn restart_others() {
    let _ = sys::systemctl(&["try-restart", "sovrel-backup.timer"]);
    if sys::unit_enabled("sovrel-cloudflared.service") {
        let _ = sys::systemctl(&["try-restart", "sovrel-cloudflared.service"]);
    }
}

/// apt keeps PostgreSQL, Caddy and cloudflared up to date here.
pub fn update_components(_release: &str, _out: &Out) -> bool {
    true
}

/// `sovrel components`
pub fn components_main(_args: &[String]) -> i32 {
    println!(
        "PostgreSQL, Caddy and cloudflared come from their own apt repositories here: apt update && apt upgrade"
    );
    0
}

pub fn services() -> Vec<(String, String)> {
    [
        "sovrel.service",
        "sovrel-backup.timer",
        "sovrel-cloudflared.service",
        UPDATE_TIMER,
        "caddy.service",
    ]
    .iter()
    .filter(|u| sys::unit_enabled(u) || sys::unit_active(u))
    .map(|u| {
        let state = sys::run(Command::new("systemctl").args(["is-active", u]))
            .unwrap_or_else(|e| e.lines().last().unwrap_or("unknown").to_string());
        (u.to_string(), state.trim().to_string())
    })
    .collect()
}

/// `sovrel logs`: the units' journal.
pub fn logs_main(args: &[String]) -> i32 {
    let mut c = Command::new("journalctl");
    c.arg("--no-pager");
    let mut unit = "sovrel.service";
    let mut lines = "200".to_string();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "-f" | "--follow" => {
                c.arg("-f");
            }
            "-n" | "--lines" => lines = it.next().cloned().unwrap_or(lines),
            "--backup" => unit = "sovrel-backup.service",
            "--update" => unit = UPDATE_SERVICE,
            "--tunnel" => unit = "sovrel-cloudflared.service",
            "--caddy" => unit = "caddy.service",
            "-h" | "--help" => {
                println!(
                    "sovrel logs [-f] [-n LINES] [--backup | --update | --tunnel | --caddy]: Sovrel's log (journalctl)"
                );
                return 0;
            }
            other => {
                eprintln!("sovrel logs: unknown option {other}");
                return 2;
            }
        }
    }
    if !lines.bytes().all(|b| b.is_ascii_digit()) {
        eprintln!("sovrel logs: -n takes a number");
        return 2;
    }
    c.args(["-u", unit, "-n", &lines]);
    match c.status() {
        Ok(s) => s.code().unwrap_or(1),
        Err(e) => {
            eprintln!("sovrel logs: journalctl: {e}");
            1
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The hourly update check
// ---------------------------------------------------------------------------------------------

const UPDATE_SERVICE: &str = "sovrel-update.service";
const UPDATE_TIMER: &str = "sovrel-update.timer";

fn update_service() -> String {
    format!(
        "# Written by `sovrel update policy`. Runs the automatic update check.\n\
         [Unit]\n\
         Description=Sovrel automatic update\n\
         After=network-online.target postgresql.service\n\
         Wants=network-online.target\n\
         \n\
         [Service]\n\
         Type=oneshot\n\
         ExecStart={}/current/sovrel update auto\n",
        r::PREFIX
    )
}

fn update_timer() -> &'static str {
    "# Written by `sovrel update policy`. Hourly; the policy's window decides whether it updates.\n\
     [Unit]\n\
     Description=Hourly Sovrel update check\n\
     \n\
     [Timer]\n\
     OnCalendar=hourly\n\
     RandomizedDelaySec=15min\n\
     Persistent=true\n\
     \n\
     [Install]\n\
     WantedBy=timers.target\n"
}

/// Turns the hourly `sovrel update auto` on or off.
pub fn schedule(on: bool) -> Res<()> {
    if !on {
        let _ = sys::systemctl(&["disable", "--now", UPDATE_TIMER]);
        return Ok(());
    }
    for (name, text) in [
        (UPDATE_SERVICE, update_service()),
        (UPDATE_TIMER, update_timer().to_string()),
    ] {
        sys::write_file(
            &format!("{}/{name}", r::UNITS),
            text.as_bytes(),
            "root",
            "root",
            0o644,
            true,
        )?;
    }
    sys::systemctl(&["daemon-reload"])?;
    sys::systemctl(&["enable", "--now", UPDATE_TIMER]).map(|_| ())
}

pub fn scheduled() -> bool {
    sys::unit_enabled(UPDATE_TIMER)
}

/// systemd keeps the timer's output in the journal.
pub fn scheduled_output() -> Res<()> {
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Releases
// ---------------------------------------------------------------------------------------------

/// How the release file for this machine ends in `SHA256SUMS`.
pub fn asset_suffix() -> Res<String> {
    match std::env::consts::ARCH {
        "x86_64" => Ok("-linux-amd64.tar.gz".into()),
        "aarch64" => Ok("-linux-arm64.tar.gz".into()),
        other => Err(format!("no Linux release is built for {other}")),
    }
}

/// Points `current` at `version`, in one rename.
pub fn point_current(version: &str) -> Res<()> {
    let current = current_link();
    let tmp = current.with_extension("sovrel-new");
    let _ = std::fs::remove_file(&tmp);
    std::os::unix::fs::symlink(format!("releases/{version}"), &tmp)
        .map_err(|e| format!("can't link {}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, &current).map_err(|e| format!("can't switch {}: {e}", current.display()))
}

pub fn extract(archive: &Path, into: &Path) -> Res<()> {
    sys::run(
        Command::new("tar")
            .args(["-xzf"])
            .arg(archive)
            .arg("--no-same-owner")
            .arg("-C")
            .arg(into),
    )
    .map(|_| ())
}

/// The owner and mode of an unpacked release.
pub fn settle(release: &Path) -> Res<()> {
    sys::set_owner(&release.to_string_lossy(), "root", "root")?;
    std::fs::set_permissions(release, std::os::unix::fs::PermissionsExt::from_mode(0o755))
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn port_from_url() {
        assert_eq!(
            port_in_url("postgresql:///sovrel?host=/run/postgresql&port=5433&user=sovrel_app"),
            Some(5433)
        );
        assert_eq!(
            port_in_url("postgresql:///sovrel?host=/run/postgresql"),
            None
        );
    }

    #[test]
    fn units_name_the_current_release() {
        assert!(update_service().contains("ExecStart=/opt/sovrel/current/sovrel update auto\n"));
        assert!(update_timer().contains("OnCalendar=hourly\n"));
    }
}
