// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! Sovrel on a Linux host without Docker (docs/design/bare-metal.md): `sovrel setup` installs it
//! as a systemd service, `sovrel doctor` checks the install, and `update`, `rollback`, `restore`,
//! `status`, `logs` and `upgrade postgres` operate it.

// Linux only: Windows and macOS run Sovrel in Docker.
#[cfg(unix)]
pub mod doctor;
#[cfg(unix)]
pub mod ops;
#[cfg(unix)]
pub mod pgp;
#[cfg(unix)]
pub mod pgupgrade;
#[cfg(unix)]
pub mod release;
#[cfg(unix)]
pub mod render;
#[cfg(unix)]
pub mod setup;
#[cfg(unix)]
pub mod sys;
#[cfg(unix)]
pub mod update;
#[cfg(unix)]
pub mod web;

/// `sovrel setup …`
pub fn setup_main(args: &[String]) -> i32 {
    #[cfg(unix)]
    {
        setup::main(args)
    }
    #[cfg(not(unix))]
    {
        let _ = args;
        eprintln!(
            "sovrel setup installs Sovrel on a Linux host; on this system, use the installer image"
        );
        2
    }
}

/// `sovrel doctor …`
pub fn doctor_main(args: &[String]) -> i32 {
    #[cfg(unix)]
    {
        doctor::main(args)
    }
    #[cfg(not(unix))]
    {
        let _ = args;
        eprintln!(
            "sovrel doctor checks a Linux install; for Docker, use the installer image's doctor"
        );
        2
    }
}

/// `sovrel update | rollback | restore | status | logs | upgrade …`
pub fn operate_main(command: &str, args: &[String]) -> i32 {
    #[cfg(unix)]
    {
        let help = args.iter().any(|a| a == "-h" || a == "--help");
        if matches!(command, "update" | "rollback" | "restore")
            && !help
            && let Err(e) = pgupgrade::guard()
        {
            eprintln!("sovrel: {e}");
            return 1;
        }
        match command {
            "upgrade" => pgupgrade::main(args),
            "update" => update::update_main(args),
            "rollback" => update::rollback_main(args),
            "restore" => update::restore_main(args),
            "status" => update::status_main(args),
            _ => update::logs_main(args),
        }
    }
    #[cfg(not(unix))]
    {
        let _ = args;
        eprintln!(
            "sovrel {command} operates a Linux install; for Docker, use the installer image's {command}"
        );
        2
    }
}

/// What `admin`, `mfa-reset` and `superadmin` need on a Linux install made by `sovrel setup`, when
/// root runs them without their own settings: the database as its owner over the socket (root's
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
    #[cfg(not(unix))]
    {
        Vec::new()
    }
}
