// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! Sovrel on a Linux or Windows host without Docker (docs/design/bare-metal.md): `sovrel setup`
//! installs it as a service, `sovrel doctor` checks the install, and `update`, `rollback`,
//! `restore`, `status`, `logs`, `components` and `upgrade postgres` operate it.

// Shared by Linux and Windows. macOS runs Sovrel in Docker; it compiles the Linux side.
pub mod change;
pub mod check;
pub mod cmd;
pub mod flow;
pub mod ops;
pub mod pgmove;
pub mod release;
pub mod site;
pub mod update;
pub mod web;

// The same names on both systems: what setup needs, what operating needs, PostgreSQL's servers.
#[cfg(unix)]
use {osunix as os, pgupgrade as pg, setup as platform};
#[cfg(windows)]
use {win as platform, winops as os, winpg as pg};

#[cfg(windows)]
pub mod win;
#[cfg(windows)]
pub mod wincomp;
#[cfg(windows)]
pub mod windoctor;
#[cfg(windows)]
pub mod winops;
#[cfg(windows)]
pub mod winpg;
#[cfg(any(windows, test))]
pub mod winrender;

// Linux only.
#[cfg(unix)]
pub mod doctor;
#[cfg(unix)]
pub mod osunix;
#[cfg(unix)]
pub mod pgp;
#[cfg(unix)]
pub mod pgupgrade;
#[cfg(unix)]
pub mod render;
#[cfg(unix)]
pub mod setup;
#[cfg(unix)]
pub mod sys;

/// `sovrel setup …`
pub fn setup_main(args: &[String]) -> i32 {
    flow::main(args)
}

/// `sovrel doctor …`
pub fn doctor_main(args: &[String]) -> i32 {
    check::main(args)
}

/// `sovrel update | rollback | restore | backup | status | logs | components | upgrade …`
pub fn operate_main(command: &str, args: &[String]) -> i32 {
    let help = args.iter().any(|a| a == "-h" || a == "--help");
    if matches!(
        command,
        "update" | "rollback" | "restore" | "backup" | "components"
    ) && !help
        && let Err(e) = pgmove::guard()
    {
        eprintln!("sovrel: {e}");
        return 1;
    }
    match command {
        "upgrade" => pgmove::main(args),
        "update" => update::update_main(args),
        "rollback" => update::rollback_main(args),
        "restore" => update::restore_main(args),
        "backup" => update::backup_main(args),
        "status" => update::status_main(args),
        "components" => os::components_main(args),
        _ => os::logs_main(args),
    }
}

/// What `admin`, `mfa-reset` and `superadmin` need on an install made by `sovrel setup`. On
/// Windows see [`win::account_env`]. On Linux, when root runs them without their own settings: the database as its owner over the socket (root's
/// `peer` mapping), the vault key's credential file, and `PUBLIC_URL`. Returns the variables to
/// set; nothing on Docker, for other users, or when `DATABASE_URL` is already given.
pub fn account_env() -> Vec<(&'static str, String)> {
    #[cfg(unix)]
    {
        let given = |k: &str| {
            std::env::var_os(k).is_some() || std::env::var_os(format!("{k}_FILE")).is_some()
        };
        if !sys::is_root() || given("DATABASE_URL") {
            return Vec::new();
        }
        let Ok(text) = std::fs::read_to_string(render::ENV_FILE) else {
            return Vec::new();
        };
        let Ok(port) = ops::pg_port() else {
            return Vec::new();
        };
        let mut v = vec![
            (
                "DATABASE_URL",
                render::database_url(render::OWNER_ROLE, port),
            ),
            // So the commands' own hints name `sudo sovrel …`, as the service's unit does.
            ("SOVREL_INSTALL", "bare-metal".to_string()),
        ];
        if !given("VAULT_MASTER_KEYS") {
            v.push((
                "VAULT_MASTER_KEYS_FILE",
                format!("{}/{}", render::CREDS, render::CRED_VAULT),
            ));
        }
        if std::env::var_os("PUBLIC_URL").is_none()
            && let Some(url) = sovrel_setup::envfile::get(&text, "PUBLIC_URL")
        {
            v.push(("PUBLIC_URL", url));
        }
        v
    }
    #[cfg(windows)]
    {
        win::account_env()
    }
    #[cfg(not(any(unix, windows)))]
    {
        Vec::new()
    }
}
