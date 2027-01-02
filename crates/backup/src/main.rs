// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! `sovrel-backup`:
//!
//! ```text
//! sovrel-backup                 run forever: back up at BACKUP_HOUR (UTC) every day, and once
//!                               at start when the newest daily backup is over a day old
//! sovrel-backup now             one backup now, then exit
//! sovrel-backup prune           delete old daily backups (other names are kept)
//! sovrel-backup fetch <name>    download one encrypted backup from the object store
//! sovrel-backup health          the healthcheck
//! sovrel-backup list [--json]   the backups in the folder, newest first
//! sovrel-backup export <name> <folder>
//!                               copy one backup, as it is, into a folder
//! sovrel-backup restore <file>  restore one backup into PGDATABASE
//! ```

use std::process::ExitCode;

use sovrel_backup::restore;
use sovrel_backup::run::{self, Job, log};
use sovrel_backup::settings::{Settings, process_env};

const USAGE: &str = "usage: sovrel-backup [now | prune | fetch <name.dump.age> | health | list [--json] | export <name> <folder> | restore <file> | service]";

fn main() -> ExitCode {
    // Dumps and keys are readable by their owner only.
    #[cfg(unix)]
    // SAFETY: umask only changes this process's file creation mask.
    unsafe {
        libc::umask(0o077);
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cmd = args.first().map(String::as_str).unwrap_or("");
    let env = &process_env;

    // Before any command runs: asking what one does never does it.
    if args.iter().any(|a| a == "-h" || a == "--help") {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }

    if cmd == "service" {
        #[cfg(windows)]
        return windows_service();
        #[cfg(not(windows))]
        {
            eprintln!(
                "sovrel-backup service is the Windows service. On Linux a systemd timer runs `sovrel-backup now`."
            );
            return ExitCode::from(2);
        }
    }

    if cmd == "restore" {
        let (Some(file), None) = (args.get(1), args.get(2)) else {
            eprintln!("usage: sovrel-backup restore <file.dump.age | file.dump>");
            return ExitCode::from(2);
        };
        let s = match Settings::from_env(env) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("restore: {e}");
                return ExitCode::FAILURE;
            }
        };
        return match restore::restore(&s, env, std::path::Path::new(file)) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("restore: {e}");
                ExitCode::FAILURE
            }
        };
    }

    let s = match Settings::from_env(env) {
        Ok(s) => s,
        Err(e) => {
            log(&e);
            return ExitCode::FAILURE;
        }
    };
    let rt = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => {
            log(&e.to_string());
            return ExitCode::FAILURE;
        }
    };
    let job = Job { s, env };
    let ok = |r: bool| {
        if r {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        }
    };
    match cmd {
        "" | "run" => rt.block_on(job.daemon()),
        "now" => ok(run::wait_for_db() && rt.block_on(job.backup()).is_ok()),
        "prune" => {
            run::prune(&job.s);
            ExitCode::SUCCESS
        }
        "health" => match run::health(&job.s) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                println!("{e}");
                ExitCode::FAILURE
            }
        },
        "fetch" => match args.get(1) {
            None => {
                log("usage: sovrel-backup fetch <name.dump.age>");
                ExitCode::from(2)
            }
            Some(name) => match rt.block_on(job.fetch(name)) {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    log(&e);
                    ExitCode::FAILURE
                }
            },
        },
        "list" => {
            let l = run::list(&job.s);
            if args.iter().any(|a| a == "--json") {
                println!(
                    "{}",
                    serde_json::to_string(&l).unwrap_or_else(|_| "[]".into())
                );
            } else {
                for e in &l {
                    println!(
                        "{}\t{}\t{}",
                        e.name,
                        e.bytes,
                        if e.encrypted {
                            "encrypted"
                        } else {
                            "not encrypted"
                        }
                    );
                }
            }
            ExitCode::SUCCESS
        }
        "export" => match (args.get(1), args.get(2)) {
            (Some(name), Some(folder)) => {
                match run::export(&job.s, name, std::path::Path::new(folder)) {
                    Ok(to) => {
                        println!("{}", to.display());
                        ExitCode::SUCCESS
                    }
                    Err(e) => {
                        eprintln!("export: {e}");
                        ExitCode::FAILURE
                    }
                }
            }
            _ => {
                eprintln!("usage: sovrel-backup export <name> <folder>");
                ExitCode::from(2)
            }
        },
        "help" => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!("{USAGE}");
            ExitCode::from(2)
        }
    }
}

/// `sovrel-backup service`: the SovrelBackup Windows service, which backs up at `BACKUP_HOUR`
/// like the Docker backup container. Its settings come from `C:\ProgramData\Sovrel\backup.env`
/// (sovrel-winsvc). The backup runs on its own thread, as it waits on `pg_dump`; a stop ends the
/// service at once, and a backup it cut short is taken again at the next start.
#[cfg(windows)]
fn windows_service() -> ExitCode {
    let ran = sovrel_winsvc::run(&sovrel_winsvc::BACKUP, env!("CARGO_PKG_VERSION"), |stop| {
        let s = Settings::from_env(&process_env)?;
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| e.to_string())?;
        let (died_tx, died_rx) = tokio::sync::oneshot::channel::<String>();
        std::thread::Builder::new()
            .name("backup".into())
            .spawn(move || {
                let job = Job {
                    s,
                    env: &process_env,
                };
                let msg = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    match tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                    {
                        Ok(rt) => {
                            rt.block_on(job.daemon());
                        }
                        Err(e) => e.to_string(),
                    }
                })) {
                    Ok(e) => {
                        log(&e);
                        format!("the backup daemon exited: {e}")
                    }
                    Err(p) => {
                        let what = p
                            .downcast_ref::<&str>()
                            .map(|s| (*s).to_string())
                            .or_else(|| p.downcast_ref::<String>().cloned())
                            .unwrap_or_else(|| "a panic".into());
                        format!("the backup daemon crashed: {what}")
                    }
                };
                let _ = died_tx.send(msg);
            })
            .map_err(|e| e.to_string())?;
        rt.block_on(async {
            tokio::select! {
                _ = stop.wait() => Ok(()),
                msg = died_rx => Err(msg.unwrap_or_else(|_| "the backup daemon exited".into())),
            }
        })
    });
    match ran {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("sovrel-backup: {e}");
            ExitCode::FAILURE
        }
    }
}
