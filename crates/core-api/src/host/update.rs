// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! Operating a bare-metal install (docs/design/bare-metal.md, "`sovrel update`", "Rollback",
//! "Automatic updates"): `update`, `update policy`, `update auto`, `rollback`, `restore`,
//! `status` and `logs`.
//!
//! An update stages the new release next to the running one, backs up, takes a rollback copy,
//! stops Sovrel, migrates with the new binary, switches `current`, has the new binary register its
//! services, and starts it. If anything fails it puts the database and the release back in the
//! same run. The rules match the installer image's, and so does the record the IT page reads.

use std::io::{BufRead as _, IsTerminal as _, Write as _};
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

use sovrel_setup::updates::{self, LastUpdate, Policy};

use super::check::{Check, ok, warn};
use super::cmd::Res;
use super::flow::Out;
use super::ops;
use super::os;
use super::pgmove;
use super::release;

/// How long the new release has to become healthy.
const HEALTHY_WITHIN: Duration = Duration::from_secs(180);

pub const UPDATE_HELP: &str = "\
sovrel update: move this host to another Sovrel release.

  sudo sovrel update                  the newest release
  sudo sovrel update v0.7.1           that release
  sudo sovrel update --check          show what an update would do; change nothing
  sudo sovrel update policy off|patch|all [--window HH:MM-HH:MM]
                                      automatic updates: none, patch releases only, or all, in a
                                      window (UTC); an hourly timer runs `sovrel update auto`
  sudo sovrel update auto             what the timer runs

Options:
  -y, --yes                           don't ask before updating

The release's SHA256SUMS signature (Sovrel's release workflow, through Sigstore) and the
tarball's hash are checked before anything changes. A backup and a rollback copy are taken;
if the new release fails, the database and the old release are put back in the same run.
";

pub const ROLLBACK_HELP: &str = "\
sovrel rollback: undo the last finished update, once.

  sudo sovrel rollback [--yes] [--key-file FILE] [--check]

When that update ran no database migrations, the old release simply starts again and nothing is
lost. When it did, the backup taken just before it is restored, and everything written since is
lost; it says so, with the update's age, before it asks. An encrypted backup needs the backup
secret key (the file age-keygen wrote at setup): --key-file, or it is asked for.
";

pub const RESTORE_HELP: &str = "\
sovrel restore: put a backup in place of the database.

  sudo sovrel restore                 list the backups
  sudo sovrel restore NAME [--yes] [--key-file FILE]

The database as it is now is backed up first. ESI tokens in the backup need the vault key that
was in use when it was taken (/etc/sovrel/credentials/vault-master-keys).
";

fn say(out: &Out, s: impl AsRef<str>) {
    out.say(s);
}

/// Asks yes or no in the terminal. Without one, no.
pub fn confirm(question: &str) -> bool {
    if !std::io::stdin().is_terminal() {
        return false;
    }
    print!("{question} [y/N] ");
    let _ = std::io::stdout().flush();
    let mut line = String::new();
    let _ = std::io::stdin().lock().read_line(&mut line);
    matches!(line.trim(), "y" | "Y" | "yes" | "Yes")
}

struct Flags {
    yes: bool,
    check: bool,
    key_file: Option<PathBuf>,
    words: Vec<String>,
    window: Option<String>,
}

fn flags(args: &[String]) -> Res<Flags> {
    let mut f = Flags {
        yes: false,
        check: false,
        key_file: None,
        words: Vec::new(),
        window: None,
    };
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "-y" | "--yes" => f.yes = true,
            "--check" | "--dry-run" => f.check = true,
            "--key-file" => {
                f.key_file = Some(PathBuf::from(it.next().ok_or("--key-file needs a file")?))
            }
            "--window" => f.window = Some(it.next().ok_or("--window needs HH:MM-HH:MM")?.clone()),
            // Read by update_main: the run the schedule started, and the one it hands over to.
            "--auto" | "--scheduled" => {}
            s if s.starts_with('-') => return Err(format!("unknown option {s}")),
            s => f.words.push(s.to_string()),
        }
    }
    Ok(f)
}

fn finish(result: Res<i32>) -> i32 {
    match result {
        Ok(code) => code,
        Err(e) => {
            eprintln!("sovrel: {e}");
            1
        }
    }
}

// ---------------------------------------------------------------------------------------------
// update
// ---------------------------------------------------------------------------------------------

pub fn update_main(args: &[String]) -> i32 {
    if args
        .iter()
        .any(|a| a == "-h" || a == "--help" || a == "help")
    {
        print!("{}", os::words(UPDATE_HELP));
        return 0;
    }
    let out = Out::default();
    finish((|| {
        let f = flags(args)?;
        let auto = args.iter().any(|a| a == "--auto");
        match f.words.first().map(String::as_str) {
            Some("policy") => policy(&f, &out).map(|_| 0),
            Some("auto") => {
                if args.iter().any(|a| a == "--scheduled") {
                    os::scheduled_output()?;
                }
                auto_launch(&out)
            }
            Some(v) if f.words.len() == 1 => update(Some(v), &f, auto, &out),
            None => update(None, &f, auto, &out),
            Some(_) => Err("usage: sovrel update [VERSION] [--yes] [--check]".into()),
        }
    })())
}

/// A test release (v0.7.0-rc.1) is newer than the newest release until its own is out.
fn newer_than_newest(current: &str, newest: &str) -> String {
    format!(
        "Staying on {current}: it is newer than the newest release, {newest}. To go back to that one, name it: sovrel update {newest}"
    )
}

fn tried_before(target: &str, why: &str) -> String {
    format!(
        "Not updating to {target} automatically: {why}. Run sovrel update to try it again; a newer release is installed as usual."
    )
}

/// An update by hand (`auto` false) or by the timer, in the release being installed.
fn update(want: Option<&str>, f: &Flags, auto: bool, out: &Out) -> Res<i32> {
    ops::require_install()?;
    let current = release::current().ok_or("no current release")?;
    say(out, "Looking for the release");
    let staged = release::fetch(want, out)?;
    let target = staged.version.clone();
    say(out, format!("    {target}: {}", staged.checked));
    let last = ops::load_record();
    if auto && last.as_ref().is_some_and(LastUpdate::may_be_running) {
        say(out, STILL_RUNNING);
        return Ok(0);
    }
    if target == current {
        if let Some(rec) = last.filter(|l| l.cut_off(&current)) {
            return finish_update(rec, f, auto, out);
        }
        say(out, format!("Already on {current}."));
        if !super::cmd::healthy(ops::local_port()) {
            say(
                out,
                "    warning: Sovrel isn't answering. sovrel doctor says why.",
            );
        }
        return Ok(0);
    }
    let older = release::semver_of(&target) < release::semver_of(&current);
    if older && want.is_none() {
        say(out, newer_than_newest(&current, &target));
        return Ok(0);
    }
    if let Some(step) = release::manual_step(&target) {
        let msg = format!(
            "{target} needs a step done by hand before it can be installed:\n\n{step}\n\nDo that, then run sovrel update {target} again."
        );
        if auto {
            ops::notify_once(
                &target,
                &format!(
                    "Sovrel {target} is out, but it can't be installed automatically: it needs a step by hand. Run sovrel update on the host."
                ),
                out,
            );
        }
        // Not a failure of this host: nothing was changed.
        say(out, msg);
        return Ok(if auto { 0 } else { 3 });
    }
    if auto {
        let (Some(cur), Some(tgt)) = (release::semver_of(&current), release::semver_of(&target))
        else {
            return Err("can't read the versions".into());
        };
        let (p, _) = saved_policy();
        if !p.allows(&cur, &tgt) {
            say(
                out,
                format!(
                    "Not updating to {target} automatically: the policy ({}) doesn't allow it.",
                    p.name()
                ),
            );
            return Ok(0);
        }
        // Also here: the release before may not check it.
        if let Some(why) = last.as_ref().and_then(|l| l.already_tried(&target)) {
            say(out, tried_before(&target, why));
            return Ok(0);
        }
        // Also here: the release before may not know the switch.
        if switched_off(last.as_ref())? {
            say(out, updates::SWITCHED_OFF);
            return Ok(0);
        }
    }
    let plan = format!(
        "Update {current} → {target}{}: back up, take a rollback copy, stop Sovrel, migrate with {target}, switch to it and start it. If it fails, the database and {current} are put back.",
        if older { " (an older release)" } else { "" }
    );
    say(out, &plan);
    if f.check {
        return Ok(0);
    }
    if !f.yes && !auto && !confirm("Update now?") {
        say(out, "Nothing changed.");
        return Ok(3);
    }

    // Before anything stops: putting the database back needs it.
    os::superuser_ready()?;
    let port = ops::pg_port()?;
    say(out, "Backing up");
    let backup = ops::backup_now(out)?;
    let before = ops::migrations(port)?;
    let copy = ops::RollbackCopy::take(port, out)?;
    let mut rec = LastUpdate {
        from: current.clone(),
        to: target.clone(),
        by: if auto { "auto" } else { "hand" }.into(),
        recreated: vec!["sovrel".into()],
        backup: Some(backup),
        migrations_before: before.clone(),
        result: updates::STARTED.into(),
        at: updates::now_utc(),
        ..Default::default()
    };
    // An earlier run was cut off between migrating and the switch: only its backup is from
    // before the migrations, so that is the one a rollback needs.
    if let Some(l) = last.filter(|l| {
        l.result == updates::STARTED && l.from == current && l.migrations_before != before
    }) {
        rec.backup = l.backup;
        rec.migrations_before = l.migrations_before;
    }
    // Kept before anything changes, so a run that is cut off can be finished or undone.
    ops::save_record(&rec, out);

    let applied = apply(&target, port, out);
    let code = match applied {
        Ok(()) => {
            rec.result = "updated".into();
            rec.migrations_after = ops::migrations(port).unwrap_or_default();
            say(out, format!("Sovrel is on {target} and healthy."));
            0
        }
        Err(e) => {
            say(out, format!("The update failed: {e}"));
            say(out, format!("Putting {current} back"));
            let _ = ops::stop();
            let changed_db = ops::migrations(port).map(|m| m != before).unwrap_or(true);
            if changed_db {
                copy.restore(port, out).map_err(|e2| {
                    format!("the update failed ({e}), and so did restoring the database: {e2}. The backup taken before it is in {}.", os::backups_dir().display())
                })?;
                say(out, "    the database is back as it was");
            } else {
                say(out, "    no migrations ran, so the database stays as it is");
            }
            release::point_current(&current)?;
            if let Err(u) = os::register(&current) {
                say(
                    out,
                    format!("    warning: {current} didn't register its services: {u}"),
                );
            }
            ops::start(HEALTHY_WITHIN).map_err(|e2| {
                format!("the update failed ({e}), and {current} didn't start again either: {e2}")
            })?;
            os::restart_others();
            say(
                out,
                format!(
                    "Sovrel is back on {current} and healthy. Nothing was lost: the database is as it was just before the update."
                ),
            );
            rec.result = updates::ROLLED_BACK.into();
            rec.migrations_after = before.clone();
            rec.message = e;
            1
        }
    };
    drop(copy);
    rec.at = updates::now_utc();
    ops::save_record(&rec, out);
    ops::log_line(&format!(
        "{} -> {}: {} ({})",
        rec.from, rec.to, rec.result, rec.by
    ));
    ops::notify(
        &if code == 0 {
            format!("Sovrel updated from {current} to {target}.")
        } else {
            format!(
                "Sovrel update to {target} failed and was rolled back to {current}: {}{}",
                rec.message,
                if auto {
                    format!(" {}", updates::NOT_AGAIN)
                } else {
                    String::new()
                }
            )
        },
        out,
    );
    if code == 0 {
        let gone = release::prune(&[&target, &current]);
        if !gone.is_empty() {
            say(
                out,
                format!("    removed old releases: {}", gone.join(", ")),
            );
        }
        // The new release knows which PostgreSQL, Caddy and cloudflared it was tested with.
        if !os::update_components(&target, out) {
            return Ok(1);
        }
    }
    Ok(code)
}

const STILL_RUNNING: &str =
    "An update started less than an hour ago and hasn't finished. Looking again later.";

/// Finishes an update that was cut off after the switch to the new release: its services, the
/// start and the health check. The rollback copy is gone, so a failure here puts nothing back by
/// itself; `rollback` can, with the backup of the first run.
fn finish_update(mut rec: LastUpdate, f: &Flags, auto: bool, out: &Out) -> Res<i32> {
    say(
        out,
        format!(
            "The update {} → {} was interrupted. This finishes it; sovrel rollback undoes it. If another terminal is still running it, wait for that one.",
            rec.from, rec.to
        ),
    );
    if f.check {
        return Ok(0);
    }
    if !f.yes && !auto && !confirm("Finish the update now?") {
        say(out, "Nothing changed.");
        return Ok(3);
    }
    let port = ops::pg_port()?;
    let to = rec.to.clone();
    os::register(&to)
        .and_then(|_| ops::start(HEALTHY_WITHIN))
        .map_err(|e| {
            format!(
                "the update to {to} couldn't be finished: {e}\nRun sovrel update {to} to try again, or sovrel rollback to go back to {}.",
                rec.from
            )
        })?;
    os::restart_others();
    say(out, format!("Sovrel is on {to} and healthy."));
    rec.result = "updated".into();
    rec.migrations_after = ops::migrations(port).unwrap_or_default();
    rec.at = updates::now_utc();
    ops::save_record(&rec, out);
    ops::log_line(&format!("{} -> {to}: updated ({})", rec.from, rec.by));
    ops::notify(&format!("Sovrel updated from {} to {to}.", rec.from), out);
    Ok(i32::from(!os::update_components(&to, out)))
}

/// The update's changes after the backup. Any error rolls back.
fn apply(target: &str, port: u16, out: &Out) -> Res<()> {
    say(out, "Stopping Sovrel");
    ops::stop()?;
    say(out, format!("Migrating the database with {target}"));
    let m = ops::migrate(target, port)?;
    if !m.trim().is_empty() {
        say(out, format!("    {}", m.trim()));
    }
    say(out, format!("Switching to {target}"));
    release::point_current(target)?;
    os::register(target)?;
    say(out, "Starting Sovrel");
    ops::start(HEALTHY_WITHIN)?;
    os::restart_others();
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Automatic updates
// ---------------------------------------------------------------------------------------------

#[derive(serde::Serialize, serde::Deserialize, Default)]
struct SavedPolicy {
    policy: String,
    window: Option<String>,
}

pub fn saved_policy() -> (Policy, Option<(u32, u32)>) {
    let s: SavedPolicy = std::fs::read_to_string(ops::policy_file())
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    (
        Policy::parse(&s.policy).unwrap_or(Policy::Off),
        s.window.as_deref().and_then(updates::parse_window),
    )
}

/// `update policy off|patch|all [--window HH:MM-HH:MM]`.
fn policy(f: &Flags, out: &Out) -> Res<()> {
    ops::require_install()?;
    let Some(word) = f.words.get(1) else {
        let (p, w) = saved_policy();
        say(
            out,
            format!(
                "Automatic updates: {}{}",
                p.name(),
                w.map(|(a, b)| format!(
                    ", {:02}:{:02}-{:02}:{:02} UTC",
                    a / 60,
                    a % 60,
                    b / 60,
                    b % 60
                ))
                .unwrap_or_default()
            ),
        );
        return Ok(());
    };
    let p = Policy::parse(word).ok_or("the policy is off, patch or all")?;
    if let Some(w) = &f.window
        && updates::parse_window(w).is_none()
    {
        return Err("the window is HH:MM-HH:MM in UTC, such as 03:00-05:00".into());
    }
    let saved = SavedPolicy {
        policy: p.name().into(),
        window: f.window.clone(),
    };
    let text = serde_json::to_string_pretty(&saved).map_err(|e| e.to_string())?;
    os::write_private(&ops::policy_file(), text.as_bytes())?;
    os::schedule(p != Policy::Off)?;
    // The command on the server wins over the IT page's switch: it turns that on again.
    let told = ops::pg_port().and_then(|port| {
        ops::put_status(
            port,
            &serde_json::json!({ "policy": p.name(), "window": f.window, "paused": false }),
        )
    });
    if told.is_err() && p != Policy::Off {
        say(
            out,
            "    warning: couldn't tell the IT page: the database didn't take it. If automatic updates are turned off there, they stay off; run this again when Sovrel is running.",
        );
    }
    say(
        out,
        match p {
            Policy::Off => "Automatic updates are off.".to_string(),
            _ => format!(
                "Automatic updates: {}{}. Checked by {}.{}",
                if p == Policy::Patch {
                    "patch releases only (such as 0.7.0 to 0.7.1)"
                } else {
                    "all releases"
                },
                f.window
                    .as_ref()
                    .map(|w| format!(", between {w} UTC"))
                    .unwrap_or_default(),
                os::SCHEDULE,
                if ops::hand_update_done() {
                    ""
                } else {
                    " They start after one update has finished by hand."
                }
            ),
        },
    );
    Ok(())
}

/// The IT page's switch, unless an update is waiting to be finished.
fn switched_off(last: Option<&LastUpdate>) -> Res<bool> {
    if last.is_some_and(LastUpdate::unfinished) {
        return Ok(false);
    }
    ops::switched_off()
}

/// `update auto`: decide whether to look, stage the newest release, and hand over to its own
/// `sovrel update --auto`, so the newest code drives the update.
fn auto_launch(out: &Out) -> Res<i32> {
    ops::require_install()?;
    let (p, window) = saved_policy();
    if p == Policy::Off {
        say(out, "Automatic updates are off (sovrel update policy).");
        return Ok(0);
    }
    if let Some(w) = window
        && !updates::in_window(w, updates::minute_now_utc())
    {
        say(out, "Outside the update window.");
        return Ok(0);
    }
    if !ops::hand_update_done() {
        say(
            out,
            "Waiting for one update by hand before updating automatically.",
        );
        return Ok(0);
    }
    let last = ops::load_record();
    if switched_off(last.as_ref())? {
        say(out, updates::SWITCHED_OFF);
        return Ok(0);
    }
    let current = release::current().ok_or("no current release")?;
    // The signed list first: a release the policy doesn't allow isn't downloaded.
    let staged = release::look(None, out)?;
    if last.as_ref().is_some_and(LastUpdate::may_be_running) {
        say(out, STILL_RUNNING);
        return Ok(0);
    }
    if staged.version == current && last.as_ref().is_some_and(|l| l.cut_off(&current)) {
        // It was allowed when it started. This program is the new release already.
        return update(Some(&current), &flags(&[])?, true, out);
    }
    if staged.version == current {
        say(out, format!("Already on {current}."));
        return Ok(i32::from(!os::update_components(&current, out)));
    }
    let (Some(cur), Some(tgt)) = (
        release::semver_of(&current),
        release::semver_of(&staged.version),
    ) else {
        return Err("can't read the versions".into());
    };
    if tgt < cur {
        say(out, newer_than_newest(&current, &staged.version));
        return Ok(i32::from(!os::update_components(&current, out)));
    }
    if !p.allows(&cur, &tgt) {
        let why = format!(
            "{} is more than a patch release, and the update policy is patch releases only",
            staged.version
        );
        say(out, format!("Not updating automatically: {why}."));
        ops::notify_once(
            &staged.version,
            &format!(
                "Sovrel {} is out, but it can't be installed automatically: {why}. Run sovrel update on the host.",
                staged.version
            ),
            out,
        );
        return Ok(0);
    }
    if let Some(why) = last.and_then(|l| l.already_tried(&staged.version)) {
        say(out, tried_before(&staged.version, why));
        return Ok(0);
    }
    release::stage(&staged, out)?;
    say(out, format!("Handing over to {}", staged.version));
    let status = Command::new(release::dir(&staged.version).join(os::EXE))
        .args(["update", &staged.version, "--auto"])
        .status()
        .map_err(|e| e.to_string())?;
    Ok(status.code().unwrap_or(1))
}

// ---------------------------------------------------------------------------------------------
// rollback
// ---------------------------------------------------------------------------------------------

pub fn rollback_main(args: &[String]) -> i32 {
    if args
        .iter()
        .any(|a| a == "-h" || a == "--help" || a == "help")
    {
        print!("{}", os::words(ROLLBACK_HELP));
        return 0;
    }
    let out = Out::default();
    finish(flags(args).and_then(|f| rollback(&f, &out)))
}

/// What rollback would do.
struct RollbackPlan {
    last: LastUpdate,
    restore: Option<ops::Backup>,
}

fn rollback_plan() -> Res<RollbackPlan> {
    ops::require_install()?;
    let last = ops::load_record().ok_or(
        "there's no finished update to undo: rollback needs an update made by sovrel update",
    )?;
    let current = release::current().unwrap_or_default();
    // Cut off after the switch to the new release: undoing it is the same as undoing a finished one.
    let cut_off = last.cut_off(&current);
    if (last.result != "updated" && !cut_off) || last.undone_at.is_some() {
        return Err(format!(
            "the last update ({} → {}) is {}, so there's nothing to roll back",
            last.from,
            last.to,
            if last.undone_at.is_some() {
                "already undone"
            } else {
                last.result.as_str()
            }
        ));
    }
    if current != last.to {
        return Err(format!(
            "this host runs {current}, not {} as the last update left it",
            last.to
        ));
    }
    if !release::dir(&last.from).join(os::EXE).is_file() {
        return Err(format!(
            "{} is no longer in {}: install it again with sovrel update {}",
            last.from,
            os::releases_dir().display(),
            last.from
        ));
    }
    // What a cut-off update did to the database wasn't recorded, so look.
    let changed_db = if cut_off {
        ops::pg_port()
            .and_then(ops::migrations)
            .map_or(true, |m| m != last.migrations_before)
    } else {
        last.ran_migrations()
    };
    let restore = if changed_db {
        let name = last.backup.clone().ok_or(
            "the update ran migrations, but which backup was taken before it isn't known. Restore it by hand: sovrel restore",
        )?;
        Some(
            ops::backups()
                .into_iter()
                .find(|b| b.name == name)
                .ok_or_else(|| {
                    format!(
                        "{name}, the backup taken before the update, is no longer in {}",
                        os::backups_dir().display()
                    )
                })?,
        )
    } else {
        None
    };
    Ok(RollbackPlan { last, restore })
}

/// The backup secret key for an encrypted backup: from the file given, or pasted in the
/// terminal. It stays in memory.
fn backup_key(given: Option<&PathBuf>) -> Res<String> {
    let text = match given {
        Some(p) => std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()))?,
        None => {
            if !std::io::stdin().is_terminal() {
                return Err(
                    "the backup is encrypted: give the backup secret key with --key-file".into(),
                );
            }
            print!(
                "The backup secret key (AGE-SECRET-KEY-…), from the file age-keygen wrote at setup: "
            );
            let _ = std::io::stdout().flush();
            let mut line = String::new();
            let _ = std::io::stdin().lock().read_line(&mut line);
            line
        }
    };
    secret_key(&text).ok_or_else(|| match given {
        Some(p) => format!("{} has no age secret key", p.display()),
        None => "that isn't an age secret key".into(),
    })
}

/// The first age secret key in a key file, or in a pasted line.
fn secret_key(text: &str) -> Option<String> {
    text.trim_start_matches('\u{feff}')
        .lines()
        .map(str::trim)
        .find(|l| {
            l.starts_with("AGE-SECRET-KEY-")
                && l.chars()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '-')
        })
        .map(str::to_string)
}

fn rollback(f: &Flags, out: &Out) -> Res<i32> {
    let plan = rollback_plan()?;
    let last = &plan.last;
    let age = updates::hours_since(&last.at)
        .map(|h| match h {
            0 => "less than an hour ago".to_string(),
            1 => "an hour ago".into(),
            h if h < 48 => format!("{h} hours ago"),
            h => format!("{} days ago", h / 24),
        })
        .unwrap_or_else(|| "at an unknown time".into());
    match &plan.restore {
        None => say(
            out,
            format!(
                "Roll back {} → {}: the update ({age}) ran no database migrations, so {} starts again and nothing is lost.",
                last.to, last.from, last.from
            ),
        ),
        Some(b) => say(
            out,
            format!(
                "Roll back {} → {}: the update ({age}) changed the database, so {} (taken just before it) is restored. Everything written since the update is lost. The database as it is now is backed up first.",
                last.to, last.from, b.name
            ),
        ),
    }
    if f.check {
        return Ok(0);
    }
    let key = match &plan.restore {
        Some(b) if b.encrypted => Some(backup_key(f.key_file.as_ref())?),
        _ => None,
    };
    if !f.yes && !confirm("Roll back now?") {
        say(out, "Nothing changed.");
        return Ok(3);
    }
    let port = ops::pg_port()?;
    if let Some(b) = &plan.restore {
        os::superuser_ready()?;
        say(out, "Backing up the database as it is now");
        ops::backup_now(out)?;
        ops::stop()?;
        say(out, format!("Restoring {}", b.name));
        ops::restore_dump(&os::backups_dir().join(&b.name), key.as_deref(), port, out)?;
    } else {
        ops::stop()?;
    }
    say(out, format!("Switching to {}", last.from));
    release::point_current(&last.from)?;
    if let Err(e) = os::register(&last.from) {
        say(
            out,
            format!(
                "    warning: {} didn't register its services: {e}",
                last.from
            ),
        );
    }
    if let Err(e) = ops::start(HEALTHY_WITHIN) {
        // Back to the release the update left; it migrates nothing it doesn't know.
        release::point_current(&last.to)?;
        let _ = os::register(&last.to);
        let again = if plan.restore.is_some() {
            ops::migrate(&last.to, port).and_then(|_| ops::start(HEALTHY_WITHIN))
        } else {
            ops::start(HEALTHY_WITHIN)
        };
        ops::log_line(&format!("{} -> {}: rollback failed", last.to, last.from));
        return Err(match again {
            Ok(()) => format!(
                "{} didn't start ({e}). Sovrel is back on {} and running.",
                last.from, last.to
            ),
            Err(e2) => format!(
                "{} didn't start ({e}), and neither did {} again: {e2}",
                last.from, last.to
            ),
        });
    }
    os::restart_others();
    let mut rec = last.clone();
    rec.undone_at = Some(updates::now_utc());
    rec.result = "undone".into();
    ops::save_record(&rec, out);
    ops::log_line(&format!("{} -> {}: undone", last.to, last.from));
    ops::notify(
        &format!("Sovrel rolled back from {} to {}.", last.to, last.from),
        out,
    );
    say(out, format!("Sovrel is back on {} and healthy.", last.from));
    Ok(0)
}

// ---------------------------------------------------------------------------------------------
// restore
// ---------------------------------------------------------------------------------------------

pub fn restore_main(args: &[String]) -> i32 {
    if args
        .iter()
        .any(|a| a == "-h" || a == "--help" || a == "help")
    {
        print!("{}", os::words(RESTORE_HELP));
        return 0;
    }
    let out = Out::default();
    finish(flags(args).and_then(|f| restore(&f, &out)))
}

fn size(bytes: u64) -> String {
    match bytes {
        b if b >= 1_000_000_000 => format!("{:.1} GB", b as f64 / 1e9),
        b if b >= 1_000_000 => format!("{:.1} MB", b as f64 / 1e6),
        b => format!("{} kB", b.div_ceil(1000)),
    }
}

fn restore(f: &Flags, out: &Out) -> Res<i32> {
    ops::require_install()?;
    let Some(name) = f.words.first() else {
        let list = ops::backups();
        if list.is_empty() {
            say(
                out,
                format!("No backups in {}.", os::backups_dir().display()),
            );
        }
        for b in list {
            say(
                out,
                format!(
                    "{}  {}{}",
                    b.name,
                    size(b.bytes),
                    if b.encrypted { "" } else { "  (not encrypted)" }
                ),
            );
        }
        return Ok(0);
    };
    if !ops::valid_backup_name(name) {
        return Err(format!(
            "\"{name}\" isn't a backup name: run sovrel restore to list them"
        ));
    }
    let b = ops::backups()
        .into_iter()
        .find(|b| &b.name == name)
        .ok_or_else(|| format!("{name} isn't in {}", os::backups_dir().display()))?;
    say(
        out,
        format!(
            "Restore {}: the database as it is now is backed up first, then replaced by this backup. Changes since it was taken are lost.",
            b.name
        ),
    );
    if f.check {
        return Ok(0);
    }
    let key = if b.encrypted {
        Some(backup_key(f.key_file.as_ref())?)
    } else {
        None
    };
    if !f.yes && !confirm("Restore now?") {
        say(out, "Nothing changed.");
        return Ok(3);
    }
    os::superuser_ready()?;
    let port = ops::pg_port()?;
    say(out, "Backing up the database as it is now");
    ops::backup_now(out)?;
    ops::stop()?;
    let restored = ops::restore_dump(&os::backups_dir().join(&b.name), key.as_deref(), port, out);
    // A backup from an older release may be behind this one's schema.
    let current = release::current().unwrap_or_default();
    let started = restored
        .clone()
        .and_then(|_| ops::migrate(&current, port))
        .and_then(|_| ops::start(HEALTHY_WITHIN));
    if let Err(e) = started {
        let _ = ops::start(HEALTHY_WITHIN);
        return Err(e);
    }
    ops::log_line(&format!("restored {}", b.name));
    say(
        out,
        format!("Restored {}; Sovrel is up and healthy.", b.name),
    );
    Ok(0)
}

// ---------------------------------------------------------------------------------------------
// status
// ---------------------------------------------------------------------------------------------

pub fn status_main(args: &[String]) -> i32 {
    let json = args.iter().any(|a| a == "--json");
    let units = os::services();
    let current = release::current();
    let healthy = super::cmd::healthy(ops::local_port());
    let newest = ops::backups().into_iter().next();
    let last = ops::load_record();
    let (p, w) = saved_policy();
    let switch = (p != Policy::Off)
        .then(|| ops::switched_off().ok())
        .flatten();
    if json {
        let v = serde_json::json!({
            "release": current,
            "releases": release::on_disk(),
            "healthy": healthy,
            "units": units.iter().map(|(u, s)| serde_json::json!({"unit": u, "state": s})).collect::<Vec<_>>(),
            "newest_backup": newest.as_ref().map(|b| &b.name),
            "last_update": last,
            "policy": p.name(),
            // null when the database can't say, or nothing is set up.
            "switched_off": switch,
            "postgres": pgmove::summary(),
            "window": w.map(|(a, b)| format!("{:02}:{:02}-{:02}:{:02}", a / 60, a % 60, b / 60, b % 60)),
        });
        println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
        return if healthy { 0 } else { 1 };
    }
    println!(
        "Sovrel {} — {}",
        current.as_deref().unwrap_or("(not installed)"),
        if healthy { "healthy" } else { "NOT healthy" }
    );
    for (u, s) in &units {
        println!("  {u:<28} {s}");
    }
    println!(
        "  newest backup               {}",
        newest.map(|b| b.name).unwrap_or_else(|| "none".into())
    );
    if let Some(l) = last {
        println!(
            "  last update                 {} → {}: {} ({}, {})",
            l.from, l.to, l.result, l.by, l.at
        );
    }
    println!(
        "  automatic updates           {}{}",
        p.name(),
        if switch == Some(true) {
            ", turned off on the IT page"
        } else {
            ""
        }
    );
    if let Some(pg) = pgmove::summary() {
        println!("  postgres                    {pg}");
    }
    if healthy { 0 } else { 1 }
}

const BACKUP_HELP: &str = "\
sovrel backup: back up the database now, beside the daily backup.

It is encrypted, kept and copied off this server like the daily ones. `sovrel restore` lists them.
";

/// `sovrel backup`
pub fn backup_main(args: &[String]) -> i32 {
    if args.iter().any(|a| a == "-h" || a == "--help") {
        print!("{BACKUP_HELP}");
        return 0;
    }
    if let Some(bad) = args.first() {
        eprintln!("sovrel backup: unknown option {bad}\n\n{BACKUP_HELP}");
        return 2;
    }
    match ops::require_install().and_then(|()| ops::backup_now(&Out::default())) {
        Ok(_) => 0,
        Err(e) => {
            eprintln!("sovrel backup: {e}");
            1
        }
    }
}

/// For `sovrel doctor`: the releases, the last update, and automatic updates.
pub fn checks(v: &mut Vec<Check>) {
    let releases = release::on_disk();
    ok(v, format!("releases on disk: {}", releases.join(", ")));
    match ops::load_record() {
        Some(l) if l.result == updates::ROLLED_BACK => warn(
            v,
            format!(
                "last update: {} → {} failed and was rolled back at {}: {}",
                l.from, l.to, l.at, l.message
            ),
        ),
        Some(l) if l.result == updates::STARTED => warn(
            v,
            format!(
                "last update: {} → {} started at {} and hasn't finished. If it isn't running any more, run sovrel update {} again",
                l.from, l.to, l.at, l.to
            ),
        ),
        Some(l) => ok(
            v,
            format!(
                "last update: {} → {}, {} ({}, {})",
                l.from, l.to, l.result, l.by, l.at
            ),
        ),
        None => {}
    }
    let policy = saved_policy().0;
    let (p, unit) = (policy.name(), os::SCHEDULE_NAME);
    match (policy == Policy::Off, os::scheduled()) {
        (true, false) => ok(v, "automatic updates: off"),
        (true, true) => warn(
            v,
            format!("automatic updates: off, but {unit} is on (sovrel update policy off)"),
        ),
        (false, true) if ops::switched_off() == Ok(true) => ok(
            v,
            format!("automatic updates: {p}, turned off on the IT page"),
        ),
        (false, true) => ok(v, format!("automatic updates: {p}")),
        (false, false) => warn(
            v,
            format!("automatic updates: {p}, but {unit} isn't on (sovrel update policy {p})"),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(s: &[&str]) -> Vec<String> {
        s.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn options() {
        let f = flags(&a(&["v0.7.1", "-y", "--key-file", "/k"])).unwrap();
        assert!(f.yes && !f.check);
        assert_eq!(f.words, ["v0.7.1"]);
        assert_eq!(f.key_file, Some(PathBuf::from("/k")));
        let f = flags(&a(&["policy", "patch", "--window", "03:00-05:00"])).unwrap();
        assert_eq!(f.words, ["policy", "patch"]);
        assert_eq!(f.window.as_deref(), Some("03:00-05:00"));
        assert!(flags(&a(&["--key-file"])).is_err());
        assert!(flags(&a(&["--force"])).is_err());
        assert_eq!(flags(&a(&["v0.7.1", "--auto"])).unwrap().words, ["v0.7.1"]);
    }

    #[test]
    fn keys_from_files_and_pastes() {
        let key = "AGE-SECRET-KEY-PQ-1AAA";
        let file = format!("\u{feff}# created: today\r\n# public key: age1pq1x\r\n{key}\r\n");
        assert_eq!(secret_key(&file).as_deref(), Some(key));
        assert_eq!(secret_key(&format!("  {key}\n")).as_deref(), Some(key));
        assert_eq!(secret_key("age1pq1x"), None);
        assert_eq!(secret_key("AGE-SECRET-KEY-1 $(x)"), None);
    }

    #[test]
    fn sizes() {
        assert_eq!(size(512), "1 kB");
        assert_eq!(size(5_200_000), "5.2 MB");
    }
}
