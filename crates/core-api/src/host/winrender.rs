// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! Everything `sovrel setup` writes on Windows, as text. Pure functions, so they are tested on
//! every system.

use sovrel_setup::Https;

pub use super::site::*;

/// Windows has no Unix-socket listener in Tokio, so each edge gets a loopback port of its own,
/// next to the local one: 8081 for Caddy and 8082 for the tunnel, beside 8080.
pub fn edge_port(https: Https, port: u16) -> Option<u16> {
    match https {
        Https::Caddy => port.checked_add(1),
        Https::Tunnel => port.checked_add(2),
        Https::Proxy | Https::None => None,
    }
}

/// `LISTEN`: the edge's port, and the local port. The local port trusts no header, except with
/// "a proxy you already run", which reaches Sovrel there.
pub fn listen(site: &Site) -> String {
    let mut v = Vec::new();
    if let Some(edge) = edge_port(site.https, site.port) {
        let trust = if site.https == Https::Caddy {
            "xff"
        } else {
            "cf"
        };
        v.push(format!("127.0.0.1:{edge}?trust={trust}"));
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
        "# Sovrel's settings, written by `sovrel setup`. Nothing secret: the secrets (and the\n\
         # database address, which holds a password) are files in credentials\\sovrel.\n\
         # After a change: Restart-Service Sovrel\n\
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
    if site.https == Https::Tunnel {
        s.push_str(&format!("TUNNEL_METRICS_URL=http://{TUNNEL_METRICS}\n"));
        if site.tunnel_from_token {
            // The connector token came from the dashboard, so Admin → Tunnel can't manage it.
            s.push_str("TUNNEL_CONNECTOR=external\n");
        }
    }
    s
}

pub fn backup_env(recipient: &str, pg_port: u16, pg_bin: &str, hour: u8) -> String {
    format!(
        "# The settings of the SovrelBackup service, written by `sovrel setup`.\n\
         # The database password is in credentials\\backup\\pgpass.\n\
         # After a change: Restart-Service SovrelBackup\n\
         PGHOST=127.0.0.1\n\
         PGPORT={pg_port}\n\
         PGUSER={OWNER_ROLE}\n\
         PGDATABASE={DB}\n\
         # PostgreSQL's programs, for pg_dump.\n\
         SOVREL_PATH={pg_bin}\n\
         # Backups are encrypted to this public key. Its secret key was shown once at setup.\n\
         BACKUP_AGE_RECIPIENT={recipient}\n\
         # The daily backup's hour, UTC.\n\
         BACKUP_HOUR={hour}\n\
         BACKUP_KEEP_DAYS=14\n\
         \n\
         # A copy off this server (S3-compatible: Cloudflare R2, Backblaze B2, MinIO, AWS S3).\n\
         # Fill in all four, then restart the service.\n\
         BACKUP_S3_ENDPOINT=\n\
         BACKUP_S3_BUCKET=\n\
         BACKUP_S3_ACCESS_KEY_ID=\n\
         BACKUP_S3_SECRET_ACCESS_KEY=\n\
         \n\
         # A Discord channel webhook told when a backup fails.\n\
         OPS_DISCORD_WEBHOOK=\n"
    )
}

/// The address of the database, with the role's password.
pub fn database_url(role: &str, password: &str, pg_port: u16) -> String {
    format!("postgres://{role}:{password}@127.0.0.1:{pg_port}/{DB}")
}

/// The password in an address [`database_url`] wrote, whatever its port.
pub fn url_password(url: &str, role: &str) -> Option<String> {
    let rest = url.trim().strip_prefix(&format!("postgres://{role}:"))?;
    let (password, server) = rest.split_once('@')?;
    let ours = server.starts_with("127.0.0.1:") && server.ends_with(&format!("/{DB}"));
    (ours && !password.is_empty()).then(|| password.to_string())
}

/// libpq's password file, for the backup: any database, as the owner (a restore signs in to
/// `postgres` too).
pub fn pgpass(password: &str, pg_port: u16) -> String {
    format!("127.0.0.1:{pg_port}:*:{OWNER_ROLE}:{password}\n")
}

/// The port and password in a file [`pgpass`] wrote.
pub fn parse_pgpass(text: &str) -> Option<(u16, String)> {
    let rest = text.lines().next()?.trim().strip_prefix("127.0.0.1:")?;
    let (port, rest) = rest.split_once(':')?;
    let password = rest.strip_prefix(&format!("*:{OWNER_ROLE}:"))?;
    (!password.is_empty()).then(|| Some((port.parse().ok()?, password.to_string())))?
}

/// The roles and the database, with these passwords. Safe to run again: it puts the passwords
/// back. The passwords are letters and digits ([`sovrel_setup::Generated`]).
pub fn roles_sql(owner_password: &str, app_password: &str) -> String {
    let (o, a, d) = (OWNER_ROLE, APP_ROLE, DB);
    format!(
        "SELECT 'CREATE ROLE {o} LOGIN' WHERE NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = '{o}')\\gexec\n\
         SELECT 'CREATE ROLE {a} LOGIN' WHERE NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = '{a}')\\gexec\n\
         ALTER ROLE {o} LOGIN PASSWORD '{owner_password}';\n\
         ALTER ROLE {a} LOGIN PASSWORD '{app_password}';\n\
         SELECT 'CREATE DATABASE {d} OWNER {o}' WHERE NOT EXISTS (SELECT 1 FROM pg_database WHERE datname = '{d}')\\gexec\n\
         GRANT CONNECT ON DATABASE {d} TO {a};\n"
    )
}

/// Caddy's whole configuration. `data` is a Windows path; Caddy takes forward slashes, and in
/// quotes a backslash could escape something.
pub fn caddyfile(host: &str, upstream: u16, data: &str) -> String {
    let data = data.replace('\\', "/");
    format!(
        "# Written by `sovrel setup`; running it again puts this file back.\n\
         {{\n\
         \t# No admin port: any program on this machine could change the configuration there.\n\
         \t# A restart of the SovrelCaddy service reads this file again.\n\
         \tadmin off\n\
         \tpersist_config off\n\
         \tstorage file_system {{\n\
         \t\troot \"{data}\"\n\
         \t}}\n\
         \tlog {{\n\
         \t\toutput file \"{data}/caddy.log\" {{\n\
         \t\t\troll_size 10MiB\n\
         \t\t\troll_keep 5\n\
         \t\t}}\n\
         \t\tformat console\n\
         \t}}\n\
         }}\n\
         \n\
         {host} {{\n\
         \treverse_proxy 127.0.0.1:{upstream}\n\
         }}\n"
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
    fn a_port_per_edge() {
        assert_eq!(
            listen(&site(Https::Caddy)),
            "127.0.0.1:8081?trust=xff,127.0.0.1:8080?trust=none"
        );
        assert_eq!(
            listen(&site(Https::Tunnel)),
            "127.0.0.1:8082?trust=cf,127.0.0.1:8080?trust=none"
        );
        assert_eq!(listen(&site(Https::Proxy)), "127.0.0.1:8080?trust=xff");
        assert_eq!(listen(&site(Https::None)), "127.0.0.1:8080?trust=none");
        for h in [Https::Caddy, Https::Tunnel, Https::Proxy, Https::None] {
            crate::listen::parse_list(&listen(&site(h))).unwrap();
        }
        assert_eq!(edge_port(Https::Tunnel, 65_534), None);
    }

    #[test]
    fn settings_hold_no_secret() {
        let env = sovrel_env(&site(Https::Tunnel));
        assert!(env.contains("PUBLIC_URL=https://auth.example.com\n"));
        assert!(env.contains("TUNNEL_METRICS_URL=http://127.0.0.1:20241\n"));
        assert!(!env.contains("TUNNEL_CONNECTOR"));
        for secret in [
            "DATABASE_URL",
            "VAULT_MASTER_KEYS",
            "EVE_CLIENT_SECRET",
            "SETUP_TOKEN",
            "PASSWORD",
        ] {
            assert!(!env.contains(secret), "{secret}");
        }
        let b = backup_env("age1pq1x", 5433, r"C:\Program Files\PostgreSQL\18\bin", 4);
        let get = |k| sovrel_setup::envfile::get(&b, k);
        assert_eq!(get("PGPORT").as_deref(), Some("5433"));
        assert_eq!(get("BACKUP_HOUR").as_deref(), Some("4"));
        assert_eq!(
            get("SOVREL_PATH").as_deref(),
            Some(r"C:\Program Files\PostgreSQL\18\bin")
        );
        assert!(!b.contains("PGPASSWORD"));
    }

    #[test]
    fn passwords_are_read_back() {
        let url = database_url(APP_ROLE, "s3cret", 5432);
        assert_eq!(url, "postgres://sovrel_app:s3cret@127.0.0.1:5432/sovrel");
        assert_eq!(url_password(&url, APP_ROLE).as_deref(), Some("s3cret"));
        assert_eq!(url_password(&url, OWNER_ROLE), None);
        assert_eq!(
            url_password("postgres://sovrel_app:x@db:5432/sovrel", APP_ROLE),
            None
        );
        let line = pgpass("s3cret", 5433);
        assert_eq!(parse_pgpass(&line), Some((5433, "s3cret".into())));
        assert_eq!(parse_pgpass("127.0.0.1:5432:*:postgres:x"), None);
        assert_eq!(parse_pgpass(""), None);
    }

    #[test]
    fn roles_get_their_own_passwords() {
        let sql = roles_sql("ownerpw", "apppw");
        assert!(sql.contains("ALTER ROLE sovrel_owner LOGIN PASSWORD 'ownerpw';\n"));
        assert!(sql.contains("ALTER ROLE sovrel_app LOGIN PASSWORD 'apppw';\n"));
        assert!(sql.contains("CREATE DATABASE sovrel OWNER sovrel_owner"));
    }

    #[test]
    fn caddy_reaches_its_own_port() {
        let c = caddyfile(
            "auth.example.com",
            8081,
            r"C:\ProgramData\Sovrel\caddy\data",
        );
        assert!(c.contains("\nauth.example.com {\n\treverse_proxy 127.0.0.1:8081\n}\n"));
        assert!(c.contains("root \"C:/ProgramData/Sovrel/caddy/data\"\n"));
        assert!(c.contains("\tadmin off\n"));
        assert!(!c.contains('\\'));
    }
}
