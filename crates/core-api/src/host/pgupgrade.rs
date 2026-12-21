// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! `sovrel upgrade postgres` (docs/design/bare-metal.md, "Major upgrades"): moves a Linux
//! install's database to another PostgreSQL major, up or back down, without losing a row.
//!
//! The rule: no step may lose a committed row, and every failure leaves a working database
//! behind. One path does both directions:
//!
//! 1. Checks (target available, disk, nothing else running), then Sovrel and its timers stop.
//! 2. A backup, as always.
//! 3. A new cluster `<to>/upgrade` on a spare port gets the database from a plain `pg_dump`.
//! 4. Every table's row count and row hashes, the sequences, roles, grants and settings must match
//!    between the two clusters. One difference and the new cluster is dropped; Sovrel starts on
//!    the old one, unchanged.
//! 5. The switch: the new cluster takes the old one's name and port; the old one moves to the
//!    spare port, stopped and set to manual start. Sovrel starts on the new one; if it isn't
//!    healthy, the switch is undone.
//! 6. The old cluster is kept until `--forget-old`. `--rollback` moves back the same way, from
//!    the current data, so nothing written since the upgrade is lost.
//!
//! An interrupted run is recorded in [`RUN`]; other `sovrel` commands that change the install
//! refuse to go on until `--resume` or `--abort`. Before the switch, the old cluster is never
//! changed, so `--abort` always ends on it.

use std::io::{BufRead as _, IsTerminal as _, Write as _};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::ops;
use super::render as r;
use super::setup::Out;
use super::sys::{self, Res};

pub const HELP: &str = "\
sovrel upgrade postgres: move the database to another PostgreSQL major version.

  sudo sovrel upgrade postgres [MAJOR]     to MAJOR (default: the newest Sovrel supports)
  sudo sovrel upgrade postgres --check     show what it would do; change nothing
  sudo sovrel upgrade postgres --rollback  back to the version kept after the last upgrade
  sudo sovrel upgrade postgres --forget-old
                                           remove the kept old version and its data
  sudo sovrel upgrade postgres --resume    finish a run that was interrupted
  sudo sovrel upgrade postgres --abort     undo a run that was interrupted

Options:
  -y, --yes                                don't ask before starting

Sovrel is stopped for the copy (minutes for a typical database). A backup is taken first. The
copy is checked row by row against the old database before anything switches; any difference
and Sovrel starts again on the old one, unchanged. The old version is kept, stopped, until
--forget-old, so --rollback can move back. A rollback copies the current data, so nothing
written since the upgrade is lost.
";

/// An unfinished run.
pub const RUN: &str = "/var/lib/sovrel/state/pg-upgrade.json";
/// The old cluster kept after the last finished run.
pub const KEPT: &str = "/var/lib/sovrel/state/pg-kept.json";
/// The new cluster's name until it takes over `main`.
const NEW: &str = "upgrade";
/// The name a copy that may hold rows the old cluster lacks is kept under, never dropped.
const FAILED: &str = "failed";
const TIMERS: [&str; 2] = ["sovrel-backup.timer", "sovrel-update.timer"];
const HEALTHY_WITHIN: Duration = Duration::from_secs(180);
const GIB: u64 = 1 << 30;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Stage {
    /// Stopping, backing up, copying and checking. The old cluster is untouched.
    Copying,
    /// Swapping names and ports. Redone from the start by `--resume`.
    Switching,
    /// The new cluster is in place; Sovrel is starting on it.
    Switched,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
struct Run {
    from: u32,
    to: u32,
    /// The port Sovrel's cluster keeps (in `DATABASE_URL`).
    port: u16,
    /// The new cluster's port during the copy, then the old cluster's.
    spare: u16,
    stage: Stage,
    started: String,
    /// The timers that were running, to start again.
    timers: Vec<String>,
    /// The plain dump the copy was made from, kept with the old cluster.
    dump: String,
    /// A rollback: the cluster `<to>/main` already there is the stale one kept by the upgrade.
    rollback: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Kept {
    pub major: u32,
    pub port: u16,
    pub since: String,
    pub dump: String,
}

fn bin(major: u32, tool: &str) -> String {
    format!("/usr/lib/postgresql/{major}/bin/{tool}")
}

/// SQL as the `postgres` superuser on one cluster, unaligned output, `|` between columns.
fn sql(major: u32, port: u16, db: &str, text: &str) -> Res<String> {
    sys::run_with_input(
        Command::new("runuser")
            .args(["-u", "postgres", "--"])
            .arg(bin(major, "psql"))
            .args(["-X", "-q", "-A", "-t", "-F", "|", "-v", "ON_ERROR_STOP=1"])
            .args(["-h", "/run/postgresql", "-p"])
            .arg(port.to_string())
            .args(["-d", db]),
        text,
    )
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

/// The installed major (`sovrel.env`) and Sovrel's port (`DATABASE_URL`).
fn installed() -> Res<(u32, u16)> {
    let text = std::fs::read_to_string(r::ENV_FILE)
        .map_err(|e| format!("can't read {}: {e}", r::ENV_FILE))?;
    let major = sovrel_setup::envfile::get(&text, r::KEY_PG_MAJOR)
        .and_then(|m| m.parse().ok())
        .unwrap_or(r::PG_MAJOR);
    Ok((major, ops::pg_port()?))
}

fn load<T: for<'de> Deserialize<'de>>(path: &str) -> Option<T> {
    serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

fn save<T: Serialize>(path: &str, v: &T) -> Res<()> {
    let text = serde_json::to_string_pretty(v).map_err(|e| e.to_string())?;
    sys::write_file(path, text.as_bytes(), "root", "root", 0o600, true).map(|_| ())
}

pub fn kept() -> Option<Kept> {
    load(KEPT)
}

/// For the commands that change the install: refuses while a run is unfinished.
pub fn guard() -> Res<()> {
    if let Some(run) = load::<Run>(RUN) {
        return Err(format!(
            "a move of the database from PostgreSQL {} to {} is unfinished. Finish it first: \
             sudo sovrel upgrade postgres --resume (or --abort to go back to {})",
            run.from, run.to, run.from
        ));
    }
    Ok(())
}

/// One line for `sovrel status`, when there is something to say.
pub fn summary() -> Option<String> {
    if let Some(run) = load::<Run>(RUN) {
        return Some(format!(
            "UNFINISHED move {} → {} (sudo sovrel upgrade postgres --resume or --abort)",
            run.from, run.to
        ));
    }
    let k = kept()?;
    let size = dir_size(&format!("/var/lib/postgresql/{}/main", k.major));
    Some(format!(
        "PostgreSQL {} kept, stopped ({}); remove it with sudo sovrel upgrade postgres --forget-old",
        k.major,
        human(size)
    ))
}

fn dir_size(path: &str) -> u64 {
    sys::run(Command::new("du").args(["-sb", path]))
        .ok()
        .and_then(|o| o.split_whitespace().next()?.parse().ok())
        .unwrap_or(0)
}

fn human(bytes: u64) -> String {
    if bytes >= GIB {
        format!("{:.1} GB", bytes as f64 / GIB as f64)
    } else {
        format!("{} MB", bytes.div_ceil(1 << 20))
    }
}

fn confirm(question: &str) -> bool {
    if !std::io::stdin().is_terminal() {
        return false;
    }
    print!("{question} [y/N] ");
    let _ = std::io::stdout().flush();
    let mut line = String::new();
    let _ = std::io::stdin().lock().read_line(&mut line);
    matches!(line.trim(), "y" | "Y" | "yes" | "Yes")
}

// ---------------------------------------------------------------------------------------------
// The comparison
// ---------------------------------------------------------------------------------------------

/// What must be the same in both clusters, one line per item. Rows are hashed (md5 of each row's
/// text) and the hashes summed, so a table of any size is read once, in no particular order, with
/// flat memory.
fn fingerprint(major: u32, port: u16) -> Res<Vec<String>> {
    let tables = sql(
        major,
        port,
        r::DB,
        "SELECT format('%I.%I', schemaname, tablename) FROM pg_tables \
         WHERE schemaname NOT IN ('pg_catalog', 'information_schema') ORDER BY 1;\n",
    )?;
    let tables: Vec<&str> = tables.lines().filter(|l| !l.is_empty()).collect();
    // The same text for the same value on both sides, whatever each cluster's defaults are.
    let mut q = String::from(
        "SET TimeZone = 'UTC'; SET DateStyle = 'ISO, YMD'; SET IntervalStyle = 'postgres';\n\
         SET extra_float_digits = 3; SET bytea_output = 'hex';\n",
    );
    for (i, t) in tables.iter().enumerate() {
        q.push_str(&format!(
            "SELECT 'rows', {i}, count(*), \
             coalesce(sum(('x' || substr(h, 1, 16))::bit(64)::bigint::numeric), 0), \
             coalesce(sum(('x' || substr(h, 17, 16))::bit(64)::bigint::numeric), 0) \
             FROM (SELECT md5(sovrel_row_::text) AS h FROM {t} sovrel_row_) s;\n"
        ));
    }
    q.push_str(
        "SELECT 'seq', format('%I.%I', schemaname, sequencename), coalesce(last_value::text, '-') \
         FROM pg_sequences ORDER BY 2;\n\
         SELECT 'role', rolname, rolcanlogin, rolsuper, rolinherit FROM pg_roles \
         WHERE rolname IN ('sovrel_app', 'sovrel_owner') ORDER BY 2;\n\
         SELECT 'member', roleid::regrole::text, member::regrole::text FROM pg_auth_members \
         WHERE roleid::regrole::text IN ('sovrel_app', 'sovrel_owner') \
         OR member::regrole::text IN ('sovrel_app', 'sovrel_owner') ORDER BY 2, 3;\n\
         SELECT 'acl', c.oid::regclass::text, pg_get_userbyid(c.relowner), \
         coalesce(array_to_string(array(SELECT a::text FROM unnest(c.relacl) a ORDER BY 1), ' '), '') \
         FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace \
         WHERE n.nspname NOT IN ('pg_catalog', 'information_schema') AND n.nspname NOT LIKE 'pg\\_%' \
         AND c.relkind IN ('r', 'p', 'v', 'm', 'S', 'f') ORDER BY 2;\n\
         SELECT 'schema', nspname, pg_get_userbyid(nspowner), \
         coalesce(array_to_string(array(SELECT a::text FROM unnest(nspacl) a ORDER BY 1), ' '), '') \
         FROM pg_namespace WHERE nspname NOT IN ('pg_catalog', 'information_schema') \
         AND nspname NOT LIKE 'pg\\_%' ORDER BY 2;\n\
         SELECT 'ext', extname FROM pg_extension ORDER BY 2;\n\
         SELECT 'db', pg_get_userbyid(datdba), pg_encoding_to_char(encoding), \
         coalesce(array_to_string(array(SELECT a::text FROM unnest(datacl) a ORDER BY 1), ' '), '') \
         FROM pg_database WHERE datname = current_database();\n\
         SELECT 'dbset', coalesce(array_to_string(array(SELECT s FROM pg_db_role_setting rs, \
         unnest(rs.setconfig) s WHERE rs.setdatabase = (SELECT oid FROM pg_database \
         WHERE datname = current_database()) ORDER BY 1), ' '), '');\n",
    );
    let out = sql(major, port, r::DB, &q)?;
    let mut lines: Vec<String> = tables.iter().map(|t| format!("table|{t}")).collect();
    for l in out.lines().filter(|l| !l.is_empty()) {
        // Row lines carry the table's index; name it, so a difference says which table.
        let mut f = l.splitn(3, '|');
        match (f.next(), f.next(), f.next()) {
            (Some("rows"), Some(i), Some(rest)) => {
                let name = i
                    .parse::<usize>()
                    .ok()
                    .and_then(|i| tables.get(i))
                    .unwrap_or(&"?");
                lines.push(format!("rows|{name}|{rest}"));
            }
            _ => lines.push(l.to_string()),
        }
    }
    Ok(lines)
}

/// The first differences between two fingerprints, for the message.
fn differences(a: &[String], b: &[String]) -> Vec<String> {
    let mut d = Vec::new();
    for l in a.iter().filter(|l| !b.contains(l)) {
        d.push(format!("old only: {l}"));
    }
    for l in b.iter().filter(|l| !a.contains(l)) {
        d.push(format!("new only: {l}"));
    }
    d.truncate(10);
    d
}

/// A plain dump from a newer `pg_dump` sets parameters an older server may not know. Those
/// `SET` lines only tune the restore session; drop the ones `known` doesn't list.
fn drop_unknown_sets(dump: &str, known: &[&str]) -> (String, Vec<String>) {
    let mut dropped = Vec::new();
    let mut out = String::with_capacity(dump.len());
    for line in dump.split_inclusive('\n') {
        let name = line
            .strip_prefix("SET ")
            .and_then(|r| r.split([' ', '=']).next())
            .filter(|n| !n.is_empty());
        match name {
            Some(n) if !known.contains(&n) => dropped.push(n.to_string()),
            _ => out.push_str(line),
        }
    }
    (out, dropped)
}

// ---------------------------------------------------------------------------------------------
// Steps
// ---------------------------------------------------------------------------------------------

fn stop_writers(out: &Out) -> Res<Vec<String>> {
    let timers: Vec<String> = TIMERS
        .iter()
        .filter(|t| sys::unit_active(t))
        .map(|t| t.to_string())
        .collect();
    out.say("    stopping Sovrel and its timers");
    for t in &timers {
        sys::systemctl(&["stop", t])?;
    }
    ops::stop()?;
    Ok(timers)
}

/// No session may be left on Sovrel's database: whatever wrote there would be missing from the
/// copy (the comparison would catch it, but better not to start).
fn nobody_connected(major: u32, port: u16) -> Res<()> {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let n: u32 = sql(
            major,
            port,
            "postgres",
            &format!(
                "SELECT count(*) FROM pg_stat_activity WHERE datname = '{}';\n",
                r::DB
            ),
        )?
        .trim()
        .parse()
        .unwrap_or(1);
        if n == 0 {
            return Ok(());
        }
        if Instant::now() > deadline {
            return Err(format!(
                "{n} session(s) are still connected to the database with Sovrel stopped. \
                 Find them with: sudo -u postgres psql -p {port} -c \"SELECT pid, usename, application_name \
                 FROM pg_stat_activity WHERE datname = 'sovrel'\""
            ));
        }
        std::thread::sleep(Duration::from_secs(1));
    }
}

fn start_writers(timers: &[String], out: &Out) -> Res<()> {
    out.say("    starting Sovrel");
    ops::start(HEALTHY_WITHIN)?;
    for t in timers {
        sys::systemctl(&["start", t])?;
    }
    Ok(())
}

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
fn set_installed_major(major: u32) -> Res<()> {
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

/// Settings the old cluster's configuration files change that the new cluster doesn't have.
fn settings_left_behind(run: &Run) -> Vec<String> {
    let q = "SELECT name || ' = ' || setting FROM pg_settings WHERE source = 'configuration file' \
             AND name NOT IN ('port', 'data_directory', 'hba_file', 'ident_file', \
             'external_pid_file', 'cluster_name', 'config_file') ORDER BY 1;\n";
    let (Ok(old), Ok(new)) = (
        sql(run.from, run.port, "postgres", q),
        sql(run.to, run.spare, "postgres", q),
    ) else {
        return Vec::new();
    };
    let new: Vec<&str> = new.lines().collect();
    old.lines()
        .filter(|l| !l.is_empty() && !new.contains(l))
        .map(str::to_string)
        .collect()
}

/// Dumps Sovrel's database from the old cluster and loads it into the new one.
fn copy(run: &Run, out: &Out) -> Res<()> {
    // pg_dump must be at least as new as the server it reads.
    let dumper = run.from.max(run.to);
    out.say(format!("    copying the database ({})", run.dump));
    let file = std::fs::File::create(&run.dump).map_err(|e| format!("{}: {e}", run.dump))?;
    sys::write_file(&run.dump, b"", "root", "root", 0o600, false)?;
    let dumped = Command::new("runuser")
        .args(["-u", "postgres", "--"])
        .arg(bin(dumper, "pg_dump"))
        .args(["--create", "-Fp", "-h", "/run/postgresql", "-p"])
        .arg(run.port.to_string())
        .args(["-d", r::DB])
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
    let mut text = std::fs::read_to_string(&run.dump).map_err(|e| format!("{}: {e}", run.dump))?;
    if run.to < run.from {
        let known = sql(
            run.to,
            run.spare,
            "postgres",
            "SELECT name FROM pg_settings;\n",
        )?;
        let known: Vec<&str> = known.lines().collect();
        let (filtered, dropped) = drop_unknown_sets(&text, &known);
        if !dropped.is_empty() {
            out.say(format!(
                "    PostgreSQL {} doesn't know these session settings of the dump; left out: {}",
                run.to,
                dropped.join(", ")
            ));
        }
        text = filtered;
    }
    sys::run_with_input(
        Command::new("runuser")
            .args(["-u", "postgres", "--"])
            .arg(bin(run.to, "psql"))
            .args([
                "-X",
                "-q",
                "-v",
                "ON_ERROR_STOP=1",
                "-h",
                "/run/postgresql",
                "-p",
            ])
            .arg(run.spare.to_string())
            .args(["-d", "postgres"]),
        &text,
    )
    .map_err(|e| {
        format!(
            "PostgreSQL {} didn't take the copy: {}",
            run.to,
            e.lines().rev().take(6).collect::<Vec<_>>().join(" / ")
        )
    })?;
    Ok(())
}

fn verify(run: &Run, out: &Out) -> Res<()> {
    out.say("    comparing every table, sequence, role and grant");
    let old = fingerprint(run.from, run.port)?;
    let new = fingerprint(run.to, run.spare)?;
    if old != new {
        return Err(format!(
            "the copy differs from the database:\n  {}",
            differences(&old, &new).join("\n  ")
        ));
    }
    let tables = old.iter().filter(|l| l.starts_with("table|")).count();
    out.say(format!("    identical: {tables} tables, row for row"));
    Ok(())
}

/// Swaps the clusters: the new one becomes `<to>/main` on Sovrel's port, the old one moves to the
/// spare port, stopped, started only by hand. Every step checks where things are, so running it
/// again after an interruption finishes it.
fn switch(run: &mut Run, out: &Out) -> Res<()> {
    run.stage = Stage::Switching;
    save(RUN, run)?;
    out.say(format!(
        "    switching: PostgreSQL {} takes over port {}",
        run.to, run.port
    ));
    if find(run.from, "main").is_some_and(|c| c.online) {
        ctl(run.from, "main", "stop")?;
    }
    if find(run.to, NEW).is_some() {
        if find(run.to, NEW).is_some_and(|c| c.online) {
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
    sys::systemctl(&["enable", "--now", &format!("postgresql@{}-main", run.to)])?;
    set_installed_major(run.to)?;
    run.stage = Stage::Switched;
    save(RUN, run)
}

/// After the switch: Sovrel on the new cluster, healthy, timers back, a first backup, and the
/// old cluster recorded as kept.
fn finish(run: &Run, out: &Out) -> Res<()> {
    if let Err(e) = start_writers(&run.timers, out) {
        out.say(format!(
            "    Sovrel didn't start on PostgreSQL {}: {e}",
            run.to
        ));
        revert(run, out)?;
        return Err(format!(
            "Sovrel wasn't healthy on PostgreSQL {}, so it is back on {}, as it was",
            run.to, run.from
        ));
    }
    if let Some(old) = kept()
        && old.major != run.from
    {
        let _ = std::fs::remove_file(&old.dump);
    }
    save(
        KEPT,
        &Kept {
            major: run.from,
            port: run.spare,
            since: sovrel_setup::updates::now_utc(),
            dump: run.dump.clone(),
        },
    )?;
    let _ = std::fs::remove_file(RUN);
    if let Err(e) = ops::backup_now(out) {
        out.say(format!(
            "    warning: the first backup on PostgreSQL {} failed: {e}",
            run.to
        ));
    }
    ops::log_line(&format!("postgres {} → {}: done", run.from, run.to));
    record(run.to, Some(run.from));
    ops::notify(
        &format!(
            "Sovrel's database moved from PostgreSQL {} to {}.",
            run.from, run.to
        ),
        out,
    );
    Ok(())
}

/// Shown on the IT page with the update record.
fn record(major: u32, kept: Option<u32>) {
    if let Ok(port) = ops::pg_port() {
        let _ = ops::put_status(
            port,
            &serde_json::json!({ "postgres": { "major": major, "kept": kept } }),
        );
    }
}

/// Puts the old cluster back as Sovrel's, from any point after the copy, and starts Sovrel on it.
/// What happens to the copy comes second and can't stop that: it is dropped only when it holds
/// exactly what the old cluster does; otherwise it is kept, stopped, as `<to>/failed`, since
/// Sovrel may have written to it. An undone rollback keeps an identical copy as the kept cluster.
fn revert(run: &Run, out: &Out) -> Res<()> {
    out.say(format!("    going back to PostgreSQL {}", run.from));
    let _ = ops::stop();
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
    set_installed_major(run.from)?;
    if let Some(n) = copy
        && let Err(e) = settle_copy(run, n, out)
    {
        let _ = ctl(run.to, n, "stop");
        out.say(format!(
            "    warning: {e}\n    the PostgreSQL {} copy is left as it is, stopped: the cluster {}/{n} (port {})",
            run.to, run.to, run.spare
        ));
    }
    if run.rollback && find(run.to, "main").is_none() {
        // The kept cluster was the one replaced; there is none to go back to now.
        let _ = std::fs::remove_file(KEPT);
    }
    start_writers(&run.timers, out)?;
    record(run.from, kept().map(|k| k.major));
    let _ = std::fs::remove_file(&run.dump);
    let _ = std::fs::remove_file(RUN);
    ops::log_line(&format!(
        "postgres {} → {}: undone, back on {}",
        run.from, run.to, run.from
    ));
    Ok(())
}

/// The copy `<to>/<name>` after a revert: compared with the old cluster, then dropped, kept or
/// set aside.
fn settle_copy(run: &Run, name: &str, out: &Out) -> Res<()> {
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
            save(KEPT, &k)?;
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

/// Stops before the switch: the new cluster goes, the old one never changed.
fn abort_copy(run: &Run, out: &Out) -> Res<()> {
    if find(run.to, NEW).is_some() {
        out.say(format!("    dropping the cluster {}/{NEW}", run.to));
        drop_cluster(run.to, NEW)?;
    }
    if !find(run.from, "main").is_some_and(|c| c.online) {
        ctl(run.from, "main", "start")?;
    }
    start_writers(&run.timers, out)?;
    let _ = std::fs::remove_file(&run.dump);
    let _ = std::fs::remove_file(RUN);
    ops::log_line(&format!(
        "postgres {} → {}: stopped before the switch",
        run.from, run.to
    ));
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Commands
// ---------------------------------------------------------------------------------------------

/// The newest supported major the PostgreSQL repository offers for this host.
fn available(major: u32) -> bool {
    sys::run(Command::new("apt-cache").args(["policy", &format!("postgresql-{major}")])).is_ok_and(
        |o| {
            o.lines()
                .any(|l| l.trim_start().starts_with("Candidate:") && !l.contains("(none)"))
        },
    )
}

struct Plan {
    from: u32,
    to: u32,
    port: u16,
    rollback: bool,
    db_bytes: u64,
}

fn checks(to: Option<u32>, rollback: bool) -> Res<Plan> {
    ops::require_install()?;
    let (from, port) = installed()?;
    let kept = kept();
    let to = if rollback {
        kept.as_ref()
            .ok_or("there is nothing to roll back to: no old PostgreSQL version is kept")?
            .major
    } else {
        if let Some(k) = &kept {
            return Err(format!(
                "PostgreSQL {} is still kept from the last move. Remove it first \
                 (sudo sovrel upgrade postgres --forget-old), or go back to it (--rollback)",
                k.major
            ));
        }
        let to = to.unwrap_or(r::PG_NEWEST);
        if to == from {
            return Err(format!("the database is already on PostgreSQL {from}"));
        }
        if !(r::PG_MAJOR..=r::PG_NEWEST).contains(&to) {
            return Err(format!(
                "Sovrel supports PostgreSQL {} to {}",
                r::PG_MAJOR,
                r::PG_NEWEST
            ));
        }
        if to < from {
            return Err(format!(
                "to go back to an older version, use --rollback after an upgrade; \
                 PostgreSQL {to} isn't kept here"
            ));
        }
        if !available(to) {
            return Err(format!(
                "postgresql-{to} isn't in the configured package repositories (apt update first?)"
            ));
        }
        to
    };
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
    let db_bytes: u64 = sql(
        from,
        port,
        "postgres",
        &format!("SELECT pg_database_size('{}');\n", r::DB),
    )?
    .trim()
    .parse()
    .map_err(|_| "couldn't read the database's size")?;
    let need = 2 * db_bytes + GIB;
    let free = sys::free_bytes("/var/lib/postgresql").unwrap_or(0);
    if free < need {
        return Err(format!(
            "not enough disk: {} free in /var/lib/postgresql, {} needed (twice the database, plus 1 GB)",
            human(free),
            human(need)
        ));
    }
    if sys::free_bytes(r::STATE).unwrap_or(0) < db_bytes + GIB / 4 {
        return Err(format!(
            "not enough disk in {} for the copy's dump",
            r::STATE
        ));
    }
    Ok(Plan {
        from,
        to,
        port,
        rollback,
        db_bytes,
    })
}

fn show(p: &Plan, out: &Out) {
    out.say(format!(
        "Move Sovrel's database from PostgreSQL {} to {} ({}{}):",
        p.from,
        p.to,
        human(p.db_bytes),
        if p.rollback { ", a rollback" } else { "" }
    ));
    out.say("  1. stop Sovrel and its timers, then back up");
    if !p.rollback {
        out.say(format!(
            "  2. install postgresql-{} (from the PostgreSQL repository)",
            p.to
        ));
    }
    out.say(format!(
        "  {}. copy the database into a new PostgreSQL {} cluster and compare it row by row",
        if p.rollback { 2 } else { 3 },
        p.to
    ));
    out.say(format!(
        "  {}. switch Sovrel to it and check it's healthy; the PostgreSQL {} cluster is kept, stopped",
        if p.rollback { 3 } else { 4 },
        p.from
    ));
    if p.rollback {
        out.say(format!(
            "     (the PostgreSQL {} copy kept from the upgrade is replaced by today's data)",
            p.to
        ));
    }
    out.say("Sovrel is down while it copies. Any difference, and it starts again as it was.");
}

fn upgrade(to: Option<u32>, rollback: bool, yes: bool, check: bool, out: &Out) -> Res<()> {
    guard()?;
    let p = checks(to, rollback)?;
    show(&p, out);
    if check {
        return Ok(());
    }
    if !yes && !confirm("Go ahead?") {
        return Err("not started".into());
    }
    let started = sovrel_setup::updates::now_utc();
    let mut run = Run {
        from: p.from,
        to: p.to,
        port: p.port,
        spare: 0,
        stage: Stage::Copying,
        dump: format!(
            "{}/pg-{}-to-{}-{}.sql",
            r::STATE,
            p.from,
            p.to,
            started.replace(':', "")
        ),
        started,
        timers: Vec::new(),
        rollback: p.rollback,
    };
    ops::log_line(&format!("postgres {} → {}: started", p.from, p.to));
    run.timers = stop_writers(out)?;
    save(RUN, &run)?;
    let copied = (|| {
        nobody_connected(run.from, run.port)?;
        ops::backup_now(out)?;
        packages(run.to, out)?;
        run.spare = spare_port(&[run.port])?;
        save(RUN, &run)?;
        new_cluster(run.from, run.to, run.spare, out)?;
        let left = settings_left_behind(&run);
        if !left.is_empty() {
            out.say(format!(
                "    note: set in PostgreSQL {}'s postgresql.conf and not carried over (add them to \
                 /etc/postgresql/{}/main/conf.d/ if they still matter): {}",
                run.from,
                run.to,
                left.join(", ")
            ));
        }
        copy(&run, out)?;
        verify(&run, out)
    })();
    if let Err(e) = copied {
        out.say(format!("    stopped: {e}"));
        abort_copy(&run, out)?;
        return Err(format!(
            "{e}\nNothing changed: Sovrel is running on PostgreSQL {} as before",
            run.from
        ));
    }
    if let Err(e) = switch(&mut run, out) {
        out.say(format!("    the switch failed: {e}"));
        revert(&run, out)?;
        return Err(format!(
            "the switch failed ({e}); Sovrel is back on PostgreSQL {}",
            run.from
        ));
    }
    finish(&run, out)?;
    out.say(format!(
        "\nDone: Sovrel runs on PostgreSQL {}. PostgreSQL {} is kept, stopped; once you're \
         satisfied, remove it with: sudo sovrel upgrade postgres --forget-old",
        run.to, run.from
    ));
    Ok(())
}

fn resume(out: &Out) -> Res<()> {
    let mut run: Run = load(RUN).ok_or("no unfinished move to resume")?;
    match run.stage {
        Stage::Copying => {
            // The copy may be partial; start it over from the untouched old cluster.
            out.say("The copy was interrupted; starting it over.");
            abort_copy(&run, out)?;
            upgrade(Some(run.to), run.rollback, true, false, out)
        }
        Stage::Switching => {
            switch(&mut run, out)?;
            finish(&run, out)
        }
        Stage::Switched => {
            set_installed_major(run.to)?;
            finish(&run, out)
        }
    }
}

fn abort(out: &Out) -> Res<()> {
    let run: Run = load(RUN).ok_or("no unfinished move to undo")?;
    match run.stage {
        Stage::Copying => abort_copy(&run, out),
        Stage::Switching | Stage::Switched => revert(&run, out),
    }?;
    out.say(format!("Back on PostgreSQL {}.", run.from));
    Ok(())
}

fn forget_old(yes: bool, out: &Out) -> Res<()> {
    guard()?;
    ops::require_install()?;
    let k = kept().ok_or("no old PostgreSQL version is kept")?;
    let (current, _) = installed()?;
    if k.major == current {
        return Err("the kept version is the one in use; nothing removed".into());
    }
    out.say(format!(
        "This removes PostgreSQL {} and its copy of the database for good. After it, going back \
         is only possible from a backup.",
        k.major
    ));
    if !yes && !confirm("Remove it?") {
        return Err("nothing removed".into());
    }
    if find(k.major, "main").is_some() {
        drop_cluster(k.major, "main")?;
    }
    set_aside(k.major, "main", out)?;
    let _ = std::fs::remove_file(&k.dump);
    if clusters().iter().all(|c| c.major != k.major) {
        let _ = sys::apt(&[
            "remove",
            &format!("postgresql-{}", k.major),
            &format!("postgresql-client-{}", k.major),
        ]);
    }
    let _ = std::fs::remove_file(KEPT);
    record(current, None);
    ops::log_line(&format!("postgres {}: removed", k.major));
    out.say(format!("PostgreSQL {} is removed.", k.major));
    Ok(())
}

/// `sovrel upgrade …`
pub fn main(args: &[String]) -> i32 {
    if args.first().map(String::as_str) != Some("postgres")
        || args
            .iter()
            .any(|a| a == "-h" || a == "--help" || a == "help")
    {
        print!("{HELP}");
        return if args.first().map(String::as_str) == Some("postgres") {
            0
        } else {
            2
        };
    }
    let out = Out::default();
    let result = (|| {
        let mut yes = false;
        let mut check = false;
        let mut action = None;
        let mut major = None;
        for a in &args[1..] {
            match a.as_str() {
                "-y" | "--yes" => yes = true,
                "--check" | "--dry-run" => check = true,
                "--rollback" | "--forget-old" | "--resume" | "--abort" => {
                    if action.replace(a.as_str()).is_some() {
                        return Err(
                            "give one of --rollback, --forget-old, --resume, --abort".into()
                        );
                    }
                }
                s if s.starts_with('-') => return Err(format!("unknown option {s}")),
                s => {
                    major = Some(
                        s.parse::<u32>()
                            .map_err(|_| format!("{s}: a major version is a number, like 19"))?,
                    )
                }
            }
        }
        if !sys::is_root() {
            return Err("run it as root (sudo)".into());
        }
        match action {
            None => upgrade(major, false, yes, check, &out),
            Some("--rollback") => upgrade(None, true, yes, check, &out),
            Some("--forget-old") => forget_old(yes, &out),
            Some("--resume") => resume(&out),
            _ => abort(&out),
        }
    })();
    match result {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("sovrel: {e}");
            1
        }
    }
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

    #[test]
    fn unknown_session_settings_are_left_out() {
        let dump = "SET statement_timeout = 0;\nSET transaction_timeout = 0;\nSET search_path TO x;\n\
                    CREATE TABLE t (SET int);\nSELECT 1;\n";
        let (out, dropped) = drop_unknown_sets(dump, &["statement_timeout", "search_path"]);
        assert_eq!(dropped, ["transaction_timeout"]);
        assert_eq!(
            out,
            "SET statement_timeout = 0;\nSET search_path TO x;\nCREATE TABLE t (SET int);\nSELECT 1;\n"
        );
    }

    #[test]
    fn differences_name_both_sides() {
        let a = vec!["table|public.a".to_string(), "rows|public.a|2|1|1".into()];
        let b = vec!["table|public.a".to_string(), "rows|public.a|3|1|1".into()];
        assert_eq!(
            differences(&a, &b),
            [
                "old only: rows|public.a|2|1|1",
                "new only: rows|public.a|3|1|1"
            ]
        );
    }

    #[test]
    fn records_round_trip() {
        let run = Run {
            from: 18,
            to: 19,
            port: 5432,
            spare: 5433,
            stage: Stage::Switching,
            started: "2026-12-21T00:00:00Z".into(),
            timers: vec!["sovrel-backup.timer".into()],
            dump: "/var/lib/sovrel/state/x.sql".into(),
            rollback: false,
        };
        let text = serde_json::to_string(&run).unwrap();
        assert!(text.contains("\"stage\":\"switching\""));
        let back: Run = serde_json::from_str(&text).unwrap();
        assert_eq!((back.from, back.to, back.stage), (18, 19, Stage::Switching));
        assert_eq!(human(5 << 20), "5 MB");
        assert_eq!(human(3 * GIB / 2), "1.5 GB");
    }
}
