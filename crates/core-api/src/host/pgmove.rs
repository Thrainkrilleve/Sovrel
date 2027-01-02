// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! `sovrel upgrade postgres` (docs/design/bare-metal.md, "Major upgrades"): moves an install's
//! database to another PostgreSQL major, up or back down, without losing a row. The flow, the
//! record of a run and the comparison are here; the servers themselves are handled in
//! [`super::pgupgrade`] (Debian's clusters) and [`super::winpg`] (EnterpriseDB's installs).
//!
//! The rule: no step may lose a committed row, and every failure leaves a working database
//! behind. One path does both directions:
//!
//! 1. Checks (target available, disk, nothing else running), then Sovrel and its jobs stop.
//! 2. A backup, as always.
//! 3. A new server on a spare port gets the database from a plain `pg_dump`.
//! 4. Every table's row count and row hashes, the sequences, roles, grants and settings must match
//!    between the two servers. One difference and the new one is dropped; Sovrel starts on the
//!    old one, unchanged.
//! 5. The switch: the new server takes the old one's port; the old one moves to the spare port,
//!    stopped and set to manual start. Sovrel starts on the new one; if it isn't healthy, the
//!    switch is undone.
//! 6. The old server is kept until `--forget-old`. `--rollback` moves back the same way, from
//!    the current data, so nothing written since the upgrade is lost.
//!
//! An interrupted run is recorded in `pg-upgrade.json`; other `sovrel` commands that change the
//! install refuse to go on until `--resume` or `--abort`. Before the switch, the old server is
//! never changed, so `--abort` always ends on it.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::cmd::{self, Res};
use super::flow::Out;
use super::ops;
use super::os;
use super::pg;
use super::site as r;
use super::update::confirm;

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
fn run_file() -> PathBuf {
    os::state_dir().join("pg-upgrade.json")
}
/// The old server kept after the last finished run.
fn kept_file() -> PathBuf {
    os::state_dir().join("pg-kept.json")
}
const HEALTHY_WITHIN: Duration = Duration::from_secs(180);
pub const GIB: u64 = 1 << 30;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    /// Stopping, backing up, copying and checking. The old cluster is untouched.
    Copying,
    /// Swapping names and ports. Redone from the start by `--resume`.
    Switching,
    /// The new cluster is in place; Sovrel is starting on it.
    Switched,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Run {
    pub from: u32,
    pub to: u32,
    /// The port Sovrel's cluster keeps (in `DATABASE_URL`).
    pub port: u16,
    /// The new cluster's port during the copy, then the old cluster's.
    pub spare: u16,
    pub stage: Stage,
    pub started: String,
    /// The jobs that were running (timers, or services on Windows), to start again.
    pub timers: Vec<String>,
    /// The plain dump the copy was made from, kept with the old cluster.
    pub dump: String,
    /// A rollback: the server of `to` already there is the stale one kept by the upgrade.
    pub rollback: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Kept {
    pub major: u32,
    pub port: u16,
    pub since: String,
    pub dump: String,
}

/// SQL as the `postgres` superuser on one server, unaligned output, `|` between columns.
pub fn sql(major: u32, port: u16, db: &str, text: &str) -> Res<String> {
    cmd::run_with_input(
        pg::command(major, port, "psql")?
            .args(["-X", "-q", "-A", "-t", "-F", "|", "-v", "ON_ERROR_STOP=1"])
            .args(["-d", db]),
        text,
    )
}

/// The installed major (`sovrel.env`) and Sovrel's port.
pub fn installed() -> Res<(u32, u16)> {
    let text = std::fs::read_to_string(os::env_file())
        .map_err(|e| format!("can't read {}: {e}", os::env_file().display()))?;
    let major = sovrel_setup::envfile::get(&text, r::KEY_PG_MAJOR)
        .and_then(|m| m.parse().ok())
        .unwrap_or(r::PG_MAJOR);
    Ok((major, ops::pg_port()?))
}

fn load<T: for<'de> Deserialize<'de>>(path: PathBuf) -> Option<T> {
    serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

fn save<T: Serialize>(path: PathBuf, v: &T) -> Res<()> {
    let text = serde_json::to_string_pretty(v).map_err(|e| e.to_string())?;
    os::write_private(&path, text.as_bytes())
}

pub fn save_run(run: &Run) -> Res<()> {
    save(run_file(), run)
}

pub fn save_kept(kept: &Kept) -> Res<()> {
    save(kept_file(), kept)
}

pub fn kept() -> Option<Kept> {
    load(kept_file())
}

/// For the commands that change the install: refuses while a run is unfinished.
pub fn guard() -> Res<()> {
    if let Some(run) = load::<Run>(run_file()) {
        return Err(format!(
            "a move of the database from PostgreSQL {} to {} is unfinished. Finish it first: \
             {} upgrade postgres --resume (or --abort to go back to {})",
            run.from,
            run.to,
            os::SOVREL,
            run.from
        ));
    }
    Ok(())
}

/// One line for `sovrel status`, when there is something to say.
pub fn summary() -> Option<String> {
    if let Some(run) = load::<Run>(run_file()) {
        return Some(format!(
            "UNFINISHED move {} → {} ({} upgrade postgres --resume or --abort)",
            run.from,
            run.to,
            os::SOVREL
        ));
    }
    let k = kept()?;
    Some(format!(
        "PostgreSQL {} kept, stopped ({}); remove it with {} upgrade postgres --forget-old",
        k.major,
        human(pg::data_size(k.major)),
        os::SOVREL
    ))
}

pub fn human(bytes: u64) -> String {
    if bytes >= GIB {
        format!("{:.1} GB", bytes as f64 / GIB as f64)
    } else {
        format!("{} MB", bytes.div_ceil(1 << 20))
    }
}

// ---------------------------------------------------------------------------------------------
// The comparison
// ---------------------------------------------------------------------------------------------

/// What must be the same in both servers, one line per item. Rows are hashed (md5 of each row's
/// text) and the hashes summed, so a table of any size is read once, in no particular order, with
/// flat memory.
pub fn fingerprint(major: u32, port: u16) -> Res<Vec<String>> {
    let tables = sql(
        major,
        port,
        r::DB,
        "SELECT format('%I.%I', schemaname, tablename) FROM pg_tables \
         WHERE schemaname NOT IN ('pg_catalog', 'information_schema') ORDER BY 1;\n",
    )?;
    let tables: Vec<&str> = tables.lines().filter(|l| !l.is_empty()).collect();
    // The same text for the same value on both sides, whatever each server's defaults are.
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
    out.say("    stopping Sovrel and its jobs");
    let jobs = pg::stop_jobs()?;
    ops::stop()?;
    Ok(jobs)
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
                 Find them with {}: SELECT pid, usename, application_name \
                 FROM pg_stat_activity WHERE datname = 'sovrel'",
                pg::psql_hint(port)
            ));
        }
        std::thread::sleep(Duration::from_secs(1));
    }
}

fn start_writers(jobs: &[String], out: &Out) -> Res<()> {
    out.say("    starting Sovrel");
    ops::start(HEALTHY_WITHIN)?;
    pg::start_jobs(jobs)
}

/// Settings the old server's configuration files change that the new one doesn't have.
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

/// Dumps Sovrel's database from the old server and loads it into the new one.
fn copy(run: &Run, out: &Out) -> Res<()> {
    out.say(format!("    copying the database ({})", run.dump));
    // pg_dump must be at least as new as the server it reads.
    pg::dump(run, run.from.max(run.to))?;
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
    pg::load(run, &text).map_err(|e| {
        format!(
            "PostgreSQL {} didn't take the copy: {}",
            run.to,
            e.lines().rev().take(6).collect::<Vec<_>>().join(" / ")
        )
    })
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

/// Puts the new server in the old one's place. Every step checks where things are, so running it
/// again after an interruption finishes it.
fn switch(run: &mut Run, out: &Out) -> Res<()> {
    run.stage = Stage::Switching;
    save_run(run)?;
    out.say(format!(
        "    switching: PostgreSQL {} takes over port {}",
        run.to, run.port
    ));
    pg::swap(run, out)?;
    pg::set_installed_major(run.to)?;
    run.stage = Stage::Switched;
    save_run(run)
}

/// After the switch: Sovrel on the new server, healthy, its jobs back, a first backup, and the
/// old server recorded as kept.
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
    save_kept(&Kept {
        major: run.from,
        port: run.spare,
        since: sovrel_setup::updates::now_utc(),
        dump: run.dump.clone(),
    })?;
    let _ = std::fs::remove_file(run_file());
    pg::finished(run, out);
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

/// Puts the old server back as Sovrel's, from any point after the copy, and starts Sovrel on it.
/// What happens to the copy comes second and can't stop that: it is dropped only when it holds
/// exactly what the old server does; otherwise it is kept, stopped, since Sovrel may have written
/// to it. An undone rollback keeps an identical copy as the kept server.
fn revert(run: &Run, out: &Out) -> Res<()> {
    out.say(format!("    going back to PostgreSQL {}", run.from));
    let _ = ops::stop();
    let copy = pg::put_back(run)?;
    pg::set_installed_major(run.from)?;
    if let Some(n) = copy
        && let Err(e) = pg::settle_copy(run, n, out)
    {
        pg::stop_copy(run, n);
        out.say(format!(
            "    warning: {e}\n    the PostgreSQL {} copy is left as it is, stopped: {} (port {})",
            run.to,
            pg::copy_name(run.to, n),
            run.spare
        ));
    }
    if run.rollback && pg::kept_is_gone(run) {
        // The kept server was the one replaced; there is none to go back to now.
        let _ = std::fs::remove_file(kept_file());
    }
    start_writers(&run.timers, out)?;
    record(run.from, kept().map(|k| k.major));
    let _ = std::fs::remove_file(&run.dump);
    let _ = std::fs::remove_file(run_file());
    ops::log_line(&format!(
        "postgres {} → {}: undone, back on {}",
        run.from, run.to, run.from
    ));
    Ok(())
}

/// Stops before the switch: the new server goes, the old one never changed.
fn abort_copy(run: &Run, out: &Out) -> Res<()> {
    pg::drop_copy(run, out)?;
    start_writers(&run.timers, out)?;
    let _ = std::fs::remove_file(&run.dump);
    let _ = std::fs::remove_file(run_file());
    ops::log_line(&format!(
        "postgres {} → {}: stopped before the switch",
        run.from, run.to
    ));
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Commands
// ---------------------------------------------------------------------------------------------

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
                 ({} upgrade postgres --forget-old), or go back to it (--rollback)",
                k.major,
                os::SOVREL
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
        to
    };
    pg::preflight(from, to, port, rollback)?;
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
    let (free, place) = pg::free_for_data();
    if free < need {
        return Err(format!(
            "not enough disk: {} free in {place}, {} needed (twice the database, plus 1 GB)",
            human(free),
            human(need)
        ));
    }
    if os::free_bytes(&os::state_dir()).unwrap_or(0) < db_bytes + GIB / 4 {
        return Err(format!(
            "not enough disk in {} for the copy's dump",
            os::state_dir().display()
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
    out.say("  1. stop Sovrel and its jobs, then back up");
    if !p.rollback {
        out.say(format!("  2. install {}", pg::package(p.to)));
    }
    out.say(format!(
        "  {}. copy the database into PostgreSQL {} and compare it row by row",
        if p.rollback { 2 } else { 3 },
        p.to
    ));
    out.say(format!(
        "  {}. switch Sovrel to it and check it's healthy; PostgreSQL {} is kept, stopped",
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
        dump: os::state_dir()
            .join(format!(
                "pg-{}-to-{}-{}.sql",
                p.from,
                p.to,
                started.replace(':', "")
            ))
            .display()
            .to_string(),
        started,
        timers: Vec::new(),
        rollback: p.rollback,
    };
    ops::log_line(&format!("postgres {} → {}: started", p.from, p.to));
    run.timers = stop_writers(out)?;
    save_run(&run)?;
    let copied = (|| {
        nobody_connected(run.from, run.port)?;
        ops::backup_now(out)?;
        pg::prepare(&mut run, out)?;
        let left = settings_left_behind(&run);
        if !left.is_empty() {
            out.say(format!(
                "    note: set in PostgreSQL {}'s postgresql.conf and not carried over (add them to \
                 {} if they still matter): {}",
                run.from,
                pg::conf(run.to),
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
         satisfied, remove it with: {} upgrade postgres --forget-old",
        run.to,
        run.from,
        os::SOVREL
    ));
    Ok(())
}

fn resume(out: &Out) -> Res<()> {
    let mut run: Run = load(run_file()).ok_or("no unfinished move to resume")?;
    match run.stage {
        Stage::Copying => {
            // The copy may be partial; start it over from the untouched old server.
            out.say("The copy was interrupted; starting it over.");
            abort_copy(&run, out)?;
            upgrade(Some(run.to), run.rollback, true, false, out)
        }
        Stage::Switching => {
            switch(&mut run, out)?;
            finish(&run, out)
        }
        Stage::Switched => {
            pg::set_installed_major(run.to)?;
            finish(&run, out)
        }
    }
}

fn abort(out: &Out) -> Res<()> {
    let run: Run = load(run_file()).ok_or("no unfinished move to undo")?;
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
    pg::remove(k.major, out)?;
    let _ = std::fs::remove_file(&k.dump);
    let _ = std::fs::remove_file(kept_file());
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
        print!("{}", os::words(HELP));
        let help = args.iter().any(|a| a == "-h" || a == "--help");
        return if help || args.first().map(String::as_str) == Some("postgres") {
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
        if !os::is_admin() {
            return Err(os::AS_ADMIN.into());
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
