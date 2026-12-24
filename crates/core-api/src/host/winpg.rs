// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! The PostgreSQL servers under `sovrel upgrade postgres` ([`super::pgmove`]) on Windows.
//! EnterpriseDB's installer puts each major in its own folder with its own service, so the new
//! major goes in beside the old one, on a spare port, and the switch swaps the two ports.
//!
//! There is one server per major, so a rollback copies into the kept one: its old copy of the
//! database is renamed to [`STALE`] first, and dropped only when the rollback is done.
//!
//! Only a server that setup installed is moved. One that was there before may serve other
//! programs, which would lose it.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use sovrel_setup::envfile;
use sovrel_winsvc::{BACKUP, Start};

use super::cmd::{self, Res};
use super::flow::Out;
use super::pgmove::{Run, fingerprint, save_run, sql};
use super::win::{self, Pg};
use super::winops::{start_server, stop_server, superuser_password};
use super::winrender as r;

/// The kept server's old copy of the database, while a rollback replaces it.
const STALE: &str = "sovrel_before_move";
/// A copy that may hold rows the old server lacks is kept under this name, never dropped.
const FAILED: &str = "sovrel_failed";

fn need(major: u32) -> Res<Pg> {
    Pg::find(major).ok_or_else(|| format!("PostgreSQL {major} isn't installed"))
}

/// Where EnterpriseDB's installer puts a major.
fn default_base(major: u32) -> PathBuf {
    std::env::var_os("ProgramFiles")
        .map_or_else(|| PathBuf::from(r"C:\Program Files"), PathBuf::from)
        .join("PostgreSQL")
        .join(major.to_string())
}

/// A PostgreSQL program of one major, as the `postgres` superuser of the server on `port`.
pub fn command(major: u32, port: u16, tool: &str) -> Res<Command> {
    Ok(need(major)?.command(tool, port, "postgres", &superuser_password()?))
}

fn databases(major: u32, port: u16) -> Res<Vec<String>> {
    Ok(sql(
        major,
        port,
        "postgres",
        "SELECT datname FROM pg_database WHERE NOT datistemplate ORDER BY 1;\n",
    )?
    .lines()
    .filter(|l| !l.is_empty())
    .map(str::to_string)
    .collect())
}

/// Before anything stops: the target can be had, Sovrel's server is setup's own and holds
/// nothing else, and no earlier copy is in the way.
pub fn preflight(from: u32, to: u32, port: u16, rollback: bool) -> Res<()> {
    if !win::superuser_file().is_file() {
        return Err(
            "setup didn't install this PostgreSQL, so other programs may use it. Move it to another \
             major yourself, with its own tools"
                .into(),
        );
    }
    let pg = need(from)?;
    if pg.port != port || !sovrel_winsvc::state(&pg.service).is_some_and(|s| s.running) {
        return Err(format!(
            "{} isn't running on port {port}, where Sovrel's database is",
            pg.service
        ));
    }
    let others: Vec<String> = databases(from, port)?
        .into_iter()
        .filter(|d| d != "postgres" && d != r::DB)
        .collect();
    if !others.is_empty() {
        return Err(format!(
            "this PostgreSQL also holds other databases, which wouldn't move: {}",
            others.join(", ")
        ));
    }
    if rollback {
        need(to)?;
        return Ok(());
    }
    win::postgresql(to).ok_or_else(|| format!("this release can't install PostgreSQL {to}"))?;
    if Pg::find(to).is_some() || default_base(to).join("data").exists() {
        return Err(format!(
            "PostgreSQL {to} is already on this machine ({}), perhaps left from an earlier move that was \
             undone. Check that nothing needs it, uninstall it in Windows Settings > Apps and remove its folder",
            default_base(to).display()
        ));
    }
    Ok(())
}

/// The backup service, stopped; its name when it was running. The hourly update check stays: it
/// goes no further while a move is unfinished.
pub fn stop_jobs() -> Res<Vec<String>> {
    if !sovrel_winsvc::state(BACKUP.name).is_some_and(|s| s.running) {
        return Ok(Vec::new());
    }
    sovrel_winsvc::stop(BACKUP.name, Duration::from_secs(90))?;
    Ok(vec![BACKUP.name.into()])
}

pub fn start_jobs(jobs: &[String]) -> Res<()> {
    for j in jobs {
        sovrel_winsvc::start(j, Duration::from_secs(60))?;
    }
    Ok(())
}

/// Writes the server's own settings file, and where the registry says its port is (EnterpriseDB's
/// installer, `sovrel doctor` and [`Pg::find`] read it there). The server must be stopped.
fn set_port(pg: &Pg, port: u16) -> Res<()> {
    let file = pg.data.join("postgresql.auto.conf");
    let text = std::fs::read_to_string(&file).unwrap_or_default();
    let text = r::auto_conf(
        &text,
        &[
            ("listen_addresses", "127.0.0.1"),
            ("port", &port.to_string()),
        ],
    );
    win::write(&file, &text)?;
    cmd::run(
        Command::new(win::system32("reg.exe"))
            .arg("add")
            .arg(format!(r"HKLM\SOFTWARE\PostgreSQL\Services\{}", pg.service))
            .args(["/v", "Port", "/t", "REG_DWORD", "/d"])
            .arg(port.to_string())
            .args(["/f", "/reg:64"]),
    )
    .map(|_| ())
}

/// The target server on a spare port, ready for the copy.
pub fn prepare(run: &mut Run, out: &Out) -> Res<()> {
    if run.rollback {
        let pg = need(run.to)?;
        run.spare = pg.port;
        save_run(run)?;
        sovrel_winsvc::set_start(&pg.service, Start::Manual)?;
        start_server(&pg, out)?;
        return set_stale_aside(run);
    }
    let installer = win::postgresql(run.to)
        .ok_or("no installer for that major")?
        .fetch(out)?;
    run.spare = win::free_pg_port()?;
    save_run(run)?;
    let password = superuser_password()?;
    let pg = win::run_installer(&installer, run.to, run.spare, &password, out)?;
    // The installer listens on every address and starts with Windows. Not this one, yet.
    stop_server(&pg)?;
    set_port(&pg, run.spare)?;
    sovrel_winsvc::set_start(&pg.service, Start::Manual)?;
    start_server(&pg, out)?;
    // LocalService may not reach a folder the installer locked down.
    sovrel_winsvc::grant_backup_rx(&pg.bin)?;
    let (app, owner) = win::stored_passwords().ok_or("can't read the roles' passwords")?;
    sql(
        run.to,
        run.spare,
        "postgres",
        &r::only_roles_sql(&owner, &app),
    )
    .map(|_| ())
}

/// The kept server's old copy under another name, so the fresh one can have its own.
fn set_stale_aside(run: &Run) -> Res<()> {
    let have = databases(run.to, run.spare)?;
    let has = |n: &str| have.iter().any(|d| d == n);
    if !has(r::DB) {
        return Ok(());
    }
    let text = if has(STALE) {
        // An interrupted copy; the old one is already aside.
        format!("DROP DATABASE {} WITH (FORCE);\n", r::DB)
    } else {
        format!("ALTER DATABASE {} RENAME TO {STALE};\n", r::DB)
    };
    sql(run.to, run.spare, "postgres", &text).map(|_| ())
}

/// The kept server as it was before the rollback: its old copy back, the fresh one dropped or
/// kept as `keep_as`.
fn put_stale_back(run: &Run, keep_as: Option<&str>) -> Res<()> {
    let have = databases(run.to, run.spare)?;
    let has = |n: &str| have.iter().any(|d| d == n);
    if !has(STALE) {
        return Ok(());
    }
    let mut text = String::new();
    if has(r::DB) {
        match keep_as {
            Some(name) if has(name) => {
                return Err(format!(
                    "it may hold rows the database lacks, and a database {name} is already there"
                ));
            }
            Some(name) => text.push_str(&format!("ALTER DATABASE {} RENAME TO {name};\n", r::DB)),
            None => text.push_str(&format!("DROP DATABASE {} WITH (FORCE);\n", r::DB)),
        }
    }
    text.push_str(&format!("ALTER DATABASE {STALE} RENAME TO {};\n", r::DB));
    sql(run.to, run.spare, "postgres", &text).map(|_| ())
}

/// Sovrel's database from the old server, as plain SQL in `run.dump`. `pg_dump` writes the file
/// itself: through a pipe, Windows would change its line ends.
pub fn dump(run: &Run, dumper: u32) -> Res<()> {
    cmd::run(
        command(dumper, run.port, "pg_dump")?
            .args(["--create", "-Fp", "-d", r::DB, "-f"])
            .arg(&run.dump),
    )
    .map(|_| ())
}

/// Runs the dump on the new server, from its file for the same reason.
pub fn load(run: &Run, text: &str) -> Res<()> {
    win::write(Path::new(&run.dump), text)?;
    cmd::run(
        command(run.to, run.spare, "psql")?
            .args(["-X", "-q", "-v", "ON_ERROR_STOP=1", "-d", "postgres", "-f"])
            .arg(&run.dump),
    )
    .map(|_| ())
}

/// Swaps the ports: the new server gets Sovrel's and starts with Windows, the old one gets the
/// spare one, stopped, started only by hand.
pub fn swap(run: &Run, out: &Out) -> Res<()> {
    let (old, new) = (need(run.from)?, need(run.to)?);
    stop_server(&old)?;
    stop_server(&new)?;
    set_port(&old, run.spare)?;
    sovrel_winsvc::set_start(&old.service, Start::Manual)?;
    set_port(&new, run.port)?;
    sovrel_winsvc::set_start(&new.service, Start::Auto)?;
    start_server(&new, out)
}

/// The old server back on Sovrel's port and running, the copy stopped on the spare port.
pub fn put_back(run: &Run) -> Res<Option<&'static str>> {
    let new = Pg::find(run.to);
    if let Some(new) = &new {
        stop_server(new)?;
        set_port(new, run.spare)?;
        sovrel_winsvc::set_start(&new.service, Start::Manual)?;
    }
    let old = need(run.from)?;
    stop_server(&old)?;
    set_port(&old, run.port)?;
    sovrel_winsvc::set_start(&old.service, Start::Auto)?;
    start_server(&old, &Out::default())?;
    Ok(new.map(|_| r::DB))
}

/// Sovrel's settings: the major in `sovrel.env`, and where the backup finds `pg_dump`.
pub fn set_installed_major(major: u32) -> Res<()> {
    let bin = need(major)?.bin.display().to_string();
    for (path, key, value) in [
        (win::env_path(), r::KEY_PG_MAJOR, major.to_string()),
        (win::backup_env_path(), "SOVREL_PATH", bin),
    ] {
        let text = std::fs::read_to_string(&path)
            .map_err(|e| format!("can't read {}: {e}", path.display()))?;
        win::write(&path, &envfile::set(&text, key, &value))?;
    }
    Ok(())
}

/// The copy after a switch was undone: compared with the old server, then dropped, kept or set
/// aside.
pub fn settle_copy(run: &Run, _name: &str, out: &Out) -> Res<()> {
    let new = need(run.to)?;
    start_server(&new, out)?;
    let same = match (
        fingerprint(run.from, run.port),
        fingerprint(run.to, run.spare),
    ) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    };
    if !run.rollback {
        if same {
            return remove(run.to, out);
        }
        stop_server(&new)?;
        out.say(format!(
            "    the PostgreSQL {} copy may hold rows written after the switch; it is kept, stopped, as {} (port {})",
            run.to, new.service, run.spare
        ));
        return Ok(());
    }
    if same {
        // As good as the old copy, and newer.
        drop_stale(run.to, run.spare)?;
    } else {
        put_stale_back(run, Some(FAILED))?;
        out.say(format!(
            "    the fresh copy may hold rows written after the switch; it is kept in PostgreSQL {} as the database {FAILED}",
            run.to
        ));
    }
    stop_server(&new)
}

fn drop_stale(major: u32, port: u16) -> Res<()> {
    sql(
        major,
        port,
        "postgres",
        &format!("DROP DATABASE IF EXISTS {STALE} WITH (FORCE);\n"),
    )
    .map(|_| ())
}

pub fn stop_copy(run: &Run, _name: &str) {
    if let Some(pg) = Pg::find(run.to) {
        let _ = stop_server(&pg);
    }
}

pub fn copy_name(major: u32, _name: &str) -> String {
    Pg::find(major).map_or_else(|| format!("PostgreSQL {major}"), |pg| pg.service)
}

/// The kept server is never replaced here, only its database.
pub fn kept_is_gone(_run: &Run) -> bool {
    false
}

/// After a switch that held: the copy a rollback replaced goes.
pub fn finished(run: &Run, out: &Out) {
    if run.rollback
        && let Err(e) = drop_stale(run.to, run.port)
    {
        out.say(format!(
            "    warning: the replaced copy is still there, as the database {STALE}: {e}"
        ));
    }
}

/// Stops before the switch: the new server goes (or the kept one is as it was), and the old one
/// runs, as it was.
pub fn drop_copy(run: &Run, out: &Out) -> Res<()> {
    // Without a spare port yet, nothing was made.
    if run.spare != 0 {
        if run.rollback {
            let pg = need(run.to)?;
            start_server(&pg, out)?;
            put_stale_back(run, None)?;
            stop_server(&pg)?;
        } else {
            remove(run.to, out)?;
        }
    }
    start_server(&need(run.from)?, out)
}

/// Uninstalls one major and deletes its data.
pub fn remove(major: u32, out: &Out) -> Res<()> {
    let found = Pg::find(major);
    let base = found
        .as_ref()
        .and_then(|pg| pg.bin.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| default_base(major));
    let data = found
        .as_ref()
        .map_or_else(|| base.join("data"), |pg| pg.data.clone());
    if let Some(pg) = &found {
        out.say(format!("    uninstalling PostgreSQL {major}"));
        stop_server(pg)?;
        let mut uninstaller = Command::new(base.join("uninstall-postgresql.exe"));
        uninstaller.args(["--mode", "unattended", "--unattendedmodeui", "none"]);
        win::as_this_account(&mut uninstaller);
        cmd::run(&mut uninstaller)?;
        // The uninstaller may hand over to a copy of itself and return at once.
        let deadline = Instant::now() + Duration::from_secs(180);
        while sovrel_winsvc::state(&pg.service).is_some() || Pg::find(major).is_some() {
            if Instant::now() > deadline {
                return Err(format!(
                    "PostgreSQL {major}'s uninstaller didn't finish; remove it in Windows Settings > Apps"
                ));
            }
            std::thread::sleep(Duration::from_secs(1));
        }
    }
    // It leaves the data. Only what is surely that major's is deleted.
    let version = std::fs::read_to_string(data.join("PG_VERSION")).unwrap_or_default();
    if version.trim() == major.to_string() {
        delete(&data)?;
    }
    if base.file_name().is_some_and(|n| *n == *major.to_string()) && base != data {
        delete(&base)?;
    }
    Ok(())
}

/// Deletes a folder; for a moment after a program ends, Windows may still hold its files.
fn delete(dir: &Path) -> Res<()> {
    for _ in 0..30 {
        if !dir.exists() || std::fs::remove_dir_all(dir).is_ok() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_secs(1));
    }
    std::fs::remove_dir_all(dir).map_err(|e| format!("can't delete {}: {e}", dir.display()))
}

/// Free space where the data goes, and that place.
pub fn free_for_data() -> (u64, String) {
    let place = default_base(0)
        .ancestors()
        .find(|p| p.is_dir())
        .map(Path::to_path_buf)
        .unwrap_or_default();
    (
        sovrel_winsvc::free_bytes(&place).unwrap_or(0),
        place.display().to_string(),
    )
}

pub fn data_size(major: u32) -> u64 {
    Pg::find(major).map_or(0, |pg| folder_size(&pg.data))
}

fn folder_size(dir: &Path) -> u64 {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| match e.metadata() {
            Ok(m) if m.is_dir() => folder_size(&e.path()),
            Ok(m) => m.len(),
            Err(_) => 0,
        })
        .sum()
}

/// Where an admin's own settings go.
pub fn conf(major: u32) -> String {
    Pg::find(major)
        .map_or_else(|| default_base(major).join("data"), |pg| pg.data)
        .join("postgresql.conf")
        .display()
        .to_string()
}

/// What the plan says is installed.
pub fn package(major: u32) -> String {
    win::postgresql(major).map_or_else(|| format!("PostgreSQL {major}"), win::Download::plan)
}

/// How to reach the database as the superuser.
pub fn psql_hint(port: u16) -> String {
    format!(
        "psql -h 127.0.0.1 -p {port} -U postgres (its password: {})",
        win::superuser_file().display()
    )
}
