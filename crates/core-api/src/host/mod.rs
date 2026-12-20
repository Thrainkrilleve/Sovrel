// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! Sovrel on a Linux host without Docker (docs/design/bare-metal.md): `sovrel setup` installs it
//! as a systemd service, `sovrel doctor` checks the install.

// Linux only: Windows and macOS run Sovrel in Docker.
#[cfg(unix)]
pub mod doctor;
#[cfg(unix)]
pub mod pgp;
#[cfg(unix)]
pub mod render;
#[cfg(unix)]
pub mod setup;
#[cfg(unix)]
pub mod sys;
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
