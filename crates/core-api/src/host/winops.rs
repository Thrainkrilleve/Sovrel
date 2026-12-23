// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! Windows under [`super::ops`], [`super::update`] and [`super::release`]: where things are, the
//! services, the database, Task Scheduler and the release's folder. [`super::osunix`] is the same
//! for Linux.
//!
//! An administrator reaches the database as `sovrel_owner` with the password in
//! `credentials\backup\pgpass`, and as `postgres` only to swap whole databases in a restore.

use std::fs;
use std::io::{Read as _, Seek as _, SeekFrom, Write as _};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use sovrel_winsvc::{APP, BACKUP, CADDY, Start, TUNNEL};

use super::cmd::{self, Res};
use super::flow::Out;
use super::pgmove;
use super::win::{self, Pg};
use super::winrender as r;

pub use super::wincomp::{main as components_main, update_components};
pub use r::for_windows as words;

pub const PLATFORM: &str = "Windows";
pub const SOVREL: &str = "sovrel";
pub const AS_ADMIN: &str = "run it in an administrator PowerShell";
pub const EXE: &str = "sovrel.exe";
/// Where the backup job's log is.
pub const BACKUP_LOG: &str = "sovrel logs --backup";
/// What runs `update auto`.
pub const SCHEDULE: &str = r"an hourly scheduled task (Task Scheduler, \Sovrel\Update)";

/// Its name, for `sovrel doctor`.
pub const SCHEDULE_NAME: &str = r"the scheduled task \Sovrel\Update";

const TASK: &str = r"\Sovrel\Update";
const STOP_WAIT: Duration = Duration::from_secs(90);

pub fn is_admin() -> bool {
    win::is_admin()
}

pub fn env_file() -> PathBuf {
    win::env_path()
}

pub fn backup_env() -> PathBuf {
    win::backup_env_path()
}

/// A folder only Administrators and SYSTEM can read.
pub fn state_dir() -> PathBuf {
    win::root().join("state")
}

pub fn backups_dir() -> PathBuf {
    win::root().join("backups")
}

/// `C:\Program Files\Sovrel`.
fn prefix() -> PathBuf {
    win::programs()
        .map(|d| sovrel_winsvc::release_root(&d))
        .unwrap_or_default()
}

pub fn releases_dir() -> PathBuf {
    prefix().join("releases")
}

pub fn current_link() -> PathBuf {
    prefix().join("current")
}

pub fn free_bytes(path: &Path) -> Option<u64> {
    sovrel_winsvc::free_bytes(path)
}

/// Writes a file in [`state_dir`], whose permissions it gets: complete, or not at all.
pub fn write_private(path: &Path, content: &[u8]) -> Res<()> {
    let new = path.with_extension("new");
    fs::File::create(&new)
        .and_then(|mut f| f.write_all(content).and_then(|()| f.sync_all()))
        .and_then(|()| fs::rename(&new, path))
        .map_err(|e| format!("can't write {}: {e}", path.display()))
}

// ---------------------------------------------------------------------------------------------
// The database
// ---------------------------------------------------------------------------------------------

fn owner() -> Res<(u16, String)> {
    win::read(&win::pgpass_file())
        .and_then(|t| r::parse_pgpass(&t))
        .ok_or_else(|| format!("can't read {}", win::pgpass_file().display()))
}

pub fn pg_port() -> Res<u16> {
    owner().map(|(port, _)| port)
}

/// A PostgreSQL program of the installed major.
pub fn pg_tool(_port: u16, tool: &str) -> PathBuf {
    let exe = format!("{tool}.exe");
    pgmove::installed()
        .ok()
        .and_then(|(major, _)| Pg::find(major))
        .map_or_else(|| PathBuf::from(&exe), |pg| pg.bin.join(&exe))
}

/// Points a PostgreSQL program at the server on `port`, as `sovrel_owner`.
pub fn as_owner(cmd: &mut Command, port: u16) -> Res<()> {
    win::connect(cmd, port, r::OWNER_ROLE, &owner()?.1);
    Ok(())
}

/// The `postgres` user's password: made by setup for its own server, or given by the
/// administrator for one that was there before.
pub fn superuser_password() -> Res<String> {
    let given = win::cred("postgres", "existing-server-password");
    win::read(&win::superuser_file())
        .or_else(|| std::env::var(win::PG_PASSWORD_VAR).ok())
        .or_else(|| win::read(&given))
        .ok_or_else(|| {
            format!(
                "setup didn't install this PostgreSQL, so it doesn't know its postgres password, and putting a \
                 database back needs it. Give it in the environment variable {} for this run, or keep it in {} \
                 (only Administrators can read that folder), which automatic updates need",
                win::PG_PASSWORD_VAR,
                given.display()
            )
        })
}

/// A PostgreSQL program as the `postgres` superuser of the server on `port`.
pub fn as_superuser(port: u16, tool: &str) -> Res<Command> {
    let mut c = Command::new(pg_tool(port, tool));
    win::connect(&mut c, port, "postgres", &superuser_password()?);
    Ok(c)
}

/// Whether a restore could reach the superuser, asked before anything stops.
pub fn superuser_ready() -> Res<()> {
    let port = pg_port()?;
    cmd::run_with_input(
        as_superuser(port, "psql")?.args(["-X", "-q", "-d", "postgres"]),
        "SELECT 1;\n",
    )
    .map(|_| ())
    .map_err(|e| {
        format!("the postgres user can't sign in, and putting a database back needs it: {e}")
    })
}

pub fn owner_url(_port: u16) -> Res<String> {
    win::owner_url()
}

// ---------------------------------------------------------------------------------------------
// Sovrel's services
// ---------------------------------------------------------------------------------------------

/// The backup job, with the settings and credentials of the SovrelBackup service. It also copies
/// the backup off the server when that is set up.
pub fn run_backup() -> Res<()> {
    let bin = win::programs()?;
    let mut c = Command::new(bin.join(BACKUP.exe));
    c.arg("now");
    sovrel_winsvc::dress(&BACKUP, &bin, &mut c)?;
    cmd::run(&mut c).map(|_| ())
}

pub fn restart_app() -> Res<()> {
    sovrel_winsvc::set_start(APP.name, Start::Auto)?;
    sovrel_winsvc::stop(APP.name, STOP_WAIT)?;
    sovrel_winsvc::start(APP.name, Duration::from_secs(60))
}

/// Stops Sovrel until [`restart_app`]. Disabled, because the service manager may still be
/// waiting to restart one that crashed, and would do it in the middle of a restore.
pub fn stop_app() -> Res<()> {
    sovrel_winsvc::set_start(APP.name, Start::Disabled)?;
    sovrel_winsvc::stop(APP.name, STOP_WAIT)
}

/// How often Sovrel was found stopped by itself since [`restart_app`]. The service manager waits
/// 5 seconds before each of its first two restarts, so a crash is seen at least once.
#[derive(Default)]
pub struct Crashes(u32);

impl Crashes {
    pub fn count(&mut self) -> u32 {
        if !sovrel_winsvc::state(APP.name).is_some_and(|s| s.running) {
            self.0 += 1;
        }
        self.0 / 2
    }
}

pub fn app_log_tail() -> String {
    win::log_tail(APP.key)
}

/// Has `release`'s own `sovrel setup --units` put the folders, permissions and services as it
/// expects them, so they match the binary that runs them.
pub fn register(release: &str) -> Res<()> {
    let exe = super::release::dir(release).join(EXE);
    cmd::run(Command::new(exe).args(["setup", "--units"])).map(|_| ())
}

/// The backup service, once Sovrel is up on a new release: it runs a program of the release too.
pub fn restart_others() {
    let _ = win::restart(BACKUP.name);
}

pub fn services() -> Vec<(String, String)> {
    let pg = pgmove::installed()
        .ok()
        .and_then(|(major, _)| Pg::find(major))
        .map(|pg| pg.service);
    let mut v: Vec<(String, String)> = [APP.name, BACKUP.name, TUNNEL.name, CADDY.name]
        .into_iter()
        .map(str::to_string)
        .chain(pg)
        .filter_map(|name| {
            let s = sovrel_winsvc::state(&name)?;
            Some((name, if s.running { "running" } else { "stopped" }.into()))
        })
        .collect();
    if scheduled() {
        v.push(("Task Scheduler \\Sovrel\\Update".into(), "hourly".into()));
    }
    v
}

/// `sovrel logs`: the log files.
pub fn logs_main(args: &[String]) -> i32 {
    let mut follow = false;
    let mut lines = "200".to_string();
    let mut key = APP.key;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "-f" | "--follow" => follow = true,
            "-n" | "--lines" => lines = it.next().cloned().unwrap_or(lines),
            "--backup" => key = BACKUP.key,
            "--update" => key = "update",
            "--tunnel" => key = "tunnel",
            "--caddy" => key = "caddy",
            "-h" | "--help" => {
                println!(
                    "sovrel logs [-f] [-n LINES] [--backup | --update | --tunnel | --caddy]: the end of the newest file in {}",
                    win::root().join("logs").display()
                );
                return 0;
            }
            other => {
                eprintln!("sovrel logs: unknown option {other}");
                return 2;
            }
        }
    }
    let Ok(lines) = lines.parse::<usize>() else {
        eprintln!("sovrel logs: -n takes a number");
        return 2;
    };
    // The vendors' programs roll their own log files, in their own folders.
    let newest = || match key {
        "tunnel" => {
            Some(win::root().join("tunnel").join("cloudflared.log")).filter(|p| p.is_file())
        }
        "caddy" => {
            Some(win::root().join("caddy").join("data").join("caddy.log")).filter(|p| p.is_file())
        }
        _ => win::newest_log(key),
    };
    let Some(mut path) = newest() else {
        eprintln!("sovrel logs: no {key} log yet (or not for this user: {AS_ADMIN})");
        return 1;
    };
    let mut at = match show_end(&path, lines) {
        Ok(at) => at,
        Err(e) => {
            eprintln!("sovrel logs: {}: {e}", path.display());
            return 1;
        }
    };
    if !follow {
        return 0;
    }
    loop {
        std::thread::sleep(Duration::from_millis(500));
        at = show_from(&path, at).unwrap_or(at);
        // A new day, a new file.
        if let Some(next) = newest().filter(|p| *p != path) {
            path = next;
            at = show_from(&path, 0).unwrap_or(0);
        }
    }
}

/// Prints the last `lines` lines; where the file ended.
fn show_end(path: &Path, lines: usize) -> std::io::Result<u64> {
    let bytes = fs::read(path)?;
    let text = String::from_utf8_lossy(&bytes);
    let all: Vec<&str> = text.lines().collect();
    for l in &all[all.len().saturating_sub(lines)..] {
        println!("{l}");
    }
    Ok(bytes.len() as u64)
}

/// Prints what was added after `at`; where the file ends now.
fn show_from(path: &Path, at: u64) -> std::io::Result<u64> {
    let mut f = fs::File::open(path)?;
    let end = f.metadata()?.len();
    // Shorter than before: the program rolled it.
    f.seek(SeekFrom::Start(if end < at { 0 } else { at }))?;
    let mut bytes = Vec::new();
    f.read_to_end(&mut bytes)?;
    print!("{}", String::from_utf8_lossy(&bytes));
    let _ = std::io::stdout().flush();
    Ok(if end < at { 0 } else { at } + bytes.len() as u64)
}

// ---------------------------------------------------------------------------------------------
// The hourly update check
// ---------------------------------------------------------------------------------------------

fn schtasks() -> Command {
    Command::new(win::system32("schtasks.exe"))
}

pub fn scheduled() -> bool {
    cmd::ok(schtasks().args(["/Query", "/TN", TASK]))
}

/// Turns the hourly `sovrel update auto` on or off.
pub fn schedule(on: bool) -> Res<()> {
    if !on {
        if scheduled() {
            cmd::run(schtasks().args(["/Delete", "/TN", TASK, "/F"]))?;
        }
        return Ok(());
    }
    let xml = r::update_task(&current_link().join(EXE).display().to_string());
    // Task Scheduler reads UTF-16 with a byte order mark.
    let bytes: Vec<u8> = std::iter::once(0xfeff)
        .chain(xml.encode_utf16())
        .flat_map(u16::to_le_bytes)
        .collect();
    let file = state_dir().join("update-task.xml");
    write_private(&file, &bytes)?;
    let made = cmd::run(
        schtasks()
            .args(["/Create", "/TN", TASK, "/F", "/XML"])
            .arg(&file),
    );
    let _ = fs::remove_file(&file);
    made.map(|_| ())
}

/// A scheduled run has no window: its output goes to `logs\update-<day>.log`.
pub fn scheduled_output() -> Res<()> {
    sovrel_winsvc::log_to("update")
}

// ---------------------------------------------------------------------------------------------
// Releases
// ---------------------------------------------------------------------------------------------

/// How the release file for this machine ends in `SHA256SUMS`.
pub fn asset_suffix() -> Res<String> {
    match std::env::consts::ARCH {
        "x86_64" => Ok("-windows-x64.zip".into()),
        other => Err(format!("no Windows release is built for {other}")),
    }
}

/// Points the `current` junction at `version`.
pub fn point_current(version: &str) -> Res<()> {
    sovrel_winsvc::point_junction(&current_link(), &super::release::dir(version))
}

/// Unpacks a release. Every entry must stay inside `into`.
pub fn extract(archive: &Path, into: &Path) -> Res<()> {
    let bad = |e: &dyn std::fmt::Display| format!("{}: {e}", archive.display());
    let f = fs::File::open(archive).map_err(|e| bad(&e))?;
    let mut z = zip::ZipArchive::new(f).map_err(|e| bad(&e))?;
    for i in 0..z.len() {
        let mut entry = z.by_index(i).map_err(|e| bad(&e))?;
        let name = entry.name().map_err(|e| bad(&e))?.into_owned();
        let path = entry
            .enclosed_name()
            .filter(|_| !name.contains([':', '\\']))
            .ok_or_else(|| bad(&format!("the entry {name} is outside the release")))?;
        let to = into.join(path);
        if entry.is_dir() {
            fs::create_dir_all(&to).map_err(|e| bad(&e))?;
            continue;
        }
        if let Some(dir) = to.parent() {
            fs::create_dir_all(dir).map_err(|e| bad(&e))?;
        }
        let mut out = fs::File::create(&to).map_err(|e| bad(&e))?;
        std::io::copy(&mut entry, &mut out).map_err(|e| bad(&e))?;
    }
    Ok(())
}

/// The release was unpacked inside `releases\`, so it already has that folder's permissions:
/// anyone may read and run it, only administrators may write.
pub fn settle(_release: &Path) -> Res<()> {
    Ok(())
}

/// For the messages of [`super::wincomp`] and [`super::winpg`]: stops a server, or says why not.
pub fn stop_server(pg: &Pg) -> Res<()> {
    sovrel_winsvc::stop(&pg.service, Duration::from_secs(180))
}

pub fn start_server(pg: &Pg, out: &Out) -> Res<()> {
    if !sovrel_winsvc::state(&pg.service).is_some_and(|s| s.running) {
        out.say(format!("    starting {}", pg.service));
    }
    sovrel_winsvc::start(&pg.service, Duration::from_secs(180))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("sovrel-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn zip_with(path: &Path, name: &str) {
        let mut z = zip::ZipWriter::new(fs::File::create(path).unwrap());
        z.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        z.write_all(b"x").unwrap();
        z.finish().unwrap();
    }

    #[test]
    fn a_release_unpacks_inside_its_folder_only() {
        let d = folder("extract");
        let (zip, into) = (d.join("a.zip"), d.join("into"));
        zip_with(&zip, "sovrel-v1.0.0-windows-x64/licenses/age-LICENSE");
        extract(&zip, &into).unwrap();
        assert!(
            into.join(r"sovrel-v1.0.0-windows-x64\licenses\age-LICENSE")
                .is_file()
        );
        for bad in ["../x", "C:/x", "a/../../x", "a\\..\\..\\x", "a:stream"] {
            zip_with(&zip, bad);
            assert!(extract(&zip, &into).is_err(), "{bad}");
        }
        assert!(!d.join("x").exists());
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_log_is_followed() {
        let d = folder("logs");
        let f = d.join("sovrel.log");
        fs::write(&f, "one\ntwo\nthree\n").unwrap();
        let at = show_end(&f, 2).unwrap();
        assert_eq!(at, 14);
        fs::write(&f, "one\ntwo\nthree\nfour\n").unwrap();
        assert_eq!(show_from(&f, at).unwrap(), 19);
        fs::write(&f, "new\n").unwrap();
        assert_eq!(show_from(&f, 19).unwrap(), 4);
        fs::remove_dir_all(&d).unwrap();
    }
}
