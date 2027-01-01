// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! The Sovrel installer: install, update, back up and check on Sovrel, from a page in the
//! browser, menus in the terminal, or plain commands. See docs/design/installer.md.
//!
//!   docker run --rm -it -p 127.0.0.1:9000:9000 -v "${PWD}:/work" \
//!     -v /var/run/docker.sock:/var/run/docker.sock ghcr.io/thrainkrilleve/sovrel-installer:latest

mod auto;
mod docker;
mod doctor;
mod envfile;
mod export;
mod history;
mod init;
mod menu;
mod ops;
mod report;
mod restore;
mod update;
mod web;

use std::io::{IsTerminal, Write};
use std::process::{Command, ExitCode};

use docker::{Ctx, Res};
use report::{Report, Terminal};

const HELP: &str = "\
Sovrel installer

With no command: menus in a terminal (docker run -it), or the browser page without one.

  menu                 Menus in the terminal
  ui                   The browser page (prints a link to open)
  init                 New install in this folder (asks questions, or reads -e answers)
  upgrade              Move docker-compose.yml and .env to this release, nothing else
  update [--check] [--yes] [--keep-image yes|no]
                       Update: check signatures, back up, update, check health, and roll
                       back if the new release isn't healthy. New required settings are read
                       from -e NAME=value
  update policy off|patch|all [--window HH:MM-HH:MM]
                       Automatic updates: none, patch releases only, or every release, in a
                       window (UTC). Writes the hourly schedule and prints how to turn it on
  update auto          What the schedule runs: checks the policy and the window, then updates
                       with the newest installer once its signature checks out
  rollback [--check] [--yes]
                       Undo the last update: the release before it, and, when the update
                       changed the database, the backup taken just before it (later changes
                       are lost). Reads the backup secret key like restore
  doctor [--json]      Check the settings, services, address, disk, backups, clock and image
                       signatures. Exit code 0 means nothing failed
  status               What's running, and the newest backup
  backup               A backup now, with its offsite copy
  backup list          The backups in the backup folder
  backup export <name> [<folder>]
                       Copy one backup out, still encrypted: to exports/ in the install
                       folder, or to a folder on this computer such as /mnt/usb
  backup-key           Make a backup key pair for an install that has none
  restore [<name>] [--yes]
                       With no name, list the backups. With one, back up the database as it
                       is now, then replace it with that backup. Asks for the backup secret
                       key, or reads it from -e BACKUP_KEY
  start                Check the settings, download the images and start Sovrel
  logs [--tail N]      Sovrel's log
";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // Before any command runs: asking what one does never does it.
    if args.iter().any(|a| a == "-h" || a == "--help") {
        print!("{HELP}");
        return ExitCode::SUCCESS;
    }
    let ctx = Ctx::new();
    let tty = std::io::stdin().is_terminal() && std::io::stdout().is_terminal();
    let cmd = args
        .first()
        .map(String::as_str)
        .unwrap_or(if tty { "menu" } else { "ui" });
    let rest = &args[args.len().min(1)..];
    let r = Terminal;
    let result: Res<()> = match cmd {
        "menu" => menu::run(&ctx),
        "ui" | "web" => web::serve(&ctx),
        "init" => init::run(&ctx, tty, &[]),
        "upgrade" => {
            // The shell installer handles this itself, questions and all.
            return match Command::new("sh").arg(ctx.script()).args(&args).status() {
                Ok(s) if s.success() => ExitCode::SUCCESS,
                Ok(_) => ExitCode::FAILURE,
                Err(e) => {
                    r.error(&e.to_string());
                    ExitCode::FAILURE
                }
            };
        }
        "update" if rest.first().map(String::as_str) == Some("policy") => cli_policy(&ctx, &rest[1..]),
        "update" if rest.first().map(String::as_str) == Some("auto") => auto::launch(&ctx, &r),
        "update" if rest.iter().any(|a| a == "--auto") => auto::apply(&ctx, &r),
        "update" => cli_update(&ctx, rest, tty),
        "rollback" => cli_rollback(&ctx, rest, tty),
        "doctor" => {
            let f = doctor::run(&ctx);
            if rest.iter().any(|a| a == "--json") {
                // Only the JSON on standard output, so a script can read it; the exit code
                // says whether anything failed.
                println!(
                    "{}",
                    serde_json::to_string_pretty(&f).map_err(|e| e.to_string()).unwrap_or_default()
                );
                let _ = std::io::stdout().flush();
                return if f.failed() {
                    ExitCode::FAILURE
                } else {
                    ExitCode::SUCCESS
                };
            }
            f.show(&r);
            if f.failed() {
                Err("doctor found problems; the lines marked ✗ say what to do".into())
            } else {
                Ok(())
            }
        }
        "status" => ops::status(&ctx).and_then(|s| {
            println!(
                "{}",
                serde_json::to_string_pretty(&s).map_err(|e| e.to_string())?
            );
            Ok(())
        }),
        "backup" if rest.first().map(String::as_str) == Some("list") => list_backups(&ctx),
        "backup" if rest.first().map(String::as_str) == Some("export") => {
            let args: Vec<&String> = rest[1..].iter().filter(|a| !a.starts_with("--")).collect();
            match args.first() {
                None => Err("which backup? Run backup list for the names.".into()),
                Some(name) => {
                    export::run(&ctx, name, args.get(1).map(|s| s.as_str()), &r).map(|_| ())
                }
            }
        }
        "backup" => ops::backup_now(&ctx, &r),
        // The secret key is shown once and never stored. Only on a terminal: run without one
        // (plain `docker run`, a script), it would end up in Docker's log or the script's.
        // Refused before the key is made, so no install is left with a key nobody saw.
        "backup-key" if !tty => Err(
            "backup-key shows the secret key once, so it needs a terminal. Add -it to the docker run line, or use the menu or the page.".into(),
        ),
        "backup-key" => ops::make_backup_key(&ctx, &r).map(|secret| {
            println!();
            println!(
                "Backup secret key. Save it in a password manager now; it is not stored here:"
            );
            println!();
            println!("  {secret}");
            println!();
        }),
        "restore" => cli_restore(&ctx, rest, tty),
        "start" => ops::start(&ctx, &r),
        "logs" => {
            let tail = rest
                .iter()
                .position(|a| a == "--tail")
                .and_then(|i| rest.get(i + 1))
                .and_then(|n| n.parse().ok())
                .unwrap_or(200);
            ops::logs(&ctx, tail).map(|t| print!("{t}"))
        }
        "help" => {
            print!("{HELP}");
            Ok(())
        }
        other => Err(format!("unknown command {other}. Run help for the list.")),
    };
    let _ = std::io::stdout().flush();
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            r.error(&e);
            ExitCode::FAILURE
        }
    }
}

fn list_backups(ctx: &Ctx) -> Res<()> {
    let backups = restore::list(ctx)?;
    if backups.is_empty() {
        Terminal.info("There are no backups in the backup folder.");
    }
    for b in &backups {
        println!(
            "{}  {}{}",
            b.name,
            restore::size(b.bytes),
            if b.encrypted { "" } else { "  (not encrypted)" }
        );
    }
    Ok(())
}

/// The backup secret key: `-e BACKUP_KEY`, or asked for on a terminal.
fn secret_key(tty: bool) -> Res<String> {
    if let Some(k) = std::env::var("BACKUP_KEY")
        .ok()
        .filter(|k| !k.trim().is_empty())
    {
        return Ok(k);
    }
    if !tty {
        return Err(
            "add -e BACKUP_KEY to the docker run line, with the backup secret key in that variable"
                .into(),
        );
    }
    dialoguer::Password::new()
        .with_prompt("Backup secret key (AGE-SECRET-KEY-…, not shown)")
        .interact()
        .map_err(|e| e.to_string())
}

/// Asks `question` on a terminal, unless --yes was given. False means stop.
fn confirmed(rest: &[String], tty: bool, question: &str) -> Res<bool> {
    if rest.iter().any(|a| a == "--yes") {
        return Ok(true);
    }
    if !tty {
        return Err("add --yes to do this without a terminal".into());
    }
    print!("{question} [y/N] ");
    let _ = std::io::stdout().flush();
    let mut line = String::new();
    let _ = std::io::stdin().read_line(&mut line);
    Ok(matches!(line.trim(), "y" | "yes"))
}

fn cli_policy(ctx: &Ctx, rest: &[String]) -> Res<()> {
    let policy = rest
        .first()
        .and_then(|p| auto::Policy::parse(p).filter(|_| !p.is_empty()))
        .ok_or("say which: update policy off, update policy patch, or update policy all")?;
    let window = rest
        .iter()
        .position(|a| a == "--window")
        .and_then(|i| rest.get(i + 1))
        .map(String::as_str);
    auto::set_policy(ctx, policy, window, &Terminal)
}

fn cli_rollback(ctx: &Ctx, rest: &[String], tty: bool) -> Res<()> {
    let r = Terminal;
    let plan = history::rollback_plan(ctx)?;
    let last = &plan.last;
    let age = plan
        .hours
        .map(|h| {
            if h < 1 {
                "less than an hour ago".to_string()
            } else {
                format!("{h} hours ago")
            }
        })
        .unwrap_or_else(|| "at an unknown time".into());
    r.step(&format!(
        "Roll back {} → {} (updated {age}, by {})",
        last.to, last.from, last.by
    ));
    if let Some(b) = &plan.backup {
        r.warn(&format!(
            "The update changed the database, so {} can't run on it as it is. The backup taken just before the update, {b}, is restored: everything written since the update ({age}) is lost. A backup of the database as it is now is taken first.",
            last.from
        ));
    } else {
        r.info("The update didn't change the database, so nothing is lost.");
    }
    if rest.iter().any(|a| a == "--check") {
        return Ok(());
    }
    let key = if plan.encrypted {
        Some(secret_key(tty)?)
    } else {
        None
    };
    if !confirmed(rest, tty, &format!("Roll back to {} now?", last.from))? {
        return Ok(());
    }
    history::rollback(ctx, key.as_deref(), &r)
}

fn cli_restore(ctx: &Ctx, rest: &[String], tty: bool) -> Res<()> {
    let r = Terminal;
    let Some(name) = rest.iter().find(|a| !a.starts_with("--")) else {
        return list_backups(ctx);
    };
    let backup = restore::list(ctx)?
        .into_iter()
        .find(|b| &b.name == name)
        .ok_or_else(|| {
            format!("there's no backup named {name}. Run restore with no name for the list.")
        })?;
    let key = if backup.encrypted {
        Some(secret_key(tty)?)
    } else {
        None
    };
    r.warn(&format!(
        "This replaces everything in the database with {name}. Changes since that backup are lost. A backup of the database as it is now is taken first."
    ));
    if !confirmed(
        rest,
        tty,
        &format!("Restore {name} now? Sovrel stops while it runs."),
    )? {
        return Ok(());
    }
    restore::run(ctx, name, key.as_deref(), &r).map(|_| ())
}

fn cli_update(ctx: &Ctx, rest: &[String], tty: bool) -> Res<()> {
    let r = Terminal;
    let flag = |f: &str| rest.iter().any(|a| a == f);
    let value = |f: &str| {
        rest.iter()
            .position(|a| a == f)
            .and_then(|i| rest.get(i + 1))
            .cloned()
    };
    let plan = update::plan(ctx)?;
    if let Some(why) = &plan.blocked {
        return Err(why.clone());
    }
    if plan.up_to_date {
        r.ok(&format!("Already on {}.", plan.current));
        if let Some(why) = update::not_running(ctx) {
            r.warn(&why);
        }
        return Ok(());
    }
    r.step(&format!("Update {} → {}", plan.current, plan.target));
    if plan.interrupted {
        r.warn("This update was interrupted. Running it again finishes it; rollback undoes it. If another terminal is still running it, wait for that one.");
    }
    for c in &plan.changed {
        r.info(&format!("{}: {} → {}", c.service, c.from, c.to));
    }
    for s in &plan.new_settings {
        r.info(&format!(
            "New setting {}{}",
            s.key,
            if s.required { " (needs a value)" } else { "" }
        ));
    }
    if flag("--check") {
        return Ok(());
    }
    let mut answers = update::Answers::default();
    if plan.sovrel_image.is_some() {
        let v = value("--keep-image").or_else(|| std::env::var("KEEP_SOVREL_IMAGE").ok());
        answers.keep_sovrel_image = match v.as_deref() {
            Some("yes") => Some(true),
            Some("no") => Some(false),
            _ => {
                return Err(
                    ".env sets SOVREL_IMAGE. Add --keep-image yes or --keep-image no.".into(),
                );
            }
        };
    }
    for s in plan.new_settings.iter().filter(|s| s.required) {
        match std::env::var(&s.key) {
            Ok(v) if !v.trim().is_empty() => {
                answers.values.insert(s.key.clone(), v);
            }
            _ => {
                return Err(format!(
                    "{} needs a value: add -e {}=... to the docker run line",
                    s.key, s.key
                ));
            }
        }
    }
    if !flag("--yes") {
        if !tty {
            return Err("add --yes to update without a terminal".into());
        }
        if plan.interrupted {
            print!("Finish the update now? [y/N] ");
        } else {
            print!("Update now? A backup and a rollback copy are taken first. [y/N] ");
        }
        let _ = std::io::stdout().flush();
        let mut line = String::new();
        let _ = std::io::stdin().read_line(&mut line);
        if !matches!(line.trim(), "y" | "yes") {
            return Ok(());
        }
    }
    let outcome = update::run(ctx, &plan, &answers, &r)?;
    if outcome.rolled_back {
        return Err(outcome.message);
    }
    Ok(())
}
