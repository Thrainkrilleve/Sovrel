// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! Everything `sovrel setup` writes, as text: settings, units, PostgreSQL's access lines, the
//! Caddy site and the apt sources. Pure functions, so the plan shows exactly what is written.

use sovrel_setup::Https;

pub const PREFIX: &str = "/opt/sovrel";
pub const ETC: &str = "/etc/sovrel";
pub const ENV_FILE: &str = "/etc/sovrel/sovrel.env";
pub const BACKUP_ENV: &str = "/etc/sovrel/backup.env";
pub const CREDS: &str = "/etc/sovrel/credentials";
pub const VAR: &str = "/var/lib/sovrel";
pub const BACKUPS: &str = "/var/lib/sovrel/backups";
pub const BACKUP_STATE: &str = "/var/lib/sovrel/backup-state";
pub const STATE: &str = "/var/lib/sovrel/state";
pub const UNITS: &str = "/etc/systemd/system";
pub const KEYRINGS: &str = "/etc/apt/keyrings";
pub const SOURCES: &str = "/etc/apt/sources.list.d";
pub const CADDY_SITES: &str = "/etc/caddy/sites";
pub const CADDYFILE: &str = "/etc/caddy/Caddyfile";

/// Each edge gets its own socket in its own setgid folder, so Caddy can't reach the tunnel's
/// socket (and claim a `CF-Connecting-IP`), and the connector can't reach Caddy's.
pub const CADDY_SOCK_DIR: &str = "/run/sovrel/caddy";
pub const CADDY_SOCK: &str = "/run/sovrel/caddy/sovrel.sock";
pub const TUNNEL_SOCK_DIR: &str = "/run/sovrel/tunnel";
pub const TUNNEL_SOCK: &str = "/run/sovrel/tunnel/sovrel.sock";
pub const TUNNEL_METRICS: &str = "127.0.0.1:20241";

/// The PostgreSQL major a new install gets. An install keeps its own in `sovrel.env`
/// ([`KEY_PG_MAJOR`]); `sovrel upgrade postgres` moves it.
pub const PG_MAJOR: u32 = 18;
/// The newest major Sovrel is tested with, and the default target of `sovrel upgrade postgres`.
pub const PG_NEWEST: u32 = 19;
pub const DB: &str = "sovrel";
pub const APP_ROLE: &str = "sovrel_app";
pub const OWNER_ROLE: &str = "sovrel_owner";

pub const USER: &str = "sovrel";
pub const BACKUP_USER: &str = "sovrel-backup";
pub const TUNNEL_USER: &str = "sovrel-tunnel";

/// The credential files (`/etc/sovrel/credentials/<name>`), named as Sovrel reads them.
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
    /// The PostgreSQL cluster's port (its socket is `/run/postgresql/.s.PGSQL.<port>`).
    pub pg_port: u16,
    /// The PostgreSQL major of the cluster `<major>/main` Sovrel uses.
    pub pg_major: u32,
    /// The tunnel's connector token came from the dashboard, not from Admin → Tunnel.
    pub tunnel_from_token: bool,
    /// For the privacy page (checked by `sovrel_setup::check_site_text`; may be empty).
    pub site_operator: String,
    pub site_contact: String,
}

pub fn database_url(role: &str, pg_port: u16) -> String {
    format!("postgresql:///{DB}?host=/run/postgresql&port={pg_port}&user={role}")
}

/// `LISTEN`: the edge's socket, and the local port. The local port trusts no header, except
/// with "a proxy you already run", which reaches Sovrel there.
pub fn listen(site: &Site) -> String {
    let mut v = Vec::new();
    match site.https {
        Https::Caddy => v.push(format!("unix:{CADDY_SOCK}?trust=xff")),
        Https::Tunnel => v.push(format!("unix:{TUNNEL_SOCK}?trust=cf")),
        Https::Proxy | Https::None => {}
    }
    let local = if site.https == Https::Proxy {
        "xff"
    } else {
        "none"
    };
    v.push(format!("127.0.0.1:{}?trust={local}", site.port));
    v.join(",")
}

pub fn sovrel_env(site: &Site) -> String {
    let mut s = String::from(
        "# Sovrel's settings, written by `sovrel setup`. Nothing secret: the secrets are files in\n\
         # /etc/sovrel/credentials. After a change: systemctl restart sovrel\n\
         \n\
         # Read by sovrel setup and sovrel doctor; Sovrel itself ignores them.\n",
    );
    s.push_str(&format!("{KEY_HTTPS}={}\n", site.https.as_str()));
    s.push_str(&format!("{KEY_PORT}={}\n", site.port));
    s.push_str(&format!("{KEY_PG_MAJOR}={}\n\n", site.pg_major));
    s.push_str(&format!("PUBLIC_URL={}\n", site.public_url));
    s.push_str(&format!("EVE_CLIENT_ID={}\n", site.eve_client_id));
    s.push_str(&format!("LISTEN={}\n", listen(site)));
    s.push_str("# Who runs this site and how pilots reach them, for the privacy page.\n");
    s.push_str(&format!("SITE_OPERATOR={}\n", site.site_operator));
    s.push_str(&format!("SITE_CONTACT={}\n", site.site_contact));
    s.push_str("# Over the local socket as the sovrel user (peer authentication): no password.\n");
    s.push_str(&format!(
        "DATABASE_URL={}\n",
        database_url(APP_ROLE, site.pg_port)
    ));
    if site.https == Https::Tunnel {
        s.push_str(&format!("TUNNEL_METRICS_URL=http://{TUNNEL_METRICS}\n"));
        if site.tunnel_from_token {
            // The connector token came from the dashboard, so Admin → Tunnel can't manage it.
            s.push_str("TUNNEL_CONNECTOR=external\n");
        }
    }
    s
}

pub fn backup_env(recipient: &str, pg_port: u16) -> String {
    format!(
        "# The backup job's settings (sovrel-backup.service), written by `sovrel setup`.\n\
         # Readable by root and the sovrel-backup user only.\n\
         PGHOST=/run/postgresql\n\
         PGPORT={pg_port}\n\
         PGUSER={OWNER_ROLE}\n\
         PGDATABASE={DB}\n\
         SOVREL_BACKUP_DIR={BACKUPS}\n\
         SOVREL_BACKUP_STATE={BACKUP_STATE}\n\
         # Backups are encrypted to this public key. Its secret key was shown once at setup.\n\
         BACKUP_AGE_RECIPIENT={recipient}\n\
         BACKUP_KEEP_DAYS=14\n\
         \n\
         # A copy off this server (S3-compatible: Cloudflare R2, Backblaze B2, MinIO, AWS S3).\n\
         # Fill in all four, then: systemctl start sovrel-backup\n\
         BACKUP_S3_ENDPOINT=\n\
         BACKUP_S3_BUCKET=\n\
         BACKUP_S3_ACCESS_KEY_ID=\n\
         BACKUP_S3_SECRET_ACCESS_KEY=\n\
         \n\
         # A Discord channel webhook told when a backup fails.\n\
         OPS_DISCORD_WEBHOOK=\n"
    )
}

/// Sandboxing shared by Sovrel's own units.
const SANDBOX: &str = "NoNewPrivileges=yes\n\
ProtectSystem=strict\n\
ProtectHome=yes\n\
PrivateTmp=yes\n\
PrivateDevices=yes\n\
ProtectKernelTunables=yes\n\
ProtectKernelModules=yes\n\
ProtectKernelLogs=yes\n\
ProtectControlGroups=yes\n\
ProtectClock=yes\n\
ProtectHostname=yes\n\
RestrictNamespaces=yes\n\
RestrictRealtime=yes\n\
RestrictSUIDSGID=yes\n\
LockPersonality=yes\n\
SystemCallArchitectures=native\n\
SystemCallFilter=@system-service\n\
CapabilityBoundingSet=\n";

pub fn sovrel_service(site: &Site) -> String {
    let mut pre = String::new();
    match site.https {
        Https::Caddy => pre.push_str(&format!(
            "ExecStartPre=+/usr/bin/install -d -o {USER} -g caddy -m 2750 {CADDY_SOCK_DIR}\n"
        )),
        Https::Tunnel => pre.push_str(&format!(
            "ExecStartPre=+/usr/bin/install -d -o {USER} -g {TUNNEL_USER} -m 2750 {TUNNEL_SOCK_DIR}\n"
        )),
        Https::Proxy | Https::None => {}
    }
    format!(
        "# Written by `sovrel setup`; running it again puts this file back.\n\
         [Unit]\n\
         Description=Sovrel\n\
         Documentation=https://github.com/Thrainkrilleve/Sovrel\n\
         Wants=network-online.target\n\
         After=network-online.target postgresql.service\n\
         \n\
         [Service]\n\
         Type=simple\n\
         User={USER}\n\
         Group={USER}\n\
         EnvironmentFile={ENV_FILE}\n\
         Environment=SOVREL_INSTALL=bare-metal\n\
         LoadCredential={CRED_VAULT}:{CREDS}/{CRED_VAULT}\n\
         LoadCredential={CRED_EVE_SECRET}:{CREDS}/{CRED_EVE_SECRET}\n\
         LoadCredential={CRED_SETUP_TOKEN}:{CREDS}/{CRED_SETUP_TOKEN}\n\
         RuntimeDirectory=sovrel\n\
         RuntimeDirectoryMode=0755\n\
         {pre}\
         ExecStart={PREFIX}/current/sovrel serve\n\
         Restart=on-failure\n\
         RestartSec=5\n\
         UMask=0077\n\
         RestrictAddressFamilies=AF_UNIX AF_INET AF_INET6\n\
         # Wasmtime compiles add-ons to machine code at run time, so W^X can't be enforced.\n\
         MemoryDenyWriteExecute=no\n\
         {SANDBOX}\
         \n\
         [Install]\n\
         WantedBy=multi-user.target\n"
    )
}

pub fn backup_service(pg_major: u32) -> String {
    format!(
        "# Written by `sovrel setup`; running it again puts this file back.\n\
         [Unit]\n\
         Description=Sovrel backup\n\
         After=postgresql.service\n\
         \n\
         [Service]\n\
         Type=oneshot\n\
         User={BACKUP_USER}\n\
         Group={BACKUP_USER}\n\
         EnvironmentFile={BACKUP_ENV}\n\
         Environment=PATH=/usr/lib/postgresql/{pg_major}/bin:{PREFIX}/current:/usr/bin:/bin\n\
         ExecStart={PREFIX}/current/sovrel-backup now\n\
         ReadWritePaths={BACKUPS} {BACKUP_STATE}\n\
         UMask=0077\n\
         RestrictAddressFamilies=AF_UNIX AF_INET AF_INET6\n\
         MemoryDenyWriteExecute=yes\n\
         {SANDBOX}"
    )
}

pub fn backup_timer(hour: u8) -> String {
    format!(
        "# Written by `sovrel setup`. A missed run happens at the next boot.\n\
         [Unit]\n\
         Description=Daily Sovrel backup\n\
         \n\
         [Timer]\n\
         OnCalendar=*-*-* {hour:02}:00:00\n\
         Persistent=true\n\
         \n\
         [Install]\n\
         WantedBy=timers.target\n"
    )
}

pub fn cloudflared_service() -> String {
    format!(
        "# Written by `sovrel setup`; running it again puts this file back.\n\
         # The connector gets its token and nothing else: no vault key, no database.\n\
         [Unit]\n\
         Description=Cloudflare Tunnel connector for Sovrel\n\
         Wants=network-online.target\n\
         After=network-online.target sovrel.service\n\
         \n\
         [Service]\n\
         Type=simple\n\
         User={TUNNEL_USER}\n\
         Group={TUNNEL_USER}\n\
         LoadCredential={CRED_TUNNEL}:{CREDS}/{CRED_TUNNEL}\n\
         ExecStart=/usr/bin/cloudflared tunnel --no-autoupdate --metrics {TUNNEL_METRICS} run --token-file %d/{CRED_TUNNEL}\n\
         Restart=on-failure\n\
         RestartSec=5\n\
         RestrictAddressFamilies=AF_UNIX AF_INET AF_INET6 AF_NETLINK\n\
         MemoryDenyWriteExecute=yes\n\
         {SANDBOX}\
         \n\
         [Install]\n\
         WantedBy=multi-user.target\n"
    )
}

pub fn caddy_site(host: &str) -> String {
    format!(
        "# Written by `sovrel setup`; running it again puts this file back.\n\
         {host} {{\n\
         \treverse_proxy unix/{CADDY_SOCK}\n\
         }}\n"
    )
}

/// The Caddyfile setup writes in place of the package's untouched example.
pub const CADDYFILE_OURS: &str = "# Written by `sovrel setup` in place of the package's example. Each site is a file in\n\
# /etc/caddy/sites; add your own there or below.\n\
import sites/*.caddy\n";

pub const CADDY_IMPORT: &str = "import sites/*.caddy";

/// Marks the lines setup owns in a file it shares (`pg_hba.conf`, `pg_ident.conf`).
pub const BEGIN: &str = "# BEGIN sovrel (written by sovrel setup; edits inside are replaced)";
pub const END: &str = "# END sovrel";

/// Who may be which database role, over the socket.
pub fn pg_ident() -> String {
    format!(
        "sovrel  {USER}           {APP_ROLE}\n\
         sovrel  {BACKUP_USER}    {OWNER_ROLE}\n\
         sovrel  root             {OWNER_ROLE}\n"
    )
}

pub fn pg_hba() -> String {
    format!("local   {DB}   {APP_ROLE},{OWNER_ROLE}   peer map=sovrel\n")
}

/// `text` with setup's block set to `block`: replaced where it is, otherwise added at the top
/// (ahead of the distribution's lines, which matter in `pg_hba.conf`) or at the end.
pub fn with_block(text: &str, block: &str, at_top: bool) -> String {
    let ours = format!("{BEGIN}\n{block}{END}\n");
    if let (Some(b), Some(e)) = (text.find(BEGIN), text.find(END))
        && b < e
    {
        let after = &text[e + END.len()..];
        let after = after.strip_prefix('\n').unwrap_or(after);
        return format!("{}{ours}{after}", &text[..b]);
    }
    if at_top {
        format!("{ours}\n{text}")
    } else {
        let sep = if text.is_empty() || text.ends_with('\n') {
            ""
        } else {
            "\n"
        };
        format!("{text}{sep}{ours}")
    }
}

/// An apt source in the one-line format, signed by the given keyring only.
pub fn apt_source(keyring: &str, url: &str, suite: &str) -> String {
    format!(
        "# Written by `sovrel setup`.\ndeb [signed-by={KEYRINGS}/{keyring}] {url} {suite} main\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn site(https: Https) -> Site {
        Site {
            public_url: "https://auth.example.com".into(),
            host: "auth.example.com".into(),
            eve_client_id: "abc".into(),
            https,
            port: 8080,
            pg_port: 5432,
            pg_major: 18,
            tunnel_from_token: false,
            site_operator: "the directors of Example Alliance".into(),
            site_contact: String::new(),
        }
    }

    #[test]
    fn listeners_per_edge() {
        assert_eq!(
            listen(&site(Https::Caddy)),
            "unix:/run/sovrel/caddy/sovrel.sock?trust=xff,127.0.0.1:8080?trust=none"
        );
        assert_eq!(
            listen(&site(Https::Tunnel)),
            "unix:/run/sovrel/tunnel/sovrel.sock?trust=cf,127.0.0.1:8080?trust=none"
        );
        assert_eq!(listen(&site(Https::Proxy)), "127.0.0.1:8080?trust=xff");
        assert_eq!(listen(&site(Https::None)), "127.0.0.1:8080?trust=none");
        for h in [Https::Caddy, Https::Tunnel, Https::Proxy, Https::None] {
            crate::listen::parse_list(&listen(&site(h))).unwrap();
        }
    }

    #[test]
    fn settings_hold_no_secret() {
        let env = sovrel_env(&site(Https::Tunnel));
        assert!(env.contains("PUBLIC_URL=https://auth.example.com\n"));
        assert!(env.contains(
            "DATABASE_URL=postgresql:///sovrel?host=/run/postgresql&port=5432&user=sovrel_app\n"
        ));
        assert!(env.contains("TUNNEL_METRICS_URL=http://127.0.0.1:20241\n"));
        assert!(env.contains("SITE_OPERATOR=the directors of Example Alliance\nSITE_CONTACT=\n"));
        assert!(!env.contains("TUNNEL_CONNECTOR"));
        for secret in [
            "VAULT_MASTER_KEYS",
            "EVE_CLIENT_SECRET",
            "SETUP_TOKEN",
            "PASSWORD",
        ] {
            assert!(!env.contains(secret));
        }
        let from_token = Site {
            tunnel_from_token: true,
            ..site(Https::Tunnel)
        };
        assert!(sovrel_env(&from_token).contains("TUNNEL_CONNECTOR=external\n"));
        let get = |k| sovrel_setup::envfile::get(&env, k);
        assert_eq!(get(KEY_HTTPS).as_deref(), Some("tunnel"));
        assert_eq!(get(KEY_PORT).as_deref(), Some("8080"));
    }

    #[test]
    fn units_make_the_socket_folder_for_their_edge() {
        let caddy = sovrel_service(&site(Https::Caddy));
        assert!(caddy.contains("install -d -o sovrel -g caddy -m 2750 /run/sovrel/caddy\n"));
        assert!(caddy.contains(
            "LoadCredential=vault-master-keys:/etc/sovrel/credentials/vault-master-keys\n"
        ));
        assert!(caddy.contains("MemoryDenyWriteExecute=no\n"));
        assert!(!caddy.contains("/run/sovrel/tunnel"));
        let none = sovrel_service(&site(Https::None));
        assert!(!none.contains("ExecStartPre"));
        assert!(backup_service(19).contains("User=sovrel-backup\n"));
        assert!(backup_timer(3).contains("OnCalendar=*-*-* 03:00:00\n"));
        assert!(cloudflared_service().contains("run --token-file %d/tunnel-token\n"));
        assert!(
            caddy_site("auth.example.com")
                .contains("reverse_proxy unix//run/sovrel/caddy/sovrel.sock\n")
        );
    }

    #[test]
    fn blocks_are_added_once_and_replaced() {
        let hba = "local all postgres peer\n";
        let once = with_block(hba, &pg_hba(), true);
        assert!(once.starts_with(BEGIN));
        assert!(once.ends_with(hba));
        let twice = with_block(&once, &pg_hba(), true);
        assert_eq!(once, twice);
        let changed = with_block(&once, "local sovrel x peer\n", true);
        assert_eq!(changed.matches(BEGIN).count(), 1);
        assert!(changed.contains("local sovrel x peer\n"));
        assert!(!changed.contains("map=sovrel"));
        let ident = with_block("# map\n", &pg_ident(), false);
        assert!(ident.starts_with("# map\n"));
        assert_eq!(with_block(&ident, &pg_ident(), false), ident);
        assert_eq!(
            with_block("x", "y\n", false),
            format!("x\n{BEGIN}\ny\n{END}\n")
        );
    }
}
