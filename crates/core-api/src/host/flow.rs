// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! `sovrel setup`, the part every system shares: options, questions, the plan, running it, and
//! the tunnel made through Cloudflare's API. What a step does is the platform's: `setup.rs` on
//! Linux (apt, systemd), `win.rs` on Windows (installers, the service manager).

use std::io::{BufRead as _, IsTerminal as _, Write as _};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sovrel_setup::{Ask, BackupKey, Generated, Https, Question};

use super::change::{self, Change};
use super::cmd::Res;
use super::platform;
use super::site::{self as r, Site};

/// After the platform's own first lines ([`platform::INTRO`]).
pub const HELP: &str = "
Answers (each can also be an environment variable of the same name in capitals):
  --eve-client-id ID                the EVE application's Client ID (developers.eveonline.com;
                                    its callback is the address below + /sso/callback)
  --eve-client-secret SECRET        its Secret Key (better: EVE_CLIENT_SECRET in the environment)
  --public-url URL                  the address pilots use, https://auth.example.com
  --https tunnel|caddy|proxy|none   Cloudflare Tunnel, Caddy with its own certificate, a proxy
                                    you already run (to 127.0.0.1:PORT), or this host only
  --cloudflare-api-token TOKEN      tunnel: create the tunnel and DNS record with this API token
                                    (Account: Cloudflare Tunnel Edit, also called Cloudflare One
                                    Connector: cloudflared Write; Zone: DNS Edit, Zone Read)
  --tunnel-token TOKEN              tunnel: or run a tunnel made on the dashboard, by its token
  --replace-dns                     tunnel: replace a DNS record that already has the hostname
  --site-operator TEXT              who runs this site, for the privacy page (optional)
  --site-contact TEXT               how pilots reach them about their data (optional)

On an installed Sovrel, the options above change that setting and everything that follows from
it: the listener, Caddy or the tunnel, the services. Without options, setup repairs the install.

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
    pub replace_dns: bool,
    /// What this run changes on an installed Sovrel.
    pub change: Change,
}

/// What the operator gets at the end.
#[derive(Debug, Default, Clone, serde::Serialize)]
pub struct Outcome {
    /// The backup secret key and the vault key, shown once (first install only).
    pub save: Option<String>,
    pub setup_link: Option<String>,
    /// What a changed setting needs that setup can't do.
    pub by_hand: Vec<String>,
    pub doctor: Vec<String>,
    pub doctor_ok: bool,
}

pub struct Checked {
    pub codename: String,
    pub warnings: Vec<String>,
    pub errors: Vec<String>,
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
        if let Some(note) = &q.note {
            println!("\n{note}\n");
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
            println!("This one can't be left empty.");
        }
    }
}

/// The value of an answer given as a flag, or as an environment variable.
pub fn given_value(given: &[(String, String)], key: &str) -> Option<String> {
    given
        .iter()
        .rev()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.clone())
        .or_else(|| std::env::var(key).ok())
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

fn ask_api_token(ask: &mut dyn Ask) -> Result<String, String> {
    ask.ask(&Question {
        key: CLOUDFLARE_API_TOKEN,
        prompt: "Cloudflare API token, to create the tunnel and DNS record now (or leave empty to add the tunnel later)",
        note: None,
        default: None,
        optional: true,
        secret: true,
    })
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
        None if wants_api => ask_api_token(ask)?,
        None => String::new(),
    };
    sovrel_setup::collect_site(&mut a, |k| given_value(given, k), ask)?;
    let i = a.check()?;
    if i.test.is_some() {
        return Err("INSTALL_NAME and INSTALL_PORT are for Docker test installs".into());
    }
    let url = url::Url::parse(&i.public_url).map_err(|e| format!("PUBLIC_URL: {e}"))?;
    change::check_address(&i.public_url, i.https)?;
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

/// Decides the run: a first install from the answers, or a repair of what is installed.
pub fn decide(o: &Options, ask: &mut dyn Ask, out: &Out) -> Result<Decided, String> {
    let first = !platform::installed();
    let (site, tunnel, secrets, change) = if first {
        let (site, tunnel, eve_secret) = answers(o, &o.given, ask)?;
        let secrets = Some((Generated::new(), eve_secret));
        (site, tunnel, secrets, Change::default())
    } else {
        let was = platform::installed_site()?;
        let had_tunnel = was.https == Https::Tunnel;
        let (mut site, change) = change::decide(o, was, ask)?;
        if change.lines.is_empty() {
            out.say(format!(
                "Sovrel is installed here, so this run repairs it, with the settings in {}. To change one, give it as an option (sovrel setup --help).",
                platform::env_file()
            ));
        }
        // A token or an API token given now finishes the tunnel, or replaces it.
        let tunnel = if site.https != Https::Tunnel {
            Tunnel::No
        } else if let Some(t) = given_value(&o.given, sovrel_setup::CLOUDFLARE_TUNNEL_TOKEN) {
            Tunnel::Token(t)
        } else {
            let api = match given_value(&o.given, CLOUDFLARE_API_TOKEN) {
                Some(t) => t,
                None if !had_tunnel && !platform::has_tunnel_token() => ask_api_token(ask)?,
                None => String::new(),
            };
            if api.is_empty() {
                Tunnel::Keep
            } else {
                Tunnel::Api {
                    token: api,
                    replace_dns: o.replace_dns,
                }
            }
        };
        match tunnel {
            Tunnel::Token(_) => site.tunnel_from_token = true,
            Tunnel::Api { .. } => site.tunnel_from_token = false,
            Tunnel::Keep | Tunnel::No => {}
        }
        (site, tunnel, None, change)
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
            platform::installed_backup_hour().unwrap_or(o.backup_hour)
        },
        replace_dns: o.replace_dns,
        change,
    })
}

/// State carried between steps.
pub struct Ctx<'a> {
    pub out: &'a Out,
    pub pg_port: u16,
    pub pg_major: u32,
    /// The PostgreSQL cluster was there before this run.
    #[cfg(unix)]
    pub cluster_existed: bool,
    pub backup_key: Option<BackupKey>,
}

type Run = Box<dyn FnOnce(&mut Ctx) -> Res<()> + Send>;

pub struct Step {
    pub title: String,
    pub detail: Vec<String>,
    pub run: Run,
}

pub fn step(title: impl Into<String>, detail: Vec<String>, run: Run) -> Step {
    Step {
        title: title.into(),
        detail,
        run,
    }
}

/// Does what Admin → Tunnel's setup does: provision, then store the sealed API token.
pub async fn provision_tunnel(
    vault_file: &std::path::Path,
    database_url: &str,
    origin: &str,
    host: &str,
    api_token: &str,
    replace_dns: bool,
    out: &Out,
) -> Res<String> {
    use crate::tunnel::{Cloudflare, provision};
    let vault_key = std::fs::read_to_string(vault_file)
        .map_err(|e| format!("can't read the vault key: {e}"))?;
    let vault = crate::vault::TokenVault::from_env_str(vault_key.trim())
        .map_err(|e| format!("the vault key: {e}"))?;
    // Sealed first: a vault key that can't seal must not leave a tunnel behind.
    let sealed = crate::tunnel::seal_api_token(&vault, api_token)
        .map_err(|e| format!("can't seal the API token with the vault key: {e}"))?;
    let db = sqlx::PgPool::connect(database_url)
        .await
        .map_err(|e| format!("can't reach the database: {e}"))?;
    let previous = crate::tunnel::load(&db).await.map_err(|e| e.to_string())?;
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
        origin,
        replace_dns,
        previous
            .as_ref()
            .map(|p| (p.account_id.as_str(), p.tunnel_id.as_str())),
    )
    .await
    .map_err(|e| e.to_string())?;
    let mut conn = db.acquire().await.map_err(|e| e.to_string())?;
    crate::tunnel::store_setup(&mut conn, &hostname, &p, &sealed, None)
        .await
        .map_err(|e| format!("can't store the tunnel setup: {e}"))?;
    if let Some(old) = previous.filter(|o| o.hostname != hostname) {
        out.say(format!(
            "    the tunnel moved from {} to {hostname}",
            old.hostname
        ));
        // The new address is set up by now, so a leftover record is only worth a line.
        for p in crate::tunnel::remove_dns(&cf, &old).await {
            out.say(format!(
                "    {} is still in Cloudflare's DNS: {p}",
                old.hostname
            ));
        }
    }
    Ok(p.connector_token.to_string())
}

/// The tunnel made here, pointed at `host` and `origin` with the stored API token when the
/// hostname changed or `rerouted` says the origin did. The connector token, or `None` when
/// there is nothing to move.
pub async fn move_tunnel(
    vault_file: &std::path::Path,
    database_url: &str,
    origin: &str,
    host: &str,
    how: Move,
    out: &Out,
) -> Res<Option<String>> {
    let db = sqlx::PgPool::connect(database_url)
        .await
        .map_err(|e| format!("can't reach the database: {e}"))?;
    let row = crate::tunnel::load(&db).await.map_err(|e| e.to_string())?;
    db.close().await;
    let Some(row) = row.filter(|r| r.hostname != host || how.rerouted) else {
        return Ok(None);
    };
    let vault_key = std::fs::read_to_string(vault_file)
        .map_err(|e| format!("can't read the vault key: {e}"))?;
    let vault = crate::vault::TokenVault::from_env_str(vault_key.trim())
        .map_err(|e| format!("the vault key: {e}"))?;
    let token = row.stored_api_token(&vault).ok_or_else(|| {
        format!(
            "the tunnel serves {}, and there's no stored Cloudflare API token to change it with: run sovrel setup again with --cloudflare-api-token",
            row.hostname
        )
    })?;
    provision_tunnel(
        vault_file,
        database_url,
        origin,
        host,
        &token,
        how.replace_dns,
        out,
    )
    .await
    .map(Some)
}

/// How a tunnel that is there may change.
#[derive(Clone, Copy)]
pub struct Move {
    pub replace_dns: bool,
    pub rerouted: bool,
}

// ---------------------------------------------------------------------------------------------
// Running it
// ---------------------------------------------------------------------------------------------

fn say_by_hand(lines: &[String], title: &str, out: &Out) {
    if !lines.is_empty() {
        out.say(format!("\n{title}"));
        for l in lines {
            out.say(format!("   - {l}"));
        }
    }
}

/// The host's checks for this run, and the ones a changed setting needs.
pub fn check(d: &Decided, dry_run: bool) -> Checked {
    let mut c = platform::check_host(dry_run, d.first, Some(d.site.https), d.site.port);
    if let Some(was) = &d.change.was {
        c.errors.extend(platform::check_change(was, &d.site));
    }
    c.warnings.extend(d.change.warnings.iter().cloned());
    c
}

pub fn print_plan(d: &Decided, out: &Out) {
    out.say(format!(
        "\n{} Sovrel at {} ({}), local port 127.0.0.1:{}:",
        if d.first {
            "Plan: install"
        } else if d.change.lines.is_empty() {
            "Plan: repair"
        } else {
            "Plan: change"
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
    for line in &d.change.lines {
        out.say(format!("   {line}"));
    }
    for (n, s) in platform::steps(d).iter().enumerate() {
        out.say(format!("\n{}. {}", n + 1, s.title));
        for line in &s.detail {
            out.say(format!("   - {line}"));
        }
    }
    say_by_hand(&d.change.by_hand, "Afterwards, by hand:", out);
    out.say("");
}

/// Runs the plan. Stops at the first step that fails; running setup again picks up from there.
pub fn execute(d: Decided, out: &Out) -> Res<Outcome> {
    let mut cx = Ctx {
        out,
        pg_port: 0,
        pg_major: d.site.pg_major,
        #[cfg(unix)]
        cluster_existed: true,
        backup_key: None,
    };
    let site = d.site.clone();
    let first = d.first;
    let by_hand = d.change.by_hand.clone();
    let all = platform::steps(&d);
    let total = all.len();
    let save = |key: Option<&BackupKey>| {
        // Read back: an earlier try that stopped may have made the key that is in use.
        let vault_key = platform::vault_key().filter(|_| first);
        sovrel_setup::save_screen(key, vault_key.as_deref()).replace(
            "also in .env",
            &format!("also in {}", platform::credentials()),
        )
    };
    for (n, s) in all.into_iter().enumerate() {
        out.say(format!("[{}/{total}] {}", n + 1, s.title));
        if let Err(e) = (s.run)(&mut cx) {
            // The backup key's public half is in backup.env by now and the secret half is
            // nowhere else: the next run is a repair and doesn't make a new one.
            if cx.backup_key.is_some() {
                out.say(save(cx.backup_key.as_ref()));
            }
            return Err(format!("{}: {e}", s.title));
        }
    }
    let mut outcome = Outcome {
        by_hand,
        ..Outcome::default()
    };
    // A repair makes a backup key too when the first run stopped just before it.
    if first || cx.backup_key.is_some() {
        outcome.save = Some(save(cx.backup_key.as_ref()));
    }
    let token = platform::setup_token();
    if !token.trim().is_empty() && setup_link_works(cx.pg_port) {
        outcome.setup_link = Some(sovrel_setup::setup_link(&site.public_url, token.trim()));
    }
    let checks = platform::doctor();
    outcome.doctor_ok = !checks.iter().any(|c| c.0 == super::check::Level::Fail);
    outcome.doctor = checks.iter().map(super::check::line).collect();
    Ok(outcome)
}

/// Whether the setup link can still make a superadmin. Shown when that can't be read: the
/// server refuses a used link anyway, and hiding an unused one would lock the operator out.
fn setup_link_works(pg_port: u16) -> bool {
    let closed = || -> Res<bool> {
        let url = super::os::owner_url(pg_port)?;
        tokio::runtime::Runtime::new()
            .map_err(|e| e.to_string())?
            .block_on(async {
                let db = sqlx::PgPool::connect(&url).await?;
                let closed = crate::first_setup::closed(&db).await;
                db.close().await;
                closed
            })
            .map_err(|e| e.to_string())
    };
    !closed().unwrap_or(false)
}

pub fn finish(o: &Outcome, out: &Out) {
    out.say("\nsovrel doctor:");
    for l in &o.doctor {
        out.say(format!("  {l}"));
    }
    if let Some(s) = &o.save {
        out.say(s);
    }
    say_by_hand(&o.by_hand, "Now change these by hand:", out);
    if let Some(link) = &o.setup_link {
        out.say(format!(
            "\nOpen this link and sign in with EVE: that character becomes the superadmin.\n\n  {link}\n\nIt works once. Then sign-in is the usual EVE sign-in."
        ));
    }
}

pub fn main(args: &[String]) -> i32 {
    if args.iter().any(|a| a == "-h" || a == "--help") {
        print!("{}{HELP}", platform::INTRO);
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
        && let Err(e) = platform::guard()
    {
        eprintln!("sovrel setup: {e}");
        return 1;
    }
    if o.units {
        return match platform::write_units() {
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
    let c = check(&d, o.dry_run);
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
}
