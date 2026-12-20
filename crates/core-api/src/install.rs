// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! What kind of install this process runs in, for the IT page, its cheat sheet, the hints in
//! warnings and telemetry. The Sovrel image sets `SOVREL_INSTALL=docker`; the systemd unit that
//! `sovrel setup` writes sets `bare-metal`. Anything else (`cargo run`, a hand-made service) is
//! `other`, and its hints are Docker's, the documented default.

use serde::Serialize;
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Install {
    Docker,
    BareMetal,
    Other,
}

fn parse(v: Option<&str>) -> Install {
    match v.map(str::trim) {
        Some("docker") => Install::Docker,
        Some("bare-metal") => Install::BareMetal,
        _ => Install::Other,
    }
}

pub fn kind() -> Install {
    static KIND: OnceLock<Install> = OnceLock::new();
    *KIND.get_or_init(|| parse(std::env::var("SOVREL_INSTALL").ok().as_deref()))
}

/// A command the server tells an operator to run, in this install's words.
#[derive(Clone, Copy, Debug)]
pub enum Hint {
    BackupLog,
    BackupRunning,
    Doctor,
    SovrelLog,
    SuperadminGrant,
    TunnelRestart,
    TunnelStop,
    Migrate,
    Rollback,
}

impl Install {
    /// How an operator runs `core-api admin`, for the local admin commands' own messages.
    pub fn admin_cli(self) -> &'static str {
        match self {
            Install::BareMetal => "sudo sovrel admin",
            _ => "core-api admin",
        }
    }

    pub fn hint(self, h: Hint) -> &'static str {
        if self == Install::BareMetal {
            return match h {
                Hint::BackupLog => "Check the backup's log: sudo sovrel logs --backup.",
                Hint::BackupRunning => {
                    "Check that the backup timer is on: systemctl status sovrel-backup.timer."
                }
                Hint::Doctor => "Run sudo sovrel doctor, then sudo sovrel update again.",
                Hint::SovrelLog => "the Sovrel log (sudo sovrel logs)",
                Hint::SuperadminGrant => "sudo sovrel superadmin grant \"Your Main Name\"",
                Hint::TunnelRestart => {
                    "cloudflared runs as its own service. Restart it with: sudo systemctl restart sovrel-cloudflared"
                }
                Hint::TunnelStop => {
                    "The connector is a separate service. Stop it with: sudo systemctl stop sovrel-cloudflared"
                }
                Hint::Migrate => {
                    "Run the migrations as the schema owner: on a Linux install, sudo sovrel setup \
                     (a repair run) or sudo sovrel update does it."
                }
                Hint::Rollback => "sudo sovrel rollback does this.",
            };
        }
        match h {
            Hint::BackupLog => "Check the backup service's log: docker compose logs backup.",
            Hint::BackupRunning => {
                "Check that the backup service is running: docker compose ps backup."
            }
            Hint::Doctor => "Run the installer's doctor, then update again.",
            Hint::SovrelLog => "the Sovrel log (docker compose logs sovrel)",
            Hint::SuperadminGrant => {
                "docker compose exec sovrel core-api superadmin grant \"Your Main Name\""
            }
            Hint::TunnelRestart => {
                "cloudflared runs in its own container. Restart it with: docker compose restart cloudflared"
            }
            Hint::TunnelStop => {
                "The connector is a separate container. Stop it with: docker compose stop cloudflared"
            }
            Hint::Migrate => {
                "Run the migrations as the schema owner: with Docker Compose, `docker compose up -d` \
                 does it through the migrate service (or `docker compose run --rm migrate`); \
                 otherwise `core-api migrate` with DATABASE_MIGRATE_URL set."
            }
            Hint::Rollback => "the installer's rollback does this.",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds() {
        assert_eq!(parse(Some("docker")), Install::Docker);
        assert_eq!(parse(Some(" bare-metal\n")), Install::BareMetal);
        assert_eq!(parse(Some("Docker")), Install::Other);
        assert_eq!(parse(None), Install::Other);
        assert_eq!(
            serde_json::to_value(Install::BareMetal).unwrap(),
            serde_json::json!("bare-metal")
        );
    }

    #[test]
    fn hints_name_the_install() {
        assert!(
            Install::BareMetal
                .hint(Hint::BackupLog)
                .contains("sovrel logs --backup")
        );
        assert!(
            Install::Docker
                .hint(Hint::BackupLog)
                .contains("docker compose")
        );
        assert_eq!(
            Install::Other.hint(Hint::Doctor),
            Install::Docker.hint(Hint::Doctor)
        );
    }
}
