// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! `sovrel setup`: installs Sovrel on this Linux host as a service (docs/design/bare-metal.md).
//!
//! Three ways in, one flow: questions in the terminal, flags (or the same environment variables
//! the installer image reads) for scripts, or a page in the browser (`--web`). Setup checks the
//! host, shows its plan (`--dry-run` stops there), then installs PostgreSQL 18 from its own apt
//! repository with peer authentication (no database passwords), Caddy or the Cloudflare Tunnel
//! when chosen, the users, folders, settings, credentials and systemd units, migrates the
//! database, starts everything, waits for health, takes the first backup and runs the doctor.
//!
//! Running it again on an installed host repairs it: units, folders, permissions and
//! PostgreSQL's access lines are put back, nothing is asked, and no secret is made again.

use std::process::Command;
use std::time::{Duration, Instant};

use sovrel_setup::Https;

use super::change::follow;
use super::flow::{
    Checked, Ctx, Decided, Move, Out, Step, Tunnel, move_tunnel, provision_tunnel, step,
};
use super::pgp::{self, Vendor};
use super::render::{self as r, Site};
use super::sys::{self, Res};

// ---------------------------------------------------------------------------------------------
// Checks
// ---------------------------------------------------------------------------------------------

/// Tested releases, and the apt.postgresql.org suites that exist.
const TESTED: [(&str, &str); 4] = [
    ("debian", "12"),
    ("debian", "13"),
    ("ubuntu", "24.04"),
    ("ubuntu", "26.04"),
];
const PGDG_SUITES: [&str; 4] = ["bookworm", "trixie", "noble", "resolute"];

pub fn check_host(dry_run: bool, first: bool, https: Option<Https>, port: u16) -> Checked {
    let mut c = Checked {
        codename: String::new(),
        warnings: Vec::new(),
        errors: Vec::new(),
    };
    let root = sys::is_root();
    if !root && !dry_run {
        c.errors.push("run it as root: sudo sovrel setup".into());
    }
    if !sys::exists("/run/systemd/system") {
        c.errors
            .push("systemd isn't running here; Sovrel runs as a systemd service".into());
    }
    if !sys::exists("/usr/bin/apt-get") {
        c.errors
            .push("apt-get isn't here: setup supports Debian 12/13 and Ubuntu 24.04/26.04".into());
    }
    let rel = sys::os_release();
    let id = sys::os_value(&rel, "ID");
    let ver = sys::os_value(&rel, "VERSION_ID");
    let like = sys::os_value(&rel, "ID_LIKE");
    let name = sys::os_value(&rel, "PRETTY_NAME");
    if TESTED.iter().any(|(i, v)| *i == id && *v == ver) {
        // Tested.
    } else if id == "debian" || id == "ubuntu" || like.contains("debian") || like.contains("ubuntu")
    {
        c.warnings.push(format!(
            "Sovrel hasn't been tested on {name}, so it may not work. Tested are Debian 12/13 and Ubuntu 24.04/26.04"
        ));
    } else if !id.is_empty() {
        c.errors.push(format!(
            "{name} isn't supported: setup needs Debian 12/13 or Ubuntu 24.04/26.04"
        ));
    }
    c.codename = {
        let u = sys::os_value(&rel, "UBUNTU_CODENAME");
        if u.is_empty() {
            sys::os_value(&rel, "VERSION_CODENAME")
        } else {
            u
        }
    };
    if !PGDG_SUITES.contains(&c.codename.as_str()) {
        c.warnings.push(format!(
            "apt.postgresql.org may have no {0}-pgdg suite for this release ({0})",
            c.codename
        ));
    }
    match std::env::consts::ARCH {
        "x86_64" | "aarch64" => {}
        a => c
            .errors
            .push(format!("{a} isn't supported (amd64 and arm64 are)")),
    }
    match sys::free_bytes("/var") {
        Some(b) if b < 1 << 30 => c.errors.push(format!(
            "only {} MiB free under /var; setup needs at least 1 GiB",
            b >> 20
        )),
        Some(b) if b < 5 << 30 => c.warnings.push(format!(
            "{} MiB free under /var; backups and the database will want more",
            b >> 20
        )),
        _ => {}
    }
    if sys::run(Command::new("timedatectl").args(["show", "-p", "NTPSynchronized", "--value"]))
        .is_ok_and(|v| v.trim() != "yes")
    {
        c.warnings.push(
            "the clock isn't synchronised (timedatectl); EVE sign-in and backups need the right time"
                .into(),
        );
    }
    for need in ["sovrel-backup", "age", "age-keygen"] {
        if !sys::exists(&format!("{}/current/{need}", r::PREFIX)) {
            c.errors.push(format!(
                "{}/current/{need} is missing: install the release with install.sh first",
                r::PREFIX
            ));
        }
    }
    if first {
        if sys::run(Command::new("docker").args(["ps", "--format", "{{.Image}}"]))
            .is_ok_and(|o| o.lines().any(|l| l.contains("thrainkrilleve/sovrel")))
        {
            c.errors.push(
                "Sovrel already runs in Docker on this host. Moving it to bare metal (backup, then restore here) isn't built yet; use another host"
                    .into(),
            );
        }
        if root {
            if sys::exists("/run/systemd/system") && !sys::credentials_work() {
                c.errors.push(
                    "systemd here can't hand a service its credentials (LoadCredential), so Sovrel would start without its secrets. \
                     This happens in containers whose root mount isn't shared: use a VM or a real host, or make / shared \
                     (mount --make-rshared /) before systemd starts"
                        .into(),
                );
            }
            if !sys::unit_active("sovrel.service") && !sys::port_free("127.0.0.1", port) {
                c.errors.push(format!(
                    "127.0.0.1:{port} is taken; choose another with --port"
                ));
            }
            if https == Some(Https::Caddy) && !sys::package_installed("caddy") {
                c.errors.extend(web_ports_taken());
            }
        }
    }
    c
}

/// What a changed setting needs from this host: free ports for what is new.
pub fn check_change(was: &Site, new: &Site) -> Vec<String> {
    let mut errors = Vec::new();
    if !sys::is_root() {
        return errors;
    }
    if new.port != was.port && !sys::port_free("127.0.0.1", new.port) {
        errors.push(format!("127.0.0.1:{} is taken; choose another", new.port));
    }
    if new.https == Https::Caddy && was.https != Https::Caddy && !sys::unit_active("caddy.service")
    {
        errors.extend(web_ports_taken());
    }
    errors
}

fn web_ports_taken() -> Vec<String> {
    [80, 443]
        .into_iter()
        .filter(|p| !sys::port_free("0.0.0.0", *p))
        .map(|p| {
            format!("port {p} is taken, and Caddy needs it; stop what uses it, or choose another HTTPS option")
        })
        .collect()
}

/// A connector token is saved here already.
pub fn has_tunnel_token() -> bool {
    sys::exists(&format!("{}/{}", r::CREDS, r::CRED_TUNNEL))
}

/// Stops what an earlier HTTPS choice left running in front of Sovrel.
fn drop_other_edges(https: Https, out: &Out) -> Res<()> {
    let site = format!("{}/sovrel.caddy", r::CADDY_SITES);
    if https != Https::Caddy && sys::exists(&site) {
        std::fs::remove_file(&site).map_err(|e| format!("can't remove {site}: {e}"))?;
        // Caddy itself stays on when it may serve other sites.
        let ours = std::fs::read_to_string(r::CADDYFILE).is_ok_and(|t| t == r::CADDYFILE_OURS);
        let others = std::fs::read_dir(r::CADDY_SITES).is_ok_and(|d| {
            d.flatten()
                .any(|e| e.path().extension().is_some_and(|x| x == "caddy"))
        });
        if ours && !others {
            sys::systemctl(&["disable", "--now", "caddy.service"])?;
            out.say("    Caddy stopped");
        } else {
            sys::systemctl(&["reload-or-restart", "caddy.service"])?;
            out.say("    Caddy no longer serves Sovrel");
        }
    }
    let unit = format!("{}/sovrel-cloudflared.service", r::UNITS);
    if https != Https::Tunnel && sys::exists(&unit) {
        sys::systemctl(&["disable", "--now", "sovrel-cloudflared.service"])?;
        std::fs::remove_file(&unit).map_err(|e| format!("can't remove {unit}: {e}"))?;
        out.say("    the tunnel's connector stopped");
    }
    Ok(())
}

/// The installed site, read back from `sovrel.env` (a repair).
pub fn installed_site() -> Result<Site, String> {
    let text = std::fs::read_to_string(r::ENV_FILE)
        .map_err(|e| format!("can't read {}: {e}", r::ENV_FILE))?;
    let get = |k: &str| sovrel_setup::envfile::get(&text, k).unwrap_or_default();
    let public_url = get("PUBLIC_URL");
    let https = Https::parse(&get(r::KEY_HTTPS))
        .map_err(|e| format!("{} in {}: {e}", r::KEY_HTTPS, r::ENV_FILE))?;
    let port = get(r::KEY_PORT).parse().unwrap_or(8080);
    Ok(Site {
        host: sovrel_setup::url_host(&public_url),
        public_url,
        eve_client_id: get("EVE_CLIENT_ID"),
        https,
        port,
        pg_port: 0,
        pg_major: get(r::KEY_PG_MAJOR).parse().unwrap_or(r::PG_MAJOR),
        tunnel_from_token: get("TUNNEL_CONNECTOR").eq_ignore_ascii_case("external"),
        site_operator: get(sovrel_setup::SITE_OPERATOR),
        site_contact: get(sovrel_setup::SITE_CONTACT),
    })
}

/// Setup finished its settings here before: this run is a repair.
pub fn installed() -> bool {
    sys::exists(r::ENV_FILE)
}

pub fn env_file() -> String {
    r::ENV_FILE.into()
}

pub fn credentials() -> String {
    r::CREDS.into()
}

pub fn vault_key() -> Option<String> {
    std::fs::read_to_string(format!("{}/{}", r::CREDS, r::CRED_VAULT))
        .ok()
        .map(|k| k.trim().to_string())
}

pub fn setup_token() -> String {
    std::fs::read_to_string(format!("{}/{}", r::CREDS, r::CRED_SETUP_TOKEN)).unwrap_or_default()
}

pub fn is_admin() -> bool {
    sys::is_root()
}

pub const AS_ADMIN: &str = "run it as root: sudo sovrel setup";

pub const INTRO: &str = "\
sovrel setup: install Sovrel on this Linux host as a service, or repair an install.

  sudo sovrel setup                 questions in the terminal
  sudo sovrel setup --web           a page in the browser, on 127.0.0.1 (from another computer:
                                    ssh -L 9000:127.0.0.1:9000 <this host>)
  sudo sovrel setup --dry-run ...   check this host and show the plan; change nothing
";

pub fn guard() -> Res<()> {
    super::pgmove::guard()
}

pub fn doctor() -> Vec<super::check::Check> {
    super::doctor::checks()
}

/// The hour of the installed backup timer.
pub fn installed_backup_hour() -> Option<u8> {
    let t = std::fs::read_to_string(format!("{}/sovrel-backup.timer", r::UNITS)).ok()?;
    t.lines()
        .find_map(|l| l.strip_prefix("OnCalendar=*-*-* "))
        .and_then(|h| h.get(0..2)?.parse().ok())
        .filter(|h| *h < 24)
}

/// The unit files for a site: Sovrel, the backup and its timer, and the tunnel's connector.
pub fn unit_files(site: &Site, backup_hour: u8) -> Vec<(&'static str, String)> {
    let mut units = vec![
        ("sovrel.service", r::sovrel_service(site)),
        ("sovrel-backup.service", r::backup_service(site.pg_major)),
        ("sovrel-backup.timer", r::backup_timer(backup_hour)),
    ];
    if site.https == Https::Tunnel {
        units.push(("sovrel-cloudflared.service", r::cloudflared_service()));
    }
    units
}

/// `sovrel setup --units`: writes this release's unit files for the installed site and reloads
/// systemd. `sovrel update` runs it with the release it switches to, so the units match it.
pub fn write_units() -> Res<Vec<String>> {
    if !sys::is_root() {
        return Err("run it as root (sudo)".into());
    }
    let site = installed_site()?;
    let mut changed = Vec::new();
    for (name, text) in unit_files(&site, installed_backup_hour().unwrap_or(3)) {
        let wrote = sys::write_file(
            &format!("{}/{name}", r::UNITS),
            text.as_bytes(),
            "root",
            "root",
            0o644,
            true,
        )?;
        if !matches!(wrote, sys::Wrote::Same) {
            changed.push(name.to_string());
        }
    }
    sys::systemctl(&["daemon-reload"])?;
    Ok(changed)
}

// ---------------------------------------------------------------------------------------------
// The plan
// ---------------------------------------------------------------------------------------------

fn vendors(https: Https) -> Vec<(Vendor, &'static str, &'static str, &'static str)> {
    // (key, source file, repository, suite; "{codename}" is filled in)
    let mut v = vec![(
        pgp::POSTGRESQL,
        "sovrel-postgresql.list",
        "https://apt.postgresql.org/pub/repos/apt",
        "{codename}-pgdg",
    )];
    if https == Https::Caddy {
        v.push((
            pgp::CADDY,
            "sovrel-caddy.list",
            "https://dl.cloudsmith.io/public/caddy/stable/deb/debian",
            "any-version",
        ));
    }
    if https == Https::Tunnel {
        v.push((
            pgp::CLOUDFLARE,
            "sovrel-cloudflared.list",
            "https://pkg.cloudflare.com/cloudflared",
            "any",
        ));
    }
    v
}

pub fn steps(d: &Decided) -> Vec<Step> {
    let site = d.site.clone();
    let https = site.https;
    let major = site.pg_major;
    let mut s = Vec::new();

    // 1. Repositories and packages.
    let repos = vendors(https);
    let codename = d.codename.clone();
    let mut detail = vec!["apt-get update; apt-get install ca-certificates".to_string()];
    for (v, file, url, suite) in &repos {
        let suite = suite.replace("{codename}", &codename);
        if let Some(p) = sys::apt_source_elsewhere(url, &format!("{}/{file}", r::SOURCES)) {
            detail.push(format!(
                "{}: the repository is already set up in {p}; it is used as it is",
                v.name
            ));
            continue;
        }
        detail.push(format!(
            "{}: key {} ({}) → {}/{}; {}/{file}: deb {url} {suite} main",
            v.name,
            v.fingerprints.join(" "),
            "shipped with this release, fingerprint checked",
            r::KEYRINGS,
            v.keyring,
            r::SOURCES
        ));
    }
    let mut packages = vec![
        format!("postgresql-{major}"),
        format!("postgresql-client-{major}"),
    ];
    if https == Https::Caddy {
        packages.push("caddy".into());
    }
    if https == Https::Tunnel {
        packages.push("cloudflared".into());
    }
    detail.push(format!("apt-get install {}", packages.join(" ")));
    s.push(step(
        "Repositories and packages",
        detail,
        Box::new(move |cx| {
            sys::apt(&["update"])?;
            sys::apt(&["install", "--no-install-recommends", "ca-certificates"])?;
            sys::ensure_dir(r::KEYRINGS, "root", "root", 0o755)?;
            for (v, file, url, suite) in &repos {
                // Two entries for one repository with different keys make apt refuse both.
                if let Some(p) = sys::apt_source_elsewhere(url, &format!("{}/{file}", r::SOURCES)) {
                    cx.out.say(format!(
                        "    {}: using the repository set up in {p}",
                        v.name
                    ));
                    continue;
                }
                v.check()?;
                sys::write_file(
                    &format!("{}/{}", r::KEYRINGS, v.keyring),
                    v.key,
                    "root",
                    "root",
                    0o644,
                    true,
                )?;
                let suite = suite.replace("{codename}", &codename);
                sys::write_file(
                    &format!("{}/{file}", r::SOURCES),
                    r::apt_source(v.keyring, url, &suite).as_bytes(),
                    "root",
                    "root",
                    0o644,
                    true,
                )?;
            }
            sys::apt(&["update"])?;
            cx.cluster_existed = sys::cluster_port(major).is_some();
            let mut args = vec!["install", "--no-install-recommends"];
            args.extend(packages.iter().map(String::as_str));
            sys::apt(&args)?;
            sys::wait_for_systemd(Duration::from_secs(60))?;
            Ok(())
        }),
    ));

    // 2. Users and folders.
    let tunnel_user = https == Https::Tunnel;
    let mut detail = vec![format!(
        "users {}, {}{} (system, no login)",
        r::USER,
        r::BACKUP_USER,
        if tunnel_user {
            format!(", {}", r::TUNNEL_USER)
        } else {
            String::new()
        }
    )];
    detail.push(format!(
        "{} (root, 755), {} (root, 700), {} (root, 755), {} and {} ({}, 700), {} (root, 700)",
        r::ETC,
        r::CREDS,
        r::VAR,
        r::BACKUPS,
        r::BACKUP_STATE,
        r::BACKUP_USER,
        r::STATE
    ));
    s.push(step(
        "Users and folders",
        detail,
        Box::new(move |_| {
            sys::ensure_user(r::USER, r::VAR)?;
            sys::ensure_user(r::BACKUP_USER, r::VAR)?;
            if tunnel_user {
                sys::ensure_user(r::TUNNEL_USER, r::VAR)?;
            }
            sys::ensure_dir(r::ETC, "root", "root", 0o755)?;
            sys::ensure_dir(r::CREDS, "root", "root", 0o700)?;
            sys::ensure_dir(r::VAR, "root", "root", 0o755)?;
            sys::ensure_dir(r::BACKUPS, r::BACKUP_USER, r::BACKUP_USER, 0o700)?;
            sys::ensure_dir(r::BACKUP_STATE, r::BACKUP_USER, r::BACKUP_USER, 0o700)?;
            sys::ensure_dir(r::STATE, "root", "root", 0o700)?;
            Ok(())
        }),
    ));

    // 3. PostgreSQL.
    s.push(step(
        format!("PostgreSQL {major}"),
        vec![
            format!(
                "the cluster {major}/main (created if missing; a cluster setup made gets listen_addresses = '', no TCP)"
            ),
            format!(
                "pg_ident.conf: {} → {}, {} and root → {}",
                r::USER,
                r::APP_ROLE,
                r::BACKUP_USER,
                r::OWNER_ROLE
            ),
            format!(
                "pg_hba.conf, first: local {} {},{} peer map=sovrel",
                r::DB,
                r::APP_ROLE,
                r::OWNER_ROLE
            ),
            format!(
                "roles {} and {}, database {} owned by {}; no passwords",
                r::OWNER_ROLE,
                r::APP_ROLE,
                r::DB,
                r::OWNER_ROLE
            ),
        ],
        Box::new(postgres),
    ));

    // 4. Secrets and settings.
    let first = d.first;
    let secrets = d.secrets.clone();
    let new_eve_secret = d.change.eve_secret.clone();
    let site_for_env = site.clone();
    let mut detail = Vec::new();
    if first {
        detail.push(format!(
            "{}/{{{},{},{}}} (root, 600): a new vault key, the EVE Secret Key, the setup link's token",
            r::CREDS,
            r::CRED_VAULT,
            r::CRED_EVE_SECRET,
            r::CRED_SETUP_TOKEN
        ));
        detail.push("a backup key pair from age-keygen: the public key is written, the secret key is shown once".into());
        detail.push(format!(
            "{} (root:{}, 640): PUBLIC_URL={}, EVE_CLIENT_ID, LISTEN={}, DATABASE_URL over the socket",
            r::ENV_FILE,
            r::USER,
            site.public_url,
            r::listen(&site)
        ));
        detail.push(format!(
            "{} (root:{}, 640): the backup settings",
            r::BACKUP_ENV,
            r::BACKUP_USER
        ));
    } else {
        detail.push(format!(
            "{}: LISTEN and the tunnel's settings follow PUBLIC_URL, {} and {}; the rest is kept",
            r::ENV_FILE,
            r::KEY_HTTPS,
            r::KEY_PORT
        ));
        detail.push(format!(
            "{} and {} are kept{}; owners and modes are put right",
            r::BACKUP_ENV,
            r::CREDS,
            if d.change.eve_secret.is_some() {
                ", but for the new EVE Secret Key"
            } else {
                ""
            }
        ));
    }
    s.push(step(
        "Secrets and settings",
        detail,
        Box::new(move |cx| {
            if let Some((g, eve_secret)) = &secrets {
                for (name, value) in [
                    (r::CRED_VAULT, g.vault_key.as_str()),
                    (r::CRED_EVE_SECRET, eve_secret.as_str()),
                    (r::CRED_SETUP_TOKEN, g.setup_token.as_str()),
                ] {
                    sys::write_file(
                        &format!("{}/{name}", r::CREDS),
                        value.as_bytes(),
                        "root",
                        "root",
                        0o600,
                        false,
                    )?;
                }
            }
            if let Some(v) = &new_eve_secret {
                sys::write_file(
                    &format!("{}/{}", r::CREDS, r::CRED_EVE_SECRET),
                    v.as_bytes(),
                    "root",
                    "root",
                    0o600,
                    true,
                )?;
            }
            for name in [r::CRED_VAULT, r::CRED_EVE_SECRET, r::CRED_SETUP_TOKEN] {
                let path = format!("{}/{name}", r::CREDS);
                if !sys::exists(&path) {
                    return Err(format!("{path} is missing; Sovrel can't start without it"));
                }
                // Kept as it is; only its owner and mode are put right.
                sys::write_file(&path, b"", "root", "root", 0o600, false)?;
            }
            let tunnel = format!("{}/{}", r::CREDS, r::CRED_TUNNEL);
            if sys::exists(&tunnel) {
                sys::write_file(&tunnel, b"", "root", "root", 0o600, false)?;
            }
            let env = r::Site {
                pg_port: cx.pg_port,
                ..site_for_env.clone()
            };
            let text = match std::fs::read_to_string(r::ENV_FILE) {
                Ok(old) => {
                    let (new, ours) = follow(&old, &env, r::listen);
                    if !ours {
                        cx.out
                            .say("    LISTEN was set by hand, so it is kept as it is");
                    }
                    new
                }
                Err(_) => r::sovrel_env(&env),
            };
            sys::write_file(r::ENV_FILE, text.as_bytes(), "root", r::USER, 0o640, true)?;
            if !sys::exists(r::BACKUP_ENV) {
                let key = sovrel_setup::backup_key(&format!("{}/current/age-keygen", r::PREFIX))?;
                sys::write_file(
                    r::BACKUP_ENV,
                    r::backup_env(&key.recipient, cx.pg_port).as_bytes(),
                    "root",
                    r::BACKUP_USER,
                    0o640,
                    false,
                )?;
                cx.backup_key = Some(key);
            } else {
                sys::write_file(r::BACKUP_ENV, b"", "root", r::BACKUP_USER, 0o640, false)?;
            }
            Ok(())
        }),
    ));

    // 5. The schema.
    s.push(step(
        "Database schema",
        vec![format!(
            "sovrel migrate, as root over the socket ({})",
            r::OWNER_ROLE
        )],
        Box::new(|cx| {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let out = sys::run(
                Command::new(exe)
                    .arg("migrate")
                    .env(
                        "DATABASE_MIGRATE_URL",
                        r::database_url(r::OWNER_ROLE, cx.pg_port),
                    )
                    .env_remove("DATABASE_URL"),
            )?;
            cx.out.say(format!("    {}", out.trim()));
            Ok(())
        }),
    ));

    // 6. The tunnel.
    if https == Https::Tunnel {
        let tunnel = d.tunnel.clone();
        let host = site.host.clone();
        // One made on the dashboard can't be moved from here.
        let movable = (!site.tunnel_from_token).then_some(Move {
            replace_dns: d.replace_dns,
            rerouted: false,
        });
        let detail = match &tunnel {
            Tunnel::Api { replace_dns, .. } => vec![
                format!(
                    "Cloudflare API: the zone holding {host}, a remotely managed tunnel, its route to unix:{}, the DNS record{}",
                    r::TUNNEL_SOCK,
                    if *replace_dns { " (replacing one already there)" } else { "" }
                ),
                "the API token is sealed into the database with the vault key, as Admin → Tunnel does".into(),
                format!("{}/{} (root, 600): the connector token", r::CREDS, r::CRED_TUNNEL),
            ],
            Tunnel::Token(_) => vec![format!(
                "{}/{} (root, 600): the connector token from the dashboard; point its public hostname at unix:{}",
                r::CREDS,
                r::CRED_TUNNEL,
                r::TUNNEL_SOCK
            )],
            _ => vec![format!(
                "kept as it is; with no {}/{} yet, the connector waits until a token is added (sovrel setup --tunnel-token, or --cloudflare-api-token)",
                r::CREDS,
                r::CRED_TUNNEL
            )],
        };
        s.push(step(
            "Cloudflare Tunnel",
            detail,
            Box::new(move |cx| tunnel_step(cx, &host, tunnel, movable)),
        ));
    }

    // 7. Units.
    let units = unit_files(&site, d.backup_hour);
    let names: Vec<String> = units.iter().map(|(n, _)| n.to_string()).collect();
    s.push(step(
        "systemd units",
        vec![
            format!("{}/{{{}}}", r::UNITS, names.join(",")),
            format!(
                "sovrel runs as {}, sandboxed; secrets arrive as systemd credentials; backups daily at {:02}:00",
                r::USER,
                d.backup_hour
            ),
        ],
        Box::new(move |cx| {
            drop_other_edges(https, cx.out)?;
            for (name, text) in &units {
                sys::write_file(
                    &format!("{}/{name}", r::UNITS),
                    text.as_bytes(),
                    "root",
                    "root",
                    0o644,
                    true,
                )?;
            }
            sys::systemctl(&["daemon-reload"])?;
            sys::systemctl(&["enable", "sovrel.service", "sovrel-backup.timer"])?;
            if names.iter().any(|n| n == "sovrel-cloudflared.service") {
                sys::systemctl(&["enable", "sovrel-cloudflared.service"])?;
            }
            Ok(())
        }),
    ));

    // 8. Caddy.
    if https == Https::Caddy {
        let host = site.host.clone();
        s.push(step(
            "Caddy",
            vec![
                format!(
                    "{}/sovrel.caddy: {host} → unix/{}",
                    r::CADDY_SITES,
                    r::CADDY_SOCK
                ),
                format!(
                    "{}: `{}` added (the package's untouched example is replaced, a copy kept in {})",
                    r::CADDYFILE,
                    r::CADDY_IMPORT,
                    r::STATE
                ),
                "Caddy gets its certificate for the host on first start: DNS must already point here, and ports 80 and 443 be open".into(),
            ],
            Box::new(move |_| caddy_step(&host)),
        ));
    }

    // 9. Start and check.
    s.push(step(
        "Start",
        vec![
            "systemctl restart sovrel; start the backup timer (and the connector, with a token)"
                .into(),
            format!("wait for http://127.0.0.1:{}/api/v1/health", site.port),
            "the first backup, if there is none yet".into(),
        ],
        Box::new(move |cx| start_step(cx, site.port, https)),
    ));
    s
}

fn postgres(cx: &mut Ctx) -> Res<()> {
    let major = cx.pg_major;
    if sys::cluster_port(major).is_none() {
        sys::run(Command::new("pg_createcluster").args([&major.to_string(), "main", "--start"]))?;
    }
    sys::systemctl(&["enable", "--now", &format!("postgresql@{major}-main")])?;
    let port = sys::cluster_port(major).ok_or("the PostgreSQL cluster has no port")?;
    cx.pg_port = port;
    let marker = format!("{}/postgresql-cluster", r::STATE);
    if !cx.cluster_existed && !sys::exists(&marker) {
        sys::write_file(
            &marker,
            format!("{major}/main was created by sovrel setup\n").as_bytes(),
            "root",
            "root",
            0o600,
            false,
        )?;
    }
    let conf = format!("/etc/postgresql/{major}/main");
    let mut restart = false;
    if sys::exists(&marker) {
        let now = sys::run(Command::new("pg_conftool").args([
            &major.to_string(),
            "main",
            "show",
            "-s",
            "listen_addresses",
        ]));
        // Not set in the file (an error here) means the default, `localhost`.
        let off = now.is_ok_and(|v| v.trim().trim_matches('\'').is_empty());
        if !off {
            sys::run(Command::new("pg_conftool").args([
                &major.to_string(),
                "main",
                "set",
                "listen_addresses",
                "",
            ]))?;
            restart = true;
        }
    }
    for (file, block, top) in [
        ("pg_ident.conf", r::pg_ident(), false),
        ("pg_hba.conf", r::pg_hba(), true),
    ] {
        let path = format!("{conf}/{file}");
        let text = std::fs::read_to_string(&path).map_err(|e| format!("can't read {path}: {e}"))?;
        sys::write_file(
            &path,
            r::with_block(&text, &block, top).as_bytes(),
            "postgres",
            "postgres",
            0o640,
            true,
        )?;
    }
    let unit = format!("postgresql@{major}-main");
    if restart {
        sys::systemctl(&["restart", &unit])?;
    } else {
        sys::systemctl(&["reload", &unit])?;
    }
    sys::psql_postgres(
        port,
        &format!(
            "SELECT 'CREATE ROLE {o} LOGIN' WHERE NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = '{o}')\\gexec\n\
             SELECT 'CREATE ROLE {a} LOGIN' WHERE NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = '{a}')\\gexec\n\
             SELECT 'CREATE DATABASE {d} OWNER {o}' WHERE NOT EXISTS (SELECT 1 FROM pg_database WHERE datname = '{d}')\\gexec\n\
             GRANT CONNECT ON DATABASE {d} TO {a};\n",
            o = r::OWNER_ROLE,
            a = r::APP_ROLE,
            d = r::DB
        ),
    )?;
    cx.out
        .say(format!("    cluster {major}/main on port {port}"));
    Ok(())
}

fn tunnel_step(cx: &mut Ctx, host: &str, tunnel: Tunnel, movable: Option<Move>) -> Res<()> {
    let cred = format!("{}/{}", r::CREDS, r::CRED_TUNNEL);
    match tunnel {
        Tunnel::Token(t) => {
            sys::write_file(&cred, t.as_bytes(), "root", "root", 0o600, true)?;
            cx.out.say(format!(
                "    connector token saved; in the Cloudflare dashboard, route {host} to unix:{}",
                r::TUNNEL_SOCK
            ));
        }
        Tunnel::Api { token, replace_dns } => {
            let rt = tokio::runtime::Runtime::new().map_err(|e| e.to_string())?;
            let connector = rt.block_on(provision_tunnel(
                std::path::Path::new(&format!("{}/{}", r::CREDS, r::CRED_VAULT)),
                &r::database_url(r::OWNER_ROLE, cx.pg_port),
                &format!("unix:{}", r::TUNNEL_SOCK),
                host,
                &token,
                replace_dns,
                cx.out,
            ))?;
            sys::write_file(&cred, connector.as_bytes(), "root", "root", 0o600, true)?;
            cx.out.say(format!(
                "    tunnel created; {host} points at it. Admin → Tunnel manages it from now on"
            ));
        }
        Tunnel::Keep | Tunnel::No => {
            if let Some(how) = movable {
                let rt = tokio::runtime::Runtime::new().map_err(|e| e.to_string())?;
                let moved = rt.block_on(move_tunnel(
                    std::path::Path::new(&format!("{}/{}", r::CREDS, r::CRED_VAULT)),
                    &r::database_url(r::OWNER_ROLE, cx.pg_port),
                    &format!("unix:{}", r::TUNNEL_SOCK),
                    host,
                    how,
                    cx.out,
                ))?;
                if let Some(t) = moved {
                    sys::write_file(&cred, t.as_bytes(), "root", "root", 0o600, true)?;
                }
            }
            if !sys::exists(&cred) {
                cx.out.say(
                    "    no connector token yet: run sovrel setup again with --tunnel-token or --cloudflare-api-token",
                );
            }
        }
    }
    Ok(())
}

fn caddy_step(host: &str) -> Res<()> {
    sys::ensure_dir(r::CADDY_SITES, "root", "root", 0o755)?;
    sys::write_file(
        &format!("{}/sovrel.caddy", r::CADDY_SITES),
        r::caddy_site(host).as_bytes(),
        "root",
        "root",
        0o644,
        true,
    )?;
    let now = std::fs::read_to_string(r::CADDYFILE).unwrap_or_default();
    if !now.lines().any(|l| l.trim() == r::CADDY_IMPORT) {
        if caddyfile_untouched() {
            sys::write_file(
                &format!("{}/Caddyfile.package", r::STATE),
                now.as_bytes(),
                "root",
                "root",
                0o600,
                false,
            )?;
            sys::write_file(
                r::CADDYFILE,
                r::CADDYFILE_OURS.as_bytes(),
                "root",
                "root",
                0o644,
                true,
            )?;
        } else {
            sys::write_file(
                &format!("{}/Caddyfile.before-sovrel", r::STATE),
                now.as_bytes(),
                "root",
                "root",
                0o600,
                false,
            )?;
            let sep = if now.ends_with('\n') || now.is_empty() {
                ""
            } else {
                "\n"
            };
            sys::write_file(
                r::CADDYFILE,
                format!(
                    "{now}{sep}\n# Added by sovrel setup: one file per site.\n{}\n",
                    r::CADDY_IMPORT
                )
                .as_bytes(),
                "root",
                "root",
                0o644,
                true,
            )?;
        }
    }
    sys::run(Command::new("caddy").args([
        "validate",
        "--adapter",
        "caddyfile",
        "--config",
        r::CADDYFILE,
    ]))?;
    sys::systemctl(&["enable", "--now", "caddy.service"])?;
    sys::systemctl(&["reload-or-restart", "caddy.service"])?;
    Ok(())
}

/// The Caddyfile is still the package's example: its MD5 is the one dpkg recorded.
fn caddyfile_untouched() -> bool {
    let Ok(conffiles) =
        sys::run(Command::new("dpkg-query").args(["-W", "-f=${Conffiles}", "caddy"]))
    else {
        return false;
    };
    let Some(want) = conffiles.lines().find_map(|l| {
        let mut f = l.split_whitespace();
        (f.next() == Some(r::CADDYFILE))
            .then(|| f.next().map(str::to_string))
            .flatten()
    }) else {
        return false;
    };
    sys::run(Command::new("md5sum").arg(r::CADDYFILE))
        .ok()
        .and_then(|o| o.split_whitespace().next().map(str::to_string))
        .is_some_and(|got| got == want)
}

fn start_step(cx: &mut Ctx, port: u16, https: Https) -> Res<()> {
    sys::systemctl(&["restart", "sovrel.service"])?;
    sys::systemctl(&["start", "sovrel-backup.timer"])?;
    let deadline = Instant::now() + Duration::from_secs(120);
    while !sys::healthy(port) {
        if Instant::now() > deadline {
            let log = sys::run(Command::new("journalctl").args([
                "-u",
                "sovrel.service",
                "-n",
                "30",
                "--no-pager",
            ]))
            .unwrap_or_default();
            return Err(format!(
                "Sovrel didn't become healthy in two minutes. Its last log lines:\n{log}"
            ));
        }
        std::thread::sleep(Duration::from_secs(2));
    }
    cx.out.say("    Sovrel is up and healthy");
    if https == Https::Tunnel && sys::exists(&format!("{}/{}", r::CREDS, r::CRED_TUNNEL)) {
        sys::systemctl(&["restart", "sovrel-cloudflared.service"])?;
    }
    let none_yet = std::fs::read_dir(r::BACKUPS)
        .map(|d| d.flatten().next().is_none())
        .unwrap_or(true);
    if none_yet {
        cx.out.say("    taking the first backup");
        sys::systemctl(&["start", "sovrel-backup.service"])
            .map_err(|e| format!("the first backup failed: {e}\n(journalctl -u sovrel-backup)"))?;
        cx.out.say("    first backup written");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use sovrel_setup::Generated;

    #[test]
    fn the_plan_follows_the_https_choice() {
        let d = |https| Decided {
            first: true,
            site: Site {
                public_url: "https://auth.example.com".into(),
                host: "auth.example.com".into(),
                eve_client_id: "id".into(),
                https,
                port: 8080,
                pg_port: 0,
                pg_major: r::PG_MAJOR,
                tunnel_from_token: false,
                site_operator: String::new(),
                site_contact: String::new(),
            },
            codename: "bookworm".into(),
            tunnel: if https == Https::Tunnel {
                Tunnel::Keep
            } else {
                Tunnel::No
            },
            secrets: Some((Generated::new(), "s".into())),
            backup_hour: 3,
            replace_dns: false,
            change: Default::default(),
        };
        let titles = |h| {
            steps(&d(h))
                .into_iter()
                .map(|s| s.title)
                .collect::<Vec<_>>()
        };
        assert!(titles(Https::Caddy).contains(&"Caddy".to_string()));
        assert!(!titles(Https::Caddy).contains(&"Cloudflare Tunnel".to_string()));
        assert!(titles(Https::Tunnel).contains(&"Cloudflare Tunnel".to_string()));
        assert!(!titles(Https::None).contains(&"Caddy".to_string()));
        let plan: Vec<String> = steps(&d(Https::Caddy))
            .into_iter()
            .flat_map(|s| s.detail)
            .collect();
        let text = plan.join("\n");
        assert!(text.contains("deb https://apt.postgresql.org/pub/repos/apt bookworm-pgdg main"));
        assert!(text.contains("dl.cloudsmith.io"));
        assert!(!text.contains("pkg.cloudflare.com"));
        // The plan never shows a secret.
        let secrets = d(Https::Caddy).secrets.unwrap().0;
        assert!(!text.contains(&secrets.vault_key));
        assert!(!text.contains(&secrets.setup_token));
    }
}
