// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! The answers and names every bare-metal install shares, on Linux and Windows.

use sovrel_setup::Https;

/// The tunnel connector's metrics, for Admin → Tunnel.
pub const TUNNEL_METRICS: &str = "127.0.0.1:20241";

/// The PostgreSQL major a new install gets. An install keeps its own in `sovrel.env`
/// ([`KEY_PG_MAJOR`]); `sovrel upgrade postgres` moves it.
pub const PG_MAJOR: u32 = 18;
/// The newest major Sovrel is tested with, and the default target of `sovrel upgrade postgres`.
#[cfg(unix)]
pub const PG_NEWEST: u32 = 19;
pub const DB: &str = "sovrel";
pub const APP_ROLE: &str = "sovrel_app";
pub const OWNER_ROLE: &str = "sovrel_owner";

/// The credential files (in `credentials/`), named as Sovrel reads them.
pub const CRED_VAULT: &str = "vault-master-keys";
pub const CRED_EVE_SECRET: &str = "eve-client-secret";
pub const CRED_SETUP_TOKEN: &str = "sovrel-setup-token";
pub const CRED_TUNNEL: &str = "tunnel-token";

/// Settings `sovrel setup` and `sovrel doctor` keep in `sovrel.env` for themselves. Sovrel
/// ignores them.
pub const KEY_HTTPS: &str = "SOVREL_SETUP_HTTPS";
pub const KEY_PORT: &str = "SOVREL_SETUP_PORT";
pub const KEY_PG_MAJOR: &str = "SOVREL_SETUP_PG_MAJOR";

/// The answers that decide the files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Site {
    pub public_url: String,
    pub host: String,
    pub eve_client_id: String,
    pub https: Https,
    /// The local port Sovrel listens on (127.0.0.1).
    pub port: u16,
    /// The PostgreSQL cluster's port (on Linux its socket is `/run/postgresql/.s.PGSQL.<port>`).
    pub pg_port: u16,
    /// The PostgreSQL major of the cluster `<major>/main` Sovrel uses.
    pub pg_major: u32,
    /// The tunnel's connector token came from the dashboard, not from Admin → Tunnel.
    pub tunnel_from_token: bool,
    /// For the privacy page (checked by `sovrel_setup::check_site_text`; may be empty).
    pub site_operator: String,
    pub site_contact: String,
}
