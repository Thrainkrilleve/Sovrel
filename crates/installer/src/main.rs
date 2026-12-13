// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! The Sovrel installer: install, update, back up and check on Sovrel, from a page in the
//! browser, menus in the terminal, or plain commands. See docs/design/installer.md.
//!
//!   docker run --rm -it -p 127.0.0.1:9000:9000 -v "${PWD}:/work" \
//!     -v /var/run/docker.sock:/var/run/docker.sock ghcr.io/thrainkrilleve/sovrel-installer:latest

mod docker;
mod envfile;
mod menu;
mod ops;
mod report;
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
  status               What's running, and the newest backup
  backup               A backup now, with its offsite copy
  backup-key           Make a backup key pair for an install that has none
  start                Download the images and start Sovrel
  logs [--tail N]      Sovrel's log
";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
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
        "init" | "upgrade" => {
            // The shell installer handles these itself, questions and all.
            return match Command::new("sh").arg(ctx.script()).args(&args).status() {
                Ok(s) if s.success() => ExitCode::SUCCESS,
                Ok(_) => ExitCode::FAILURE,
                Err(e) => {
                    r.error(&e.to_string());
                    ExitCode::FAILURE
                }
            };
        }
        "update" => cli_update(&ctx, rest, tty),
        "status" => ops::status(&ctx).and_then(|s| {
            println!(
                "{}",
                serde_json::to_string_pretty(&s).map_err(|e| e.to_string())?
            );
            Ok(())
        }),
        "backup" => ops::backup_now(&ctx, &r),
        "backup-key" => ops::make_backup_key(&ctx, &r).map(|secret| {
            println!();
            println!(
                "Backup secret key. Save it in a password manager now; it is not stored here:"
            );
            println!();
            println!("  {secret}");
            println!();
        }),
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
        "help" | "--help" | "-h" => {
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
        return Ok(());
    }
    r.step(&format!("Update {} → {}", plan.current, plan.target));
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
        print!("Update now? A backup and a rollback copy are taken first. [y/N] ");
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
