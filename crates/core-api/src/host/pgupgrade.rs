// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! The PostgreSQL servers under `sovrel upgrade postgres` ([`super::pgmove`]) on Linux: Debian's
//! clusters, through its `pg_*cluster` tools. The new cluster is `<to>/upgrade` on a spare port
//! until the switch, when it takes the name `<to>/main` and Sovrel's port.

use std::process::{Command, Stdio};

use super::flow::Out;
use super::pgmove::{Run, fingerprint, kept, save_kept, save_run, sql};
use super::render as r;
use super::sys::{self, Res};

/// The new cluster's name until it takes over `main`.
const NEW: &str = "upgrade";
/// The name a copy that may hold rows the old cluster lacks is kept under, never dropped.
const FAILED: &str = "failed";
const TIMERS: [&str; 2] = ["sovrel-backup.timer", "sovrel-update.timer"];

fn bin(major: u32, tool: &str) -> String {
    format!("/usr/lib/postgresql/{major}/bin/{tool}")
}

#[derive(Debug, Clone, PartialEq)]
struct Cluster {
    major: u32,
    name: String,
    port: u16,
    online: bool,
}

fn clusters() -> Vec<Cluster> {
    sys::run(Command::new("pg_lsclusters").arg("--no-header"))
        .map(|out| parse_clusters(&out))
        .unwrap_or_default()
}

fn parse_clusters(out: &str) -> Vec<Cluster> {
    out.lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            Some(Cluster {
                major: f.first()?.parse().ok()?,
                name: f.get(1)?.to_string(),
                port: f.get(2)?.parse().ok()?,
                online: f.get(3)?.starts_with("online"),
            })
        })
        .collect()
}

fn find(major: u32, name: &str) -> Option<Cluster> {
    clusters()
        .into_iter()
        .find(|c| c.major == major && c.name == name)
}

/// A port no cluster uses and nothing listens on.
fn spare_port(taken: &[u16]) -> Res<u16> {
    let used: Vec<u16> = clusters().iter().map(|c| c.port).collect();
    (5433..5600)
        .find(|p| {
            !used.contains(p)
                && !taken.contains(p)
                && !sys::exists(&format!("/run/postgresql/.s.PGSQL.{p}"))
                && sys::port_free("127.0.0.1", *p)
        })
        .ok_or_else(|| "no free port between 5433 and 5599 for the new cluster".into())
}

fn dir_size(path: &str) -> u64 {
    sys::run(Command::new("du").args(["-sb", path]))
        .ok()
        .and_then(|o| o.split_whitespace().next()?.parse().ok())
        .unwrap_or(0)
}

// ---------------------------------------------------------------------------------------------
// Steps
// ---------------------------------------------------------------------------------------------

fn set_start(major: u32, name: &str, how: &str) -> Res<()> {
    sys::write_file(
        &format!("/etc/postgresql/{major}/{name}/start.conf"),
        format!("{how}\n").as_bytes(),
        "postgres",
        "postgres",
        0o644,
        true,
    )
    .map(|_| ())
}

fn set_port(major: u32, name: &str, port: u16) -> Res<()> {
    sys::run(Command::new("pg_conftool").args([
        &major.to_string(),
        name,
        "set",
        "port",
        &port.to_string(),
    ]))
    .map(|_| ())
}

fn ctl(major: u32, name: &str, action: &str) -> Res<()> {
    sys::run(Command::new("pg_ctlcluster").args([&major.to_string(), name, action])).map(|_| ())
}

fn drop_cluster(major: u32, name: &str) -> Res<()> {
    sys::run(Command::new("pg_dropcluster").args([&major.to_string(), name, "--stop"])).map(|_| ())
}

/// Sovrel's settings: the major in `sovrel.env`, and the unit files that name it.
pub fn set_installed_major(major: u32) -> Res<()> {
    let text = std::fs::read_to_string(r::ENV_FILE)
        .map_err(|e| format!("can't read {}: {e}", r::ENV_FILE))?;
    let text = sovrel_setup::envfile::set(&text, r::KEY_PG_MAJOR, &major.to_string());
    sys::write_file(r::ENV_FILE, text.as_bytes(), "root", r::USER, 0o640, true)?;
    super::setup::write_units().map(|_| ())
}

/// Installs the target's packages. Debian creates a `<to>/main` cluster when a server package
/// is installed; one made just now holds nothing and is dropped.
fn packages(to: u32, out: &Out) -> Res<()> {
    let had_main = find(to, "main").is_some();
    if !sys::package_installed(&format!("postgresql-{to}"))
        || !sys::package_installed(&format!("postgresql-client-{to}"))
    {
        out.say(format!("    installing PostgreSQL {to}"));
        sys::apt(&[
            "install",
            "--no-install-recommends",
            &format!("postgresql-{to}"),
            &format!("postgresql-client-{to}"),
        ])?;
    }
    if !had_main && let Some(c) = find(to, "main") {
        let has_db = c.online
            && sql(
                to,
                c.port,
                "postgres",
                &format!("SELECT 1 FROM pg_database WHERE datname = '{}';\n", r::DB),
            )
            .is_ok_and(|o| !o.trim().is_empty());
        if has_db {
            return Err(format!(
                "a cluster {to}/main with a sovrel database appeared; nothing was changed"
            ));
        }
        out.say(format!(
            "    dropping the empty cluster {to}/main the package made"
        ));
        drop_cluster(to, "main")?;
    }
    Ok(())
}

/// The new cluster `<to>/upgrade` on `spare`, set up like setup sets up `main`, with the old
/// cluster's `conf.d` files (Debian's place for local settings).
fn new_cluster(from: u32, to: u32, spare: u16, out: &Out) -> Res<()> {
    if find(to, NEW).is_some() {
        drop_cluster(to, NEW)?;
    }
    out.say(format!(
        "    creating the cluster {to}/{NEW} on port {spare}"
    ));
    sys::run(Command::new("pg_createcluster").args([
        &to.to_string(),
        NEW,
        "--port",
        &spare.to_string(),
        "--start-conf",
        "manual",
    ]))?;
    sys::run(Command::new("pg_conftool").args([
        &to.to_string(),
        NEW,
        "set",
        "listen_addresses",
        "",
    ]))?;
    let conf = format!("/etc/postgresql/{to}/{NEW}");
    for (file, block, top) in [
        ("pg_ident.conf", r::pg_ident(), false),
        ("pg_hba.conf", r::pg_hba(), true),
    ] {
        let path = format!("{conf}/{file}");
        let text = std::fs::read_to_string(&path).map_err(|e| format!("can't read {path}: {e}"))?;
        sys::write_file(
            &path,
            r::with_block(&text, &block, top).as_bytes(),
            "postgres",
            "postgres",
            0o640,
            true,
        )?;
    }
    let local = format!("/etc/postgresql/{from}/main/conf.d");
    for entry in std::fs::read_dir(&local).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.ends_with(".conf") {
            continue;
        }
        let text = std::fs::read(entry.path()).map_err(|e| format!("{local}/{name}: {e}"))?;
        sys::write_file(
            &format!("{conf}/conf.d/{name}"),
            &text,
            "postgres",
            "postgres",
            0o644,
            true,
        )?;
        out.say(format!("    carried over {local}/{name}"));
    }
    ctl(to, NEW, "start")?;
    sql(
        to,
        spare,
        "postgres",
        &format!(
            "CREATE ROLE {} LOGIN;\nCREATE ROLE {} LOGIN;\n",
            r::OWNER_ROLE,
            r::APP_ROLE
        ),
    )?;
    Ok(())
}

/// Swaps the clusters: the new one becomes `<to>/main` on Sovrel's port, the old one moves to the
/// spare port, stopped, started only by hand.
pub fn swap(run: &Run, out: &Out) -> Res<()> {
    if find(run.from, "main").is_some_and(|c| c.online) {
        ctl(run.from, "main", "stop")?;
    }
    if let Some(new) = find(run.to, NEW) {
        if new.online {
            ctl(run.to, NEW, "stop")?;
        }
        if find(run.to, "main").is_some() {
            // Only on a rollback: the stale copy kept by the upgrade, replaced by fresh data.
            drop_cluster(run.to, "main")?;
        }
        rename(run.to, NEW, "main", out)?;
    }
    set_port(run.from, "main", run.spare)?;
    set_start(run.from, "main", "manual")?;
    set_port(run.to, "main", run.port)?;
    set_start(run.to, "main", "auto")?;
    sys::systemctl(&["daemon-reload"])?;
    let _ = sys::systemctl(&["disable", &format!("postgresql@{}-main", run.from)]);
    sys::systemctl(&["enable", "--now", &format!("postgresql@{}-main", run.to)]).map(|_| ())
}

/// The old cluster back on Sovrel's port and running, the copy stopped on the spare port. The
/// copy's name, when there is one.
pub fn put_back(run: &Run) -> Res<Option<&'static str>> {
    // Before the rename the copy is `<to>/upgrade` (and a `<to>/main` is the stale kept one of a
    // rollback); after it, the copy is `<to>/main`.
    let copy = [NEW, "main"]
        .into_iter()
        .find(|n| find(run.to, n).is_some());
    if let Some(n) = copy {
        if find(run.to, n).is_some_and(|c| c.online) {
            ctl(run.to, n, "stop")?;
        }
        set_port(run.to, n, run.spare)?;
        set_start(run.to, n, "manual")?;
    }
    set_port(run.from, "main", run.port)?;
    set_start(run.from, "main", "auto")?;
    sys::systemctl(&["daemon-reload"])?;
    let _ = sys::systemctl(&["disable", &format!("postgresql@{}-main", run.to)]);
    sys::systemctl(&["enable", "--now", &format!("postgresql@{}-main", run.from)])?;
    Ok(copy)
}

pub fn stop_copy(run: &Run, name: &str) {
    let _ = ctl(run.to, name, "stop");
}

pub fn copy_name(major: u32, name: &str) -> String {
    format!("the cluster {major}/{name}")
}

/// Whether an undone rollback left no cluster to go back to: the kept one was replaced.
pub fn kept_is_gone(run: &Run) -> bool {
    find(run.to, "main").is_none()
}

/// The switch is final: nothing is left to tidy here.
pub fn finished(_run: &Run, _out: &Out) {}

/// Stops before the switch: the new cluster goes, the old one runs, as it was.
pub fn drop_copy(run: &Run, out: &Out) -> Res<()> {
    if find(run.to, NEW).is_some() {
        out.say(format!("    dropping the cluster {}/{NEW}", run.to));
        drop_cluster(run.to, NEW)?;
    }
    if !find(run.from, "main").is_some_and(|c| c.online) {
        ctl(run.from, "main", "start")?;
    }
    Ok(())
}

/// Removes the kept cluster, and its packages when nothing else uses them.
pub fn remove(major: u32, out: &Out) -> Res<()> {
    if find(major, "main").is_some() {
        drop_cluster(major, "main")?;
    }
    set_aside(major, "main", out)?;
    if clusters().iter().all(|c| c.major != major) {
        let _ = sys::apt(&[
            "remove",
            &format!("postgresql-{major}"),
            &format!("postgresql-client-{major}"),
        ]);
    }
    Ok(())
}

/// Before anything stops: the target can be had, Sovrel's cluster is the running one, and no
/// earlier copy is in the way.
pub fn preflight(from: u32, to: u32, port: u16, rollback: bool) -> Res<()> {
    if !rollback && !available(to) {
        return Err(format!(
            "postgresql-{to} isn't in the configured package repositories (apt update first?)"
        ));
    }
    if !find(from, "main").is_some_and(|c| c.online && c.port == port) {
        return Err(format!(
            "the cluster {from}/main isn't running on port {port}, where DATABASE_URL points"
        ));
    }
    if find(to, FAILED).is_some() {
        return Err(format!(
            "a cluster {to}/{FAILED} is left from an earlier move that was undone. Check it, \
             then drop it: sudo pg_dropcluster {to} {FAILED}"
        ));
    }
    Ok(())
}

/// Installs the target and makes the empty cluster the copy goes into.
pub fn prepare(run: &mut Run, out: &Out) -> Res<()> {
    packages(run.to, out)?;
    run.spare = spare_port(&[run.port])?;
    save_run(run)?;
    new_cluster(run.from, run.to, run.spare, out)
}

/// The timers that run beside Sovrel, stopped; the ones that were running.
pub fn stop_jobs() -> Res<Vec<String>> {
    let timers: Vec<String> = TIMERS
        .iter()
        .filter(|t| sys::unit_active(t))
        .map(|t| t.to_string())
        .collect();
    for t in &timers {
        sys::systemctl(&["stop", t])?;
    }
    Ok(timers)
}

pub fn start_jobs(jobs: &[String]) -> Res<()> {
    for t in jobs {
        sys::systemctl(&["start", t])?;
    }
    Ok(())
}

/// A PostgreSQL program of one major, as the `postgres` superuser of the cluster on `port`.
pub fn command(major: u32, port: u16, tool: &str) -> Res<Command> {
    let mut c = Command::new("runuser");
    c.args(["-u", "postgres", "--"])
        .arg(bin(major, tool))
        .args(["-h", "/run/postgresql", "-p"])
        .arg(port.to_string());
    Ok(c)
}

/// Sovrel's database from the old cluster, as plain SQL in `run.dump`.
pub fn dump(run: &Run, dumper: u32) -> Res<()> {
    let file = std::fs::File::create(&run.dump).map_err(|e| format!("{}: {e}", run.dump))?;
    sys::write_file(&run.dump, b"", "root", "root", 0o600, false)?;
    let dumped = command(dumper, run.port, "pg_dump")?
        .args(["--create", "-Fp", "-d", r::DB])
        .stdin(Stdio::null())
        .stdout(file)
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("pg_dump: {e}"))?;
    if !dumped.status.success() {
        return Err(format!(
            "pg_dump failed: {}",
            String::from_utf8_lossy(&dumped.stderr).trim()
        ));
    }
    Ok(())
}

/// Runs the dump on the new cluster.
pub fn load(run: &Run, text: &str) -> Res<()> {
    sys::run_with_input(
        command(run.to, run.spare, "psql")?.args([
            "-X",
            "-q",
            "-v",
            "ON_ERROR_STOP=1",
            "-d",
            "postgres",
        ]),
        text,
    )
    .map(|_| ())
}

/// Free space where the data goes, and that place.
pub fn free_for_data() -> (u64, String) {
    let place = "/var/lib/postgresql";
    (sys::free_bytes(place).unwrap_or(0), place.into())
}

pub fn data_size(major: u32) -> u64 {
    dir_size(&format!("/var/lib/postgresql/{major}/main"))
}

/// Where an admin's own settings go.
pub fn conf(major: u32) -> String {
    format!("/etc/postgresql/{major}/main/conf.d/")
}

/// What the plan says is installed.
pub fn package(major: u32) -> String {
    format!("postgresql-{major} (from the PostgreSQL repository)")
}

/// How to reach the database as the superuser.
pub fn psql_hint(port: u16) -> String {
    format!("sudo -u postgres psql -p {port}")
}

/// The copy `<to>/<name>` after a revert: compared with the old cluster, then dropped, kept or
/// set aside.
pub fn settle_copy(run: &Run, name: &str, out: &Out) -> Res<()> {
    if !find(run.to, name).is_some_and(|c| c.online) {
        ctl(run.to, name, "start")?;
    }
    let same = match (
        fingerprint(run.from, run.port),
        fingerprint(run.to, run.spare),
    ) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    };
    if same && run.rollback {
        if name == NEW && find(run.to, "main").is_some() {
            return drop_cluster(run.to, NEW);
        }
        ctl(run.to, name, "stop")?;
        if name == NEW {
            rename(run.to, NEW, "main", out)?;
        }
        if let Some(mut k) = kept() {
            k.port = run.spare;
            save_kept(&k)?;
        }
        return Ok(());
    }
    if same {
        return drop_cluster(run.to, name);
    }
    ctl(run.to, name, "stop")?;
    if find(run.to, FAILED).is_some() {
        return Err(format!(
            "it may hold rows the database lacks, and a cluster {}/{FAILED} is already there",
            run.to
        ));
    }
    rename(run.to, name, FAILED, out)?;
    out.say(format!(
        "    the PostgreSQL {} copy may hold rows written after the switch; it is kept, stopped, \
         as the cluster {}/{FAILED} (port {})",
        run.to, run.to, run.spare
    ));
    Ok(())
}

/// `pg_renamecluster`, after moving aside what a dropped cluster of the target name left behind
/// (`pg_dropcluster` keeps files it didn't make, such as an admin's `conf.d` files).
fn rename(major: u32, from: &str, to: &str, out: &Out) -> Res<()> {
    set_aside(major, to, out)?;
    sys::run(Command::new("pg_renamecluster").args([&major.to_string(), from, to])).map(|_| ())
}

/// Moves `/etc/postgresql/<major>/<name>` and its data folder aside when no cluster owns them.
fn set_aside(major: u32, name: &str, out: &Out) -> Res<()> {
    if find(major, name).is_some() {
        return Ok(());
    }
    let stamp = sovrel_setup::updates::now_utc().replace(':', "");
    for dir in [
        format!("/etc/postgresql/{major}/{name}"),
        format!("/var/lib/postgresql/{major}/{name}"),
    ] {
        if sys::exists(&dir) {
            let aside = format!("{dir}.left-{stamp}");
            std::fs::rename(&dir, &aside).map_err(|e| format!("can't move {dir} aside: {e}"))?;
            out.say(format!("    moved what was left in {dir} to {aside}"));
        }
    }
    Ok(())
}

/// The newest supported major the PostgreSQL repository offers for this host.
fn available(major: u32) -> bool {
    sys::run(Command::new("apt-cache").args(["policy", &format!("postgresql-{major}")])).is_ok_and(
        |o| {
            o.lines()
                .any(|l| l.trim_start().starts_with("Candidate:") && !l.contains("(none)"))
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_clusters() {
        let c = parse_clusters(
            "18  main    5432 online postgres /var/lib/postgresql/18/main /var/log/x.log\n\
             19  upgrade 5433 down   postgres /var/lib/postgresql/19/upgrade /var/log/y.log\n\
             garbage\n",
        );
        assert_eq!(c.len(), 2);
        assert_eq!(
            c[0],
            Cluster {
                major: 18,
                name: "main".into(),
                port: 5432,
                online: true
            }
        );
        assert!(!c[1].online);
        assert_eq!(c[1].name, "upgrade");
    }
}
