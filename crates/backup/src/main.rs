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

const USAGE: &str = "usage: sovrel-backup [now | prune | fetch <name.dump.age> | health | list [--json] | export <name> <folder> | restore <file>]";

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
        "help" | "--help" | "-h" => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!("{USAGE}");
            ExitCode::from(2)
        }
    }
}
