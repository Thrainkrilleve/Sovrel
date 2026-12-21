// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! Operating a Linux install (docs/design/bare-metal.md, "`sovrel update`", "Rollback",
//! "Automatic updates"): `update`, `update policy`, `update auto`, `rollback`, `restore`,
//! `status` and `logs`.
//!
//! An update stages the new release next to the running one, backs up, takes a rollback copy,
//! stops Sovrel, migrates with the new binary, switches `current`, has the new binary write its
//! unit files, and starts it. If anything fails it puts the database and the release back in the
//! same run. The rules match the installer image's, and so does the record the IT page reads.

use std::io::{BufRead as _, IsTerminal as _, Write as _};
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

use sovrel_setup::updates::{self, LastUpdate, Policy};

use super::ops;
use super::release;
use super::render as r;
use super::setup::Out;
use super::sys::{self, Res};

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
            // Read by update_main: the run the timer started, in the new release.
            "--auto" => {}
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
        print!("{UPDATE_HELP}");
        return 0;
    }
    let out = Out::default();
    finish((|| {
        let f = flags(args)?;
        let auto = args.iter().any(|a| a == "--auto");
        match f.words.first().map(String::as_str) {
            Some("policy") => policy(&f, &out).map(|_| 0),
            Some("auto") => auto_launch(&out),
            Some(v) if f.words.len() == 1 => update(Some(v), &f, auto, &out),
            None => update(None, &f, auto, &out),
            Some(_) => Err("usage: sovrel update [VERSION] [--yes] [--check]".into()),
        }
    })())
}

/// An update by hand (`auto` false) or by the timer, in the release being installed.
fn update(want: Option<&str>, f: &Flags, auto: bool, out: &Out) -> Res<i32> {
    ops::require_install()?;
    let current = release::current().ok_or("no current release")?;
    say(out, "Looking for the release");
    let staged = release::fetch(want, out)?;
    let target = staged.version.clone();
    say(out, format!("    {target}: {}", staged.checked));
    if target == current {
        say(out, format!("Already on {current}."));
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
    }
    let older = release::semver_of(&target) < release::semver_of(&current);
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
        ..Default::default()
    };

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
                    format!("the update failed ({e}), and so did restoring the database: {e2}. The backup taken before it is in {}.", r::BACKUPS)
                })?;
                say(out, "    the database is back as it was");
            } else {
                say(out, "    no migrations ran, so the database stays as it is");
            }
            release::point_current(&current)?;
            if let Err(u) = ops::write_units(&current) {
                say(
                    out,
                    format!("    warning: {current} didn't write its unit files: {u}"),
                );
            }
            sys::systemctl(&["daemon-reload"])?;
            ops::start(HEALTHY_WITHIN).map_err(|e2| {
                format!("the update failed ({e}), and {current} didn't start again either: {e2}")
            })?;
            say(
                out,
                format!(
                    "Sovrel is back on {current} and healthy. Nothing was lost: the database is as it was just before the update."
                ),
            );
            rec.result = "rolled back".into();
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
                "Sovrel update to {target} failed and was rolled back to {current}: {}",
                rec.message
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
    }
    Ok(code)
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
    ops::write_units(target)?;
    sys::systemctl(&["daemon-reload"])?;
    say(out, "Starting Sovrel");
    ops::start(HEALTHY_WITHIN)?;
    let _ = sys::systemctl(&["try-restart", "sovrel-backup.timer"]);
    if sys::unit_enabled("sovrel-cloudflared.service") {
        let _ = sys::systemctl(&["try-restart", "sovrel-cloudflared.service"]);
    }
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

fn saved_policy() -> (Policy, Option<(u32, u32)>) {
    let s: SavedPolicy = std::fs::read_to_string(ops::POLICY)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    (
        Policy::parse(&s.policy).unwrap_or(Policy::Off),
        s.window.as_deref().and_then(updates::parse_window),
    )
}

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
    sys::write_file(ops::POLICY, text.as_bytes(), "root", "root", 0o600, true)?;
    if p == Policy::Off {
        let _ = sys::systemctl(&["disable", "--now", UPDATE_TIMER]);
    } else {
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
        sys::systemctl(&["enable", "--now", UPDATE_TIMER])?;
    }
    if let Ok(port) = ops::pg_port() {
        let _ = ops::put_status(
            port,
            &serde_json::json!({ "policy": p.name(), "window": f.window }),
        );
    }
    say(
        out,
        match p {
            Policy::Off => "Automatic updates are off.".to_string(),
            _ => format!(
                "Automatic updates: {}{}. An hourly timer ({UPDATE_TIMER}) checks.{}",
                if p == Policy::Patch {
                    "patch releases only (such as 0.7.0 to 0.7.1)"
                } else {
                    "all releases"
                },
                f.window
                    .as_ref()
                    .map(|w| format!(", between {w} UTC"))
                    .unwrap_or_default(),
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
    let current = release::current().ok_or("no current release")?;
    // The signed list first: a release the policy doesn't allow isn't downloaded.
    let staged = release::look(None, out)?;
    if staged.version == current {
        say(out, format!("Already on {current}."));
        return Ok(0);
    }
    let (Some(cur), Some(tgt)) = (
        release::semver_of(&current),
        release::semver_of(&staged.version),
    ) else {
        return Err("can't read the versions".into());
    };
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
    release::stage(&staged, out)?;
    say(out, format!("Handing over to {}", staged.version));
    let status = Command::new(release::dir(&staged.version).join("sovrel"))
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
        print!("{ROLLBACK_HELP}");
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
    if last.result != "updated" || last.undone_at.is_some() {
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
    let current = release::current().unwrap_or_default();
    if current != last.to {
        return Err(format!(
            "this host runs {current}, not {} as the last update left it",
            last.to
        ));
    }
    if !release::dir(&last.from).join("sovrel").is_file() {
        return Err(format!(
            "{} is no longer in {}: install it again with sovrel update {}",
            last.from,
            release::RELEASES_DIR,
            last.from
        ));
    }
    let restore = if last.ran_migrations() {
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
                        r::BACKUPS
                    )
                })?,
        )
    } else {
        None
    };
    Ok(RollbackPlan { last, restore })
}

/// The backup secret key for an encrypted backup: the file given, or pasted in the terminal
/// into a file only root can read, in memory-backed storage.
struct Key(PathBuf, bool);

impl Drop for Key {
    fn drop(&mut self) {
        if self.1 {
            let _ = std::fs::remove_file(&self.0);
        }
    }
}

fn backup_key(given: Option<&PathBuf>) -> Res<Key> {
    if let Some(p) = given {
        let text = std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()))?;
        if !text.contains("AGE-SECRET-KEY-") {
            return Err(format!("{} has no age secret key", p.display()));
        }
        return Ok(Key(p.clone(), false));
    }
    if !std::io::stdin().is_terminal() {
        return Err("the backup is encrypted: give the backup secret key with --key-file".into());
    }
    print!("The backup secret key (AGE-SECRET-KEY-…), from the file age-keygen wrote at setup: ");
    let _ = std::io::stdout().flush();
    let mut line = String::new();
    let _ = std::io::stdin().lock().read_line(&mut line);
    let key = line.trim();
    if !key.starts_with("AGE-SECRET-KEY-")
        || !key
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '-')
    {
        return Err("that isn't an age secret key".into());
    }
    let dir = if std::path::Path::new("/dev/shm").is_dir() {
        "/dev/shm"
    } else {
        r::STATE
    };
    let path = PathBuf::from(format!("{dir}/sovrel-key-{}", std::process::id()));
    sys::write_file(
        &path.to_string_lossy(),
        format!("{key}\n").as_bytes(),
        "root",
        "root",
        0o600,
        true,
    )?;
    Ok(Key(path, true))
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
        say(out, "Backing up the database as it is now");
        ops::backup_now(out)?;
        ops::stop()?;
        say(out, format!("Restoring {}", b.name));
        ops::restore_dump(
            &PathBuf::from(r::BACKUPS).join(&b.name),
            key.as_ref().map(|k| k.0.as_path()),
            port,
            out,
        )?;
    } else {
        ops::stop()?;
    }
    say(out, format!("Switching to {}", last.from));
    release::point_current(&last.from)?;
    if let Err(e) = ops::write_units(&last.from) {
        say(
            out,
            format!(
                "    warning: {} didn't write its unit files: {e}",
                last.from
            ),
        );
    }
    sys::systemctl(&["daemon-reload"])?;
    if let Err(e) = ops::start(HEALTHY_WITHIN) {
        // Back to the release the update left; it migrates nothing it doesn't know.
        release::point_current(&last.to)?;
        let _ = ops::write_units(&last.to);
        let _ = sys::systemctl(&["daemon-reload"]);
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
        print!("{RESTORE_HELP}");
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
            say(out, format!("No backups in {}.", r::BACKUPS));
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
        .ok_or_else(|| format!("{name} isn't in {}", r::BACKUPS))?;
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
    let port = ops::pg_port()?;
    say(out, "Backing up the database as it is now");
    ops::backup_now(out)?;
    ops::stop()?;
    let restored = ops::restore_dump(
        &PathBuf::from(r::BACKUPS).join(&b.name),
        key.as_ref().map(|k| k.0.as_path()),
        port,
        out,
    );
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
// status and logs
// ---------------------------------------------------------------------------------------------

pub fn status_main(args: &[String]) -> i32 {
    let json = args.iter().any(|a| a == "--json");
    let units = [
        "sovrel.service",
        "sovrel-backup.timer",
        "sovrel-cloudflared.service",
        UPDATE_TIMER,
        "caddy.service",
    ];
    let units: Vec<(String, String)> = units
        .iter()
        .filter(|u| sys::unit_enabled(u) || sys::unit_active(u))
        .map(|u| {
            let state = sys::run(Command::new("systemctl").args(["is-active", u]))
                .unwrap_or_else(|e| e.lines().last().unwrap_or("unknown").to_string());
            (u.to_string(), state.trim().to_string())
        })
        .collect();
    let current = release::current();
    let healthy = sys::healthy(ops::local_port());
    let newest = ops::backups().into_iter().next();
    let last = ops::load_record();
    let (p, w) = saved_policy();
    if json {
        let v = serde_json::json!({
            "release": current,
            "releases": release::on_disk(),
            "healthy": healthy,
            "units": units.iter().map(|(u, s)| serde_json::json!({"unit": u, "state": s})).collect::<Vec<_>>(),
            "newest_backup": newest.as_ref().map(|b| &b.name),
            "last_update": last,
            "policy": p.name(),
            "postgres": super::pgupgrade::summary(),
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
    println!("  automatic updates           {}", p.name());
    if let Some(pg) = super::pgupgrade::summary() {
        println!("  postgres                    {pg}");
    }
    if healthy { 0 } else { 1 }
}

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
    fn units_name_the_current_release() {
        assert!(update_service().contains("ExecStart=/opt/sovrel/current/sovrel update auto\n"));
        assert!(update_timer().contains("OnCalendar=hourly\n"));
    }

    #[test]
    fn sizes() {
        assert_eq!(size(512), "1 kB");
        assert_eq!(size(5_200_000), "5.2 MB");
    }
}
