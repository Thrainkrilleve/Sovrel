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

use std::io::{BufRead as _, IsTerminal as _, Write as _};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use sovrel_setup::{Ask, BackupKey, Generated, Https, Question};

use super::pgp::{self, Vendor};
use super::render::{self as r, Site};
use super::sys::{self, Res};

pub const HELP: &str = "\
sovrel setup: install Sovrel on this Linux host as a service, or repair an install.

  sudo sovrel setup                 questions in the terminal
  sudo sovrel setup --web           a page in the browser, on 127.0.0.1 (from another computer:
                                    ssh -L 9000:127.0.0.1:9000 <this host>)
  sudo sovrel setup --dry-run ...   check this host and show the plan; change nothing

Answers (each can also be an environment variable of the same name in capitals):
  --eve-client-id ID                the EVE application's Client ID (developers.eveonline.com)
  --eve-client-secret SECRET        its Secret Key (better: EVE_CLIENT_SECRET in the environment)
  --public-url URL                  the address pilots use, https://auth.example.com
  --https tunnel|caddy|proxy|none   Cloudflare Tunnel, Caddy with its own certificate, a proxy
                                    you already run (to 127.0.0.1:PORT), or this host only
  --cloudflare-api-token TOKEN      tunnel: create the tunnel and DNS record with this API token
                                    (Account: Cloudflare Tunnel Edit, Zone: DNS Edit, Zone Read)
  --tunnel-token TOKEN              tunnel: or run a tunnel made on the dashboard, by its token
  --replace-dns                     tunnel: replace a DNS record that already has the hostname
  --site-operator TEXT              who runs this site, for the privacy page (optional)
  --site-contact TEXT               how pilots reach them about their data (optional)

Other options:
  --port PORT                       Sovrel's local port on 127.0.0.1 (8080)
  --backup-hour HOUR                the daily backup's hour, 0 to 23 (3)
  --web-port PORT                   the setup page's port (9000)
  -y, --yes                         ask nothing: no confirmation, defaults for the rest
  --dry-run                         check and show the plan only
";

#[derive(Debug, Clone, Default)]
pub struct Options {
    pub dry_run: bool,
    pub yes: bool,
    pub web: bool,
    pub web_port: u16,
    pub port: Option<u16>,
    pub backup_hour: u8,
    /// `--backup-hour` was given; a repair otherwise keeps the installed hour.
    pub backup_hour_given: bool,
    pub replace_dns: bool,
    /// `--units`: only write the unit files (run by `sovrel update`).
    pub units: bool,
    /// Answers given as flags, by their environment variable name.
    pub given: Vec<(String, String)>,
}

const CLOUDFLARE_API_TOKEN: &str = "CLOUDFLARE_API_TOKEN";

pub fn parse(args: &[String]) -> Result<Options, String> {
    let mut o = Options {
        web_port: 9000,
        backup_hour: 3,
        ..Options::default()
    };
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let (flag, inline) = match a.split_once('=') {
            Some((f, v)) if f.starts_with("--") => (f, Some(v.to_string())),
            _ => (a.as_str(), None),
        };
        let mut value = |name: &str| -> Result<String, String> {
            inline
                .clone()
                .or_else(|| it.next().cloned())
                .ok_or_else(|| format!("{name} needs a value"))
        };
        match flag {
            "--dry-run" => o.dry_run = true,
            "-y" | "--yes" => o.yes = true,
            "--web" => o.web = true,
            // For `sovrel update`; not in the help.
            "--units" => o.units = true,
            "--replace-dns" => o.replace_dns = true,
            "--web-port" => o.web_port = port_value(flag, &value(flag)?)?,
            "--port" => o.port = Some(port_value(flag, &value(flag)?)?),
            "--backup-hour" => {
                let v = value(flag)?;
                o.backup_hour_given = true;
                o.backup_hour = v
                    .parse()
                    .ok()
                    .filter(|h| *h < 24)
                    .ok_or("--backup-hour must be 0 to 23")?;
            }
            "--eve-client-id" => o
                .given
                .push((sovrel_setup::EVE_CLIENT_ID.into(), value(flag)?)),
            "--eve-client-secret" => o
                .given
                .push((sovrel_setup::EVE_CLIENT_SECRET.into(), value(flag)?)),
            "--public-url" => o
                .given
                .push((sovrel_setup::PUBLIC_URL.into(), value(flag)?)),
            "--https" => o.given.push((sovrel_setup::HTTPS.into(), value(flag)?)),
            "--tunnel-token" => o
                .given
                .push((sovrel_setup::CLOUDFLARE_TUNNEL_TOKEN.into(), value(flag)?)),
            "--cloudflare-api-token" => o.given.push((CLOUDFLARE_API_TOKEN.into(), value(flag)?)),
            "--site-operator" => o
                .given
                .push((sovrel_setup::SITE_OPERATOR.into(), value(flag)?)),
            "--site-contact" => o
                .given
                .push((sovrel_setup::SITE_CONTACT.into(), value(flag)?)),
            other => return Err(format!("unknown option {other} (sovrel setup --help)")),
        }
    }
    Ok(o)
}

fn port_value(flag: &str, v: &str) -> Result<u16, String> {
    v.parse::<u16>()
        .ok()
        .filter(|p| *p > 0)
        .ok_or_else(|| format!("{flag} must be a port number"))
}

/// Where setup's lines go: the terminal, and the page when there is one.
#[derive(Clone, Default)]
pub struct Out {
    pub lines: Option<Arc<Mutex<Vec<String>>>>,
}

impl Out {
    pub fn say(&self, s: impl AsRef<str>) {
        for line in s.as_ref().lines() {
            println!("{line}");
            if let Some(l) = &self.lines {
                l.lock().expect("log lock").push(line.to_string());
            }
        }
        let _ = std::io::stdout().flush();
    }
}

/// How the tunnel is connected.
#[derive(Clone)]
pub enum Tunnel {
    /// Not a tunnel install.
    No,
    /// Created now through Cloudflare's API.
    Api { token: String, replace_dns: bool },
    /// Run by a connector token from the dashboard.
    Token(String),
    /// Keep what is there (a repair), or nothing yet: added later.
    Keep,
}

/// What this run will do.
pub struct Decided {
    pub first: bool,
    pub site: Site,
    pub codename: String,
    pub tunnel: Tunnel,
    /// Made for a first install only.
    pub secrets: Option<(Generated, String)>,
    pub backup_hour: u8,
}

/// What the operator gets at the end.
#[derive(Debug, Default, Clone, serde::Serialize)]
pub struct Outcome {
    /// The backup secret key and the vault key, shown once (first install only).
    pub save: Option<String>,
    pub setup_link: Option<String>,
    pub doctor: Vec<String>,
    pub doctor_ok: bool,
}

// ---------------------------------------------------------------------------------------------
// Checks
// ---------------------------------------------------------------------------------------------

/// Supported (tested) releases, and the apt.postgresql.org suites that exist.
const TESTED: [(&str, &str); 4] = [
    ("debian", "12"),
    ("debian", "13"),
    ("ubuntu", "24.04"),
    ("ubuntu", "26.04"),
];
const PGDG_SUITES: [&str; 4] = ["bookworm", "trixie", "noble", "resolute"];

pub struct Checked {
    pub codename: String,
    pub warnings: Vec<String>,
    pub errors: Vec<String>,
}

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
        // Supported.
    } else if id == "debian" || id == "ubuntu" || like.contains("debian") || like.contains("ubuntu")
    {
        c.warnings.push(format!(
            "{name} works but isn't tested; supported are Debian 12/13 and Ubuntu 24.04/26.04"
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
                for p in [80, 443] {
                    if !sys::port_free("0.0.0.0", p) {
                        c.errors.push(format!(
                            "port {p} is taken, and Caddy needs it; stop what uses it, or choose another HTTPS option"
                        ));
                    }
                }
            }
        }
    }
    c
}

// ---------------------------------------------------------------------------------------------
// Answers
// ---------------------------------------------------------------------------------------------

/// Questions in the terminal. Without one, it says which flags to give.
struct Tty {
    /// `--yes`: ask nothing, even with a terminal.
    quiet: bool,
}

impl Ask for Tty {
    fn ask(&mut self, q: &Question) -> Result<String, String> {
        if self.quiet || !std::io::stdin().is_terminal() {
            // A script gives what it needs; the rest takes its default or stays empty.
            if let Some(d) = &q.default {
                return Ok(d.clone());
            }
            if q.optional {
                return Ok(String::new());
            }
            return Err(format!(
                "{} isn't given and there's no terminal to ask in. Give it as a flag (sovrel setup --help), or use --web",
                q.key
            ));
        }
        loop {
            let prompt = match &q.default {
                Some(d) => format!("{} [{d}]: ", q.prompt),
                None => format!("{}: ", q.prompt),
            };
            let line = if q.secret {
                rpassword::prompt_password(&prompt).map_err(|e| e.to_string())?
            } else {
                print!("{prompt}");
                let _ = std::io::stdout().flush();
                let mut s = String::new();
                std::io::stdin()
                    .lock()
                    .read_line(&mut s)
                    .map_err(|e| e.to_string())?;
                s
            };
            let v = line.trim().to_string();
            if !v.is_empty() {
                return Ok(v);
            }
            if let Some(d) = &q.default {
                return Ok(d.clone());
            }
            if q.optional {
                return Ok(String::new());
            }
        }
    }
}

/// The value of an answer given as a flag, or as an environment variable.
fn given_value(given: &[(String, String)], key: &str) -> Option<String> {
    given
        .iter()
        .rev()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.clone())
        .or_else(|| std::env::var(key).ok())
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

/// The answers for a first install, from `given` and then `ask`.
pub fn answers(
    o: &Options,
    given: &[(String, String)],
    ask: &mut dyn Ask,
) -> Result<(Site, Tunnel, String), String> {
    let mut a = sovrel_setup::collect(|k| given_value(given, k), ask)?;
    // The Cloudflare API token is asked before the privacy page's questions.
    let api_given = given_value(given, CLOUDFLARE_API_TOKEN);
    let wants_api =
        Https::parse(&a.https).ok() == Some(Https::Tunnel) && a.tunnel_token.trim().is_empty();
    let api = match api_given {
        Some(t) => t,
        None if wants_api => ask.ask(&Question {
            key: CLOUDFLARE_API_TOKEN,
            prompt: "Cloudflare API token, to create the tunnel and DNS record now (or leave empty to add the tunnel later)",
            default: None,
            optional: true,
            secret: true,
        })?,
        None => String::new(),
    };
    sovrel_setup::collect_site(&mut a, |k| given_value(given, k), ask)?;
    let i = a.check()?;
    if i.test.is_some() {
        return Err("INSTALL_NAME and INSTALL_PORT are for Docker test installs".into());
    }
    let url = url::Url::parse(&i.public_url).map_err(|e| format!("PUBLIC_URL: {e}"))?;
    if matches!(i.https, Https::Caddy | Https::Tunnel) {
        if url.scheme() != "https" || url.port().is_some() || url.path() != "/" {
            return Err(format!(
                "with {}, PUBLIC_URL must be https://<host> with no port or path",
                i.https.as_str()
            ));
        }
        if matches!(i.host.as_str(), "localhost" | "127.0.0.1") {
            return Err(format!(
                "with {}, PUBLIC_URL must be a real host name",
                i.https.as_str()
            ));
        }
    }
    // With "this host only", the port in the address is the one Sovrel listens on.
    let port = match (o.port, i.https, url.port()) {
        (Some(p), _, _) => p,
        (None, Https::None, Some(p)) => p,
        _ => 8080,
    };
    let tunnel = if i.https != Https::Tunnel {
        Tunnel::No
    } else if !i.tunnel_token.is_empty() {
        Tunnel::Token(i.tunnel_token.clone())
    } else {
        if api.is_empty() {
            Tunnel::Keep
        } else {
            Tunnel::Api {
                token: api,
                replace_dns: o.replace_dns,
            }
        }
    };
    let site = Site {
        public_url: i.public_url.clone(),
        host: i.host.clone(),
        eve_client_id: i.eve_client_id.clone(),
        https: i.https,
        port,
        pg_port: 0,
        pg_major: r::PG_MAJOR,
        tunnel_from_token: matches!(tunnel, Tunnel::Token(_)),
        site_operator: i.site_operator.clone(),
        site_contact: i.site_contact.clone(),
    };
    Ok((site, tunnel, i.eve_client_secret))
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

/// Decides the run: a first install from the answers, or a repair of what is installed.
pub fn decide(o: &Options, ask: &mut dyn Ask, out: &Out) -> Result<Decided, String> {
    let first = !sys::exists(r::ENV_FILE);
    let (site, tunnel, secrets) = if first {
        let (site, tunnel, eve_secret) = answers(o, &o.given, ask)?;
        (site, tunnel, Some((Generated::new(), eve_secret)))
    } else {
        let site = installed_site()?;
        if o.given
            .iter()
            .any(|(k, _)| k != sovrel_setup::CLOUDFLARE_TUNNEL_TOKEN && k != CLOUDFLARE_API_TOKEN)
        {
            out.say(format!(
                "Sovrel is installed here, so this run repairs it. Its settings stay as they are in {}; change them there.",
                r::ENV_FILE
            ));
        }
        // A repair may finish the tunnel: a token or an API token given now is used.
        let tunnel = if site.https != Https::Tunnel {
            Tunnel::No
        } else if let Some(t) = given_value(&o.given, sovrel_setup::CLOUDFLARE_TUNNEL_TOKEN) {
            Tunnel::Token(t)
        } else if let Some(t) = given_value(&o.given, CLOUDFLARE_API_TOKEN) {
            Tunnel::Api {
                token: t,
                replace_dns: o.replace_dns,
            }
        } else {
            Tunnel::Keep
        };
        (site, tunnel, None)
    };
    Ok(Decided {
        first,
        site,
        codename: String::new(),
        tunnel,
        secrets,
        backup_hour: if first || o.backup_hour_given {
            o.backup_hour
        } else {
            installed_backup_hour().unwrap_or(o.backup_hour)
        },
    })
}

// ---------------------------------------------------------------------------------------------
// The plan
// ---------------------------------------------------------------------------------------------

/// State carried between steps.
pub struct Ctx<'a> {
    pub out: &'a Out,
    pub pg_port: u16,
    pub pg_major: u32,
    pub cluster_existed: bool,
    pub backup_key: Option<BackupKey>,
}

type Run = Box<dyn FnOnce(&mut Ctx) -> Res<()> + Send>;

pub struct Step {
    pub title: String,
    pub detail: Vec<String>,
    pub run: Run,
}

fn step(title: impl Into<String>, detail: Vec<String>, run: Run) -> Step {
    Step {
        title: title.into(),
        detail,
        run,
    }
}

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
            "kept as they are: {}, {} and {}; only owners and modes are put right",
            r::ENV_FILE,
            r::BACKUP_ENV,
            r::CREDS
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
            sys::write_file(
                r::ENV_FILE,
                r::sovrel_env(&env).as_bytes(),
                "root",
                r::USER,
                0o640,
                false,
            )?;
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
            Box::new(move |cx| tunnel_step(cx, &host, tunnel)),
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
        Box::new(move |_| {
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

fn tunnel_step(cx: &mut Ctx, host: &str, tunnel: Tunnel) -> Res<()> {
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
            let connector = rt.block_on(provision_tunnel(cx.pg_port, host, &token, replace_dns))?;
            sys::write_file(&cred, connector.as_bytes(), "root", "root", 0o600, true)?;
            cx.out.say(format!(
                "    tunnel created; {host} points at it. Admin → Tunnel manages it from now on"
            ));
        }
        Tunnel::Keep | Tunnel::No => {
            if !sys::exists(&cred) {
                cx.out.say(
                    "    no connector token yet: run sovrel setup again with --tunnel-token or --cloudflare-api-token",
                );
            }
        }
    }
    Ok(())
}

/// Does what Admin → Tunnel's setup does: provision, then store the sealed API token.
async fn provision_tunnel(
    pg_port: u16,
    host: &str,
    api_token: &str,
    replace_dns: bool,
) -> Res<String> {
    use crate::tunnel::{Cloudflare, provision};
    let vault_key = std::fs::read_to_string(format!("{}/{}", r::CREDS, r::CRED_VAULT))
        .map_err(|e| format!("can't read the vault key: {e}"))?;
    let vault = crate::vault::TokenVault::from_env_str(vault_key.trim())
        .map_err(|e| format!("the vault key: {e}"))?;
    // Sealed first: a vault key that can't seal must not leave a tunnel behind.
    let sealed = crate::tunnel::seal_api_token(&vault, api_token)
        .map_err(|e| format!("can't seal the API token with the vault key: {e}"))?;
    let db = sqlx::PgPool::connect(&r::database_url(r::OWNER_ROLE, pg_port))
        .await
        .map_err(|e| format!("can't reach the database: {e}"))?;
    let previous: Option<(String, String)> =
        sqlx::query_as("SELECT account_id, tunnel_id FROM tunnel_config")
            .fetch_optional(&db)
            .await
            .map_err(|e| e.to_string())?;
    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| e.to_string())?;
    let base = std::env::var("SOVREL_CLOUDFLARE_API")
        .unwrap_or_else(|_| crate::tunnel::CLOUDFLARE_API.to_string());
    let cf = Cloudflare {
        http: &http,
        base: &base,
        token: api_token,
    };
    let hostname = crate::tunnel::clean_hostname(host)?;
    let p = provision(
        &cf,
        &hostname,
        &format!("unix:{}", r::TUNNEL_SOCK),
        replace_dns,
        previous.as_ref().map(|(a, t)| (a.as_str(), t.as_str())),
    )
    .await
    .map_err(|e| e.to_string())?;
    let mut conn = db.acquire().await.map_err(|e| e.to_string())?;
    crate::tunnel::store_setup(&mut conn, &hostname, &p, &sealed, None)
        .await
        .map_err(|e| format!("can't store the tunnel setup: {e}"))?;
    Ok(p.connector_token.to_string())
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

// ---------------------------------------------------------------------------------------------
// Running it
// ---------------------------------------------------------------------------------------------

pub fn print_plan(d: &Decided, out: &Out) {
    out.say(format!(
        "\n{} Sovrel at {} ({}), local port 127.0.0.1:{}:",
        if d.first {
            "Plan: install"
        } else {
            "Plan: repair"
        },
        d.site.public_url,
        match d.site.https {
            Https::Tunnel => "Cloudflare Tunnel",
            Https::Caddy => "Caddy",
            Https::Proxy => "a proxy you run",
            Https::None => "this host only",
        },
        d.site.port
    ));
    for (n, s) in steps(d).iter().enumerate() {
        out.say(format!("\n{}. {}", n + 1, s.title));
        for line in &s.detail {
            out.say(format!("   - {line}"));
        }
    }
    out.say("");
}

/// Runs the plan. Stops at the first step that fails; running setup again picks up from there.
pub fn execute(d: Decided, out: &Out) -> Res<Outcome> {
    let mut cx = Ctx {
        out,
        pg_port: 0,
        pg_major: d.site.pg_major,
        cluster_existed: true,
        backup_key: None,
    };
    let site = d.site.clone();
    let first = d.first;
    let vault_key = d.secrets.as_ref().map(|(g, _)| g.vault_key.clone());
    let all = steps(&d);
    let total = all.len();
    for (n, s) in all.into_iter().enumerate() {
        out.say(format!("[{}/{total}] {}", n + 1, s.title));
        (s.run)(&mut cx).map_err(|e| format!("{}: {e}", s.title))?;
    }
    let mut outcome = Outcome::default();
    if first {
        outcome.save = Some(
            sovrel_setup::save_screen(cx.backup_key.as_ref(), vault_key.as_deref())
                .replace("also in .env", "also in /etc/sovrel/credentials"),
        );
    }
    let token = std::fs::read_to_string(format!("{}/{}", r::CREDS, r::CRED_SETUP_TOKEN))
        .unwrap_or_default();
    if !token.trim().is_empty() {
        outcome.setup_link = Some(sovrel_setup::setup_link(&site.public_url, token.trim()));
    }
    let checks = super::doctor::checks();
    outcome.doctor_ok = !checks.iter().any(|c| c.0 == super::doctor::Level::Fail);
    outcome.doctor = checks.iter().map(super::doctor::line).collect();
    Ok(outcome)
}

pub fn finish(o: &Outcome, out: &Out) {
    out.say("\nsovrel doctor:");
    for l in &o.doctor {
        out.say(format!("  {l}"));
    }
    if let Some(s) = &o.save {
        out.say(s);
    }
    if let Some(link) = &o.setup_link {
        out.say(format!(
            "\nOpen this link and sign in with EVE: that character becomes the superadmin.\n\n  {link}\n\nIt works once. Then sign-in is the usual EVE sign-in."
        ));
    }
}

pub fn main(args: &[String]) -> i32 {
    if args.iter().any(|a| a == "-h" || a == "--help") {
        print!("{HELP}");
        return 0;
    }
    let o = match parse(args) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("sovrel setup: {e}");
            return 2;
        }
    };
    if !o.units
        && let Err(e) = super::pgupgrade::guard()
    {
        eprintln!("sovrel setup: {e}");
        return 1;
    }
    if o.units {
        return match write_units() {
            Ok(changed) if changed.is_empty() => 0,
            Ok(changed) => {
                println!("unit files written: {}", changed.join(", "));
                0
            }
            Err(e) => {
                eprintln!("sovrel setup --units: {e}");
                1
            }
        };
    }
    if o.web {
        return super::web::serve(o);
    }
    let out = Out::default();
    match run_terminal(&o, &out) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("\nsovrel setup: {e}");
            1
        }
    }
}

fn run_terminal(o: &Options, out: &Out) -> Res<()> {
    let mut d = decide(o, &mut Tty { quiet: o.yes }, out)?;
    let c = check_host(o.dry_run, d.first, Some(d.site.https), d.site.port);
    d.codename = c.codename.clone();
    for w in &c.warnings {
        out.say(format!("warning: {w}"));
    }
    for e in &c.errors {
        out.say(format!("refused: {e}"));
    }
    print_plan(&d, out);
    if o.dry_run {
        out.say("--dry-run: nothing was changed.");
        return if c.errors.is_empty() {
            Ok(())
        } else {
            Err("this host doesn't pass the checks above".into())
        };
    }
    if !c.errors.is_empty() {
        return Err("this host doesn't pass the checks above; nothing was changed".into());
    }
    if !o.yes {
        if !std::io::stdin().is_terminal() {
            return Err("give --yes to install without a terminal to confirm in".into());
        }
        print!("Go ahead? [y/N] ");
        let _ = std::io::stdout().flush();
        let mut s = String::new();
        std::io::stdin()
            .lock()
            .read_line(&mut s)
            .map_err(|e| e.to_string())?;
        if !matches!(s.trim(), "y" | "Y" | "yes") {
            return Err("stopped; nothing was changed".into());
        }
    }
    let outcome = execute(d, out)?;
    finish(&outcome, out);
    if outcome.doctor_ok {
        Ok(())
    } else {
        Err("installed, but sovrel doctor found a problem (above)".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Script(Vec<&'static str>);
    impl Ask for Script {
        fn ask(&mut self, q: &Question) -> Result<String, String> {
            if self.0.is_empty() {
                // The privacy page's two questions are optional: left empty.
                if q.key.starts_with("SITE_") {
                    return Ok(String::new());
                }
                return Err(format!("asked {}", q.key));
            }
            Ok(self.0.remove(0).to_string())
        }
    }

    fn given(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn flags() {
        let o = parse(
            &[
                "--dry-run",
                "--public-url=https://auth.example.com",
                "--https",
                "caddy",
                "--port",
                "8081",
                "-y",
            ]
            .map(String::from),
        )
        .unwrap();
        assert!(o.dry_run && o.yes);
        assert_eq!(o.port, Some(8081));
        assert_eq!(
            given_value(&o.given, "PUBLIC_URL").as_deref(),
            Some("https://auth.example.com")
        );
        assert!(parse(&["--port".into(), "0".into()]).is_err());
        assert!(parse(&["--backup-hour".into(), "24".into()]).is_err());
        assert!(parse(&["--what".into()]).is_err());
        assert!(parse(&["--port".into()]).is_err());
        let o = parse(&["--site-operator=the directors of Example Alliance".into()]).unwrap();
        let g = [
            ("EVE_CLIENT_ID", "id"),
            ("EVE_CLIENT_SECRET", "s"),
            ("PUBLIC_URL", "http://localhost:8080"),
            ("HTTPS", "none"),
        ];
        let mut all = given(&g);
        all.extend(o.given.clone());
        let (site, _, _) = answers(&o, &all, &mut Script(vec![])).unwrap();
        assert_eq!(site.site_operator, "the directors of Example Alliance");
        assert_eq!(site.site_contact, "");
        all.push(("SITE_CONTACT".into(), "$(reboot)".into()));
        assert!(answers(&o, &all, &mut Script(vec![])).is_err());
    }

    #[test]
    fn caddy_needs_a_real_https_address() {
        let o = Options::default();
        let g = given(&[
            ("EVE_CLIENT_ID", "id"),
            ("EVE_CLIENT_SECRET", "s"),
            ("PUBLIC_URL", "http://localhost:8080"),
            ("HTTPS", "caddy"),
        ]);
        assert!(answers(&o, &g, &mut Script(vec![])).is_err());
        let g = given(&[
            ("EVE_CLIENT_ID", "id"),
            ("EVE_CLIENT_SECRET", "s"),
            ("PUBLIC_URL", "https://auth.example.com"),
            ("HTTPS", "caddy"),
        ]);
        let (site, t, secret) = answers(&o, &g, &mut Script(vec![])).unwrap();
        assert_eq!(site.https, Https::Caddy);
        assert_eq!(site.port, 8080);
        assert!(matches!(t, Tunnel::No));
        assert_eq!(secret, "s");
    }

    #[test]
    fn local_only_takes_the_port_from_the_address() {
        let g = given(&[
            ("EVE_CLIENT_ID", "id"),
            ("EVE_CLIENT_SECRET", "s"),
            ("PUBLIC_URL", "http://localhost:8099"),
            ("HTTPS", "none"),
        ]);
        let (site, _, _) = answers(&Options::default(), &g, &mut Script(vec![])).unwrap();
        assert_eq!(site.port, 8099);
    }

    #[test]
    fn tunnel_by_token_by_api_or_later() {
        let base = [
            ("EVE_CLIENT_ID", "id"),
            ("EVE_CLIENT_SECRET", "s"),
            ("PUBLIC_URL", "https://auth.example.com"),
            ("HTTPS", "tunnel"),
        ];
        let o = Options::default();
        let mut g = given(&base);
        g.push(("CLOUDFLARE_TUNNEL_TOKEN".into(), "eyJ".into()));
        let (site, t, _) = answers(&o, &g, &mut Script(vec![])).unwrap();
        assert!(matches!(t, Tunnel::Token(ref x) if x == "eyJ"));
        assert!(site.tunnel_from_token);
        // No connector token: the API token is asked next.
        let (site, t, _) = answers(&o, &given(&base), &mut Script(vec!["", "cf-api"])).unwrap();
        assert!(matches!(t, Tunnel::Api { ref token, .. } if token == "cf-api"));
        assert!(!site.tunnel_from_token);
        let (_, t, _) = answers(&o, &given(&base), &mut Script(vec!["", ""])).unwrap();
        assert!(matches!(t, Tunnel::Keep));
    }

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
