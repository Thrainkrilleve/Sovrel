// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! Menus in the terminal, for `docker run -it` with no command: arrow keys and Enter.

use dialoguer::theme::ColorfulTheme;
use dialoguer::{Confirm, Input, Password, Select};

use crate::docker::{Ctx, Res};
use crate::envfile;
use crate::report::{Report, Terminal};
use crate::{auto, doctor, export, history, ops, restore, update};

enum Item {
    Install,
    Status,
    Update,
    Rollback,
    Policy,
    Doctor,
    Backup,
    Export,
    BackupKey,
    Restore,
    Start,
    Logs,
    Browser,
    Quit,
}

pub fn run(ctx: &Ctx) -> Res<()> {
    let theme = ColorfulTheme::default();
    let r = Terminal;
    loop {
        let st = ops::state(ctx);
        let version = st.installer_version.clone().unwrap_or_else(|| "?".into());
        println!();
        if !st.mounted {
            return Err(
                "nothing is mounted at /work. Add -v \"${PWD}:/work\" to the docker run line."
                    .into(),
            );
        }
        if let Err(e) = &st.docker {
            r.warn(e);
        }
        let mut items: Vec<(Item, String)> = Vec::new();
        if !st.installed {
            println!("Sovrel installer {version}. This folder has no install yet.");
            items.push((Item::Install, "Install Sovrel in this folder".into()));
        } else {
            let cur = st.current_version.clone().unwrap_or_else(|| "?".into());
            println!("Sovrel installer {version}. This folder runs Sovrel {cur}.");
            items.push((Item::Status, "Status".into()));
            if st.update_available {
                items.push((Item::Update, format!("Update to {version}")));
            } else {
                items.push((Item::Update, "Check for an update".into()));
            }
            if history::rollback_plan(ctx).is_ok() {
                items.push((Item::Rollback, "Undo the last update".into()));
            }
            items.push((Item::Policy, "Automatic updates".into()));
            items.push((Item::Doctor, "Check this install (doctor)".into()));
            items.push((Item::Backup, "Back up now".into()));
            items.push((Item::Export, "Copy a backup somewhere else".into()));
            if !st.backup_key {
                items.push((Item::BackupKey, "Set up the backup key".into()));
            }
            items.push((Item::Restore, "Restore a backup".into()));
            items.push((Item::Start, "Start Sovrel (or restart what changed)".into()));
            items.push((Item::Logs, "Show Sovrel's log".into()));
        }
        items.push((Item::Browser, "Use the browser page instead".into()));
        items.push((Item::Quit, "Quit".into()));

        let labels: Vec<&str> = items.iter().map(|(_, l)| l.as_str()).collect();
        let Some(pick) = Select::with_theme(&theme)
            .with_prompt("What would you like to do?")
            .items(&labels)
            .default(0)
            .interact_opt()
            .map_err(|e| e.to_string())?
        else {
            return Ok(());
        };
        let result = match items[pick].0 {
            Item::Install => install(ctx, &theme),
            Item::Status => status(ctx),
            Item::Update => do_update(ctx, &theme),
            Item::Rollback => do_rollback(ctx, &theme),
            Item::Policy => do_policy(ctx, &theme),
            Item::Doctor => {
                let f = doctor::run(ctx);
                f.show(&r);
                if !f.failed() {
                    r.ok("Nothing failed.");
                }
                Ok(())
            }
            Item::Backup => ops::backup_now(ctx, &r),
            Item::Export => do_export(ctx, &theme),
            Item::BackupKey => backup_key(ctx, &theme),
            Item::Restore => do_restore(ctx, &theme),
            Item::Start => ops::start(ctx, &r),
            Item::Logs => ops::logs(ctx, 100).map(|t| println!("{t}")),
            Item::Browser => return crate::web::serve(ctx),
            Item::Quit => return Ok(()),
        };
        if let Err(e) = result {
            r.error(&e);
        }
    }
}

fn install(ctx: &Ctx, theme: &ColorfulTheme) -> Res<()> {
    let mut given = Vec::new();
    if let Some(place) = ops::default_project_taken()? {
        Terminal.warn(&format!(
            "Another Sovrel install already runs on this Docker (from {place}). This one needs a \
             name and a port of its own, so it can't take over that install."
        ));
        let name: String = Input::with_theme(theme)
            .with_prompt("Name for this install (lowercase letters, digits, dashes)")
            .default("test".into())
            .interact_text()
            .map_err(|e| e.to_string())?;
        let free = ops::free_port()?;
        let port: u16 = Input::with_theme(theme)
            .with_prompt("Port on this computer (must be free)")
            .default(free)
            .validate_with(|p: &u16| match ops::port_taken_by(*p, None) {
                Ok(Some(other)) => Err(format!("port {p} is already used by {other}")),
                Ok(None) => Ok(()),
                Err(e) => Err(e),
            })
            .interact_text()
            .map_err(|e| e.to_string())?;
        given.push(("INSTALL_NAME", name.trim().to_string()));
        given.push(("INSTALL_PORT", port.to_string()));
    }
    crate::init::run(ctx, true, &given)?;
    if Confirm::with_theme(theme)
        .with_prompt("Start Sovrel now?")
        .default(true)
        .interact()
        .map_err(|e| e.to_string())?
    {
        ops::start(ctx, &Terminal)?;
        Terminal.info("Now open the setup link shown above and sign in with your main character.");
    }
    Ok(())
}

fn status(ctx: &Ctx) -> Res<()> {
    let s = ops::status(ctx)?;
    let r = Terminal;
    r.step(&format!(
        "Sovrel {}",
        s.version.unwrap_or_else(|| "?".into())
    ));
    if let Some(url) = s.public_url {
        r.info(&format!("Address: {url}"));
    }
    for svc in &s.services {
        let health = if svc.health.is_empty() {
            String::new()
        } else {
            format!(", {}", svc.health)
        };
        r.info(&format!("{:<12} {}{health}", svc.service, svc.state));
    }
    r.info(&format!(
        "Newest backup here: {}",
        s.newest_backup
            .unwrap_or_else(|| "none in this folder".into())
    ));
    if s.warnings.is_empty() {
        r.ok("Everything looks fine.");
    }
    for w in s.warnings {
        r.warn(&w);
    }
    Ok(())
}

fn do_update(ctx: &Ctx, theme: &ColorfulTheme) -> Res<()> {
    let r = Terminal;
    let plan = update::plan(ctx)?;
    if let Some(why) = &plan.blocked {
        r.warn(why);
        return Ok(());
    }
    if plan.up_to_date {
        r.ok(&format!(
            "Sovrel is on {}, the newest this installer knows. Run the installer with --pull always to get a newer one.",
            plan.current
        ));
        if let Some(why) = update::not_running(ctx) {
            r.warn(&why);
        }
        return Ok(());
    }
    r.step(&format!("Update {} → {}", plan.current, plan.target));
    for c in &plan.changed {
        r.info(&format!("{} will be recreated", c.service));
    }
    let mut answers = update::Answers::default();
    if let Some(image) = &plan.sovrel_image {
        r.warn(&format!(".env sets SOVREL_IMAGE={image}. An old release's image would keep Sovrel on the old version."));
        answers.keep_sovrel_image = Some(
            Confirm::with_theme(theme)
                .with_prompt("Keep SOVREL_IMAGE?")
                .default(false)
                .interact()
                .map_err(|e| e.to_string())?,
        );
    }
    for s in &plan.new_settings {
        if s.required {
            if !s.about.is_empty() {
                r.info(&s.about);
            }
            let v: String = Input::with_theme(theme)
                .with_prompt(format!("New setting {}", s.key))
                .interact_text()
                .map_err(|e| e.to_string())?;
            answers.values.insert(s.key.clone(), v);
        } else {
            r.info(&format!(
                "New setting {} = {}",
                s.key,
                if s.default.is_empty() {
                    "(empty)"
                } else {
                    &s.default
                }
            ));
        }
    }
    if plan.interrupted {
        r.warn("This update was interrupted. This finishes it; Undo the last update goes back instead.");
    } else {
        r.info("A backup and a rollback copy are taken first. If the new release isn't healthy, everything goes back.");
    }
    if !Confirm::with_theme(theme)
        .with_prompt(if plan.interrupted {
            "Finish the update now?"
        } else {
            "Update now?"
        })
        .default(true)
        .interact()
        .map_err(|e| e.to_string())?
    {
        return Ok(());
    }
    update::run(ctx, &plan, &answers, &r).map(|_| ())
}

fn do_restore(ctx: &Ctx, theme: &ColorfulTheme) -> Res<()> {
    let r = Terminal;
    let backups = restore::list(ctx)?;
    if backups.is_empty() {
        r.warn("There are no backups in the backup folder. A backup downloaded from the off-site copy goes there first.");
        return Ok(());
    }
    let labels: Vec<String> = backups
        .iter()
        .map(|b| {
            format!(
                "{}  {}{}",
                b.name,
                restore::size(b.bytes),
                if b.encrypted { "" } else { "  (not encrypted)" }
            )
        })
        .collect();
    let Some(pick) = Select::with_theme(theme)
        .with_prompt("Which backup? (newest first, Esc to go back)")
        .items(&labels)
        .default(0)
        .interact_opt()
        .map_err(|e| e.to_string())?
    else {
        return Ok(());
    };
    let backup = &backups[pick];
    let key = if backup.encrypted {
        Some(
            Password::with_theme(theme)
                .with_prompt("Backup secret key (AGE-SECRET-KEY-…, not shown)")
                .interact()
                .map_err(|e| e.to_string())?,
        )
    } else {
        None
    };
    r.warn(&format!(
        "This replaces everything in the database with {}. Changes since that backup are lost. A backup of the database as it is now is taken first, and Sovrel stops while the restore runs.",
        backup.name
    ));
    if !Confirm::with_theme(theme)
        .with_prompt(format!("Restore {} now?", backup.name))
        .default(false)
        .interact()
        .map_err(|e| e.to_string())?
    {
        return Ok(());
    }
    restore::run(ctx, &backup.name, key.as_deref(), &r).map(|_| ())
}

fn backup_key(ctx: &Ctx, theme: &ColorfulTheme) -> Res<()> {
    let secret = ops::make_backup_key(ctx, &Terminal)?;
    println!();
    println!("================================================================================");
    println!(" SAVE THIS NOW, in a password manager, away from this server.");
    println!(" Backup secret key. Only this decrypts your backups. It is not stored here.");
    println!();
    println!("   {secret}");
    println!("================================================================================");
    loop {
        let answer: String = Input::with_theme(theme)
            .with_prompt("Type saved when it is stored")
            .interact_text()
            .map_err(|e| e.to_string())?;
        if answer.trim() == "saved" {
            break;
        }
    }
    print!("\x1b[2J\x1b[H");
    Ok(())
}

/// Picks a backup from the list, newest first. `None` when there are none or Esc was pressed.
fn pick_backup(
    theme: &ColorfulTheme,
    backups: &[restore::Backup],
    prompt: &str,
) -> Res<Option<usize>> {
    if backups.is_empty() {
        Terminal.warn("There are no backups in the backup folder.");
        return Ok(None);
    }
    let labels: Vec<String> = backups
        .iter()
        .map(|b| {
            format!(
                "{}  {}{}",
                b.name,
                restore::size(b.bytes),
                if b.encrypted { "" } else { "  (not encrypted)" }
            )
        })
        .collect();
    Select::with_theme(theme)
        .with_prompt(prompt)
        .items(&labels)
        .default(0)
        .interact_opt()
        .map_err(|e| e.to_string())
}

fn do_export(ctx: &Ctx, theme: &ColorfulTheme) -> Res<()> {
    let backups = restore::list(ctx)?;
    let Some(pick) = pick_backup(
        theme,
        &backups,
        "Which backup? (newest first, Esc to go back)",
    )?
    else {
        return Ok(());
    };
    Terminal.info("A folder in the install folder (exports), or a full path on this computer such as /mnt/usb or D:\\Backups. It must already be shared with Docker.");
    let folder: String = Input::with_theme(theme)
        .with_prompt("Copy to")
        .default(export::DEFAULT_FOLDER.trim_start_matches("./").into())
        .interact_text()
        .map_err(|e| e.to_string())?;
    export::run(ctx, &backups[pick].name, Some(&folder), &Terminal).map(|_| ())
}

fn do_rollback(ctx: &Ctx, theme: &ColorfulTheme) -> Res<()> {
    let r = Terminal;
    let plan = history::rollback_plan(ctx)?;
    let last = &plan.last;
    r.step(&format!("Undo the update {} → {}", last.from, last.to));
    match &plan.backup {
        Some(b) => r.warn(&format!(
            "The update changed the database, so the backup taken just before it ({b}) is restored. Everything written since the update{} is lost. A backup of the database as it is now is taken first.",
            plan.hours.map(|h| format!(" ({h} hours)")).unwrap_or_default()
        )),
        None => r.info("The update didn't change the database, so nothing is lost."),
    }
    let key = if plan.encrypted {
        Some(
            Password::with_theme(theme)
                .with_prompt("Backup secret key (AGE-SECRET-KEY-…, not shown)")
                .interact()
                .map_err(|e| e.to_string())?,
        )
    } else {
        None
    };
    if !Confirm::with_theme(theme)
        .with_prompt(format!("Roll back to {} now?", last.from))
        .default(false)
        .interact()
        .map_err(|e| e.to_string())?
    {
        return Ok(());
    }
    history::rollback(ctx, key.as_deref(), &r)
}

fn do_policy(ctx: &Ctx, theme: &ColorfulTheme) -> Res<()> {
    let env = ctx.read(&ctx.env_file())?;
    let (current, _) = auto::saved(&env);
    let choices = [
        (auto::Policy::Off, "Off: I update by hand"),
        (
            auto::Policy::Patch,
            "Patch releases only (0.6.8 to 0.6.9), at night",
        ),
        (auto::Policy::All, "Every release, at night"),
    ];
    let labels: Vec<&str> = choices.iter().map(|c| c.1).collect();
    let Some(pick) = Select::with_theme(theme)
        .with_prompt("Automatic updates")
        .items(&labels)
        .default(choices.iter().position(|c| c.0 == current).unwrap_or(0))
        .interact_opt()
        .map_err(|e| e.to_string())?
    else {
        return Ok(());
    };
    let policy = choices[pick].0;
    let window = if policy == auto::Policy::Off {
        None
    } else {
        let w: String = Input::with_theme(theme)
            .with_prompt("Window, 24-hour clock in UTC (empty for any time)")
            .default(
                envfile::get(&env, "UPDATE_WINDOW")
                    .filter(|w| !w.is_empty())
                    .unwrap_or_else(|| "03:00-05:00".into()),
            )
            .allow_empty(true)
            .validate_with(|w: &String| {
                if w.trim().is_empty() || auto::parse_window(w).is_some() {
                    Ok(())
                } else {
                    Err("like 03:00-05:00")
                }
            })
            .interact_text()
            .map_err(|e| e.to_string())?;
        Some(w)
    };
    auto::set_policy(ctx, policy, window.as_deref(), &Terminal)
}
