// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! The everyday tasks: install, start, status, back up now, logs, and the backup key.

use std::process::{Command, Stdio};

use serde::{Deserialize, Serialize};

use crate::docker::{self, Ctx, Res};
use crate::envfile;
use crate::report::Report;

/// What the folder holds, for the menu and the page to decide what to offer.
#[derive(Debug, Serialize)]
pub struct State {
    pub installer_version: Option<String>,
    pub mounted: bool,
    pub installed: bool,
    pub git_checkout: bool,
    pub current_version: Option<String>,
    pub update_available: bool,
    pub docker: Result<(), String>,
    pub backup_key: bool,
}

pub fn state(ctx: &Ctx) -> State {
    let installer_version = ctx.own_version();
    let current_version = ctx.current_version();
    let update_available = match (&installer_version, &current_version) {
        (Some(a), Some(b)) => match (envfile::parse_version(a), envfile::parse_version(b)) {
            (Some(a), Some(b)) => a > b,
            _ => false,
        },
        _ => false,
    };
    let backup_key = ctx
        .read(&ctx.env_file())
        .map(|e| has_backup_key(&e))
        .unwrap_or(false);
    State {
        installer_version,
        mounted: ctx.mounted(),
        installed: ctx.installed(),
        git_checkout: ctx.is_git(),
        current_version,
        update_available,
        docker: docker::docker_ready(),
        backup_key,
    }
}

pub fn has_backup_key(env: &str) -> bool {
    let set = |k: &str| envfile::get(env, k).is_some_and(|v| !v.trim().is_empty());
    set("BACKUP_AGE_RECIPIENT") || set("BACKUP_AGE_RECIPIENT_FILE")
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Service {
    #[serde(rename = "Service", default)]
    pub service: String,
    #[serde(rename = "State", default)]
    pub state: String,
    #[serde(rename = "Health", default)]
    pub health: String,
    #[serde(rename = "Image", default)]
    pub image: String,
    #[serde(rename = "ExitCode", default)]
    pub exit_code: i64,
}

/// Services that run once and exit: the database migrations.
pub const ONE_OFF: [&str; 1] = ["migrate"];

impl Service {
    /// What is wrong with this service, or `None` when it is as it should be: running and not
    /// unhealthy, or a one-off service that finished with exit code 0.
    pub fn problem(&self) -> Option<String> {
        if ONE_OFF.contains(&self.service.as_str()) && self.state == "exited" {
            return (self.exit_code != 0).then(|| {
                format!(
                    "{} failed (exit code {}); docker compose logs {} says why",
                    self.service, self.exit_code, self.service
                )
            });
        }
        if self.health == "unhealthy" {
            return Some(format!("{} is unhealthy", self.service));
        }
        if self.state != "running" {
            return Some(format!(
                "{} is {}",
                self.service,
                if self.state.is_empty() {
                    "not running"
                } else {
                    &self.state
                }
            ));
        }
        None
    }
}

/// `docker compose up -d --wait`, after removing the finished migrate container so the
/// migrations run again. Compose reruns a completed one-off service only when its image
/// changed, and after a restore or a rollback the schema can be behind the image.
pub fn up(ctx: &Ctx, timeout_secs: u32, r: &dyn Report) -> Res<()> {
    // A compose file from before the migrate service has none, which is fine.
    let _ = docker::capture(ctx.compose()?.args(["rm", "--force", "--stop", "migrate"]));
    docker::run(
        ctx.compose()?.args([
            "up",
            "-d",
            "--wait",
            "--wait-timeout",
            &timeout_secs.to_string(),
        ]),
        r,
    )
}

#[derive(Debug, Serialize)]
pub struct Status {
    pub version: Option<String>,
    pub services: Vec<Service>,
    pub public_url: Option<String>,
    pub newest_backup: Option<String>,
    pub warnings: Vec<String>,
}

/// `docker compose ps` as a list. Compose prints one JSON object per line.
pub fn services(ctx: &Ctx) -> Res<Vec<Service>> {
    let out = docker::capture(ctx.compose()?.args(["ps", "--all", "--format", "json"]))?;
    let text = out.trim();
    if text.starts_with('[') {
        return serde_json::from_str(text)
            .map_err(|e| format!("can't read docker compose ps: {e}"));
    }
    text.lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).map_err(|e| format!("can't read docker compose ps: {e}")))
        .collect()
}

pub fn status(ctx: &Ctx) -> Res<Status> {
    if !ctx.installed() {
        return Err("there's no install in this folder yet".into());
    }
    let env = ctx.read(&ctx.env_file())?;
    let mut warnings = Vec::new();
    if !has_backup_key(&env) {
        warnings.push("Backups have no encryption key, so none are written. Choose \"Set up the backup key\".".into());
    }
    if ctx.work.join("docker-compose.override.yml").exists() {
        warnings.push("docker-compose.override.yml is in use. Relative paths in it point inside the installer, not at this folder.".into());
    }
    let services = services(ctx)?;
    for s in &services {
        if let Some(p) = s.problem() {
            warnings.push(format!("{p}."));
        }
    }
    if services.is_empty() {
        warnings.push("Sovrel isn't running. Choose \"Start Sovrel\".".into());
    }
    Ok(Status {
        version: ctx.current_version(),
        services,
        public_url: envfile::get(&env, "PUBLIC_URL"),
        newest_backup: newest_backup(ctx, &env),
        warnings,
    })
}

/// The newest backup file in the backup folder, when that folder is the one in `/work`.
fn newest_backup(ctx: &Ctx, env: &str) -> Option<String> {
    let dir = envfile::get(env, "BACKUP_DIR")
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "./backups".into());
    if envfile::is_absolute_host_path(&dir) {
        return None;
    }
    let dir = ctx.work.join(dir.trim_start_matches("./"));
    std::fs::read_dir(dir)
        .ok()?
        .filter_map(Result::ok)
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with("sovrel-") && (n.ends_with(".dump.age") || n.ends_with(".dump")))
        .max()
}

/// A backup now, with its offsite copy when one is set up.
pub fn backup_now(ctx: &Ctx, r: &dyn Report) -> Res<()> {
    r.step("Taking a backup");
    let env = ctx.read(&ctx.env_file())?;
    if !has_backup_key(&env) {
        return Err("backups have no encryption key yet. Set up the backup key first.".into());
    }
    let running = services(ctx)?
        .iter()
        .any(|s| s.service == "backup" && s.state == "running");
    if running {
        docker::run(
            ctx.compose()?
                .args(["exec", "-T", "backup", "backup.sh", "now"]),
            r,
        )?;
    } else {
        docker::run(
            ctx.compose()?.args([
                "run",
                "--rm",
                "--no-deps",
                "-T",
                "backup",
                "backup.sh",
                "now",
            ]),
            r,
        )?;
    }
    r.ok("Backup written.");
    Ok(())
}

/// A backup now, and the name of the file it wrote: the one backup file that wasn't there
/// before. `None` when that can't be told apart, such as a folder only the backup container
/// sees and that held a file of the same name.
pub fn backup_now_named(ctx: &Ctx, r: &dyn Report) -> Res<Option<String>> {
    let had: Vec<String> = crate::restore::list(ctx)?
        .into_iter()
        .map(|b| b.name)
        .collect();
    backup_now(ctx, r)?;
    Ok(crate::restore::list(ctx)?
        .into_iter()
        .map(|b| b.name)
        .find(|n| !had.contains(n)))
}

/// Sends `message` to the operations Discord webhook (`OPS_DISCORD_WEBHOOK`) when one is set,
/// through the backup container's `curl`. The webhook URL never leaves that container.
pub fn notify(ctx: &Ctx, message: &str, r: &dyn Report) {
    let body = serde_json::json!({ "content": message }).to_string();
    let sent = ctx.compose().and_then(|mut c| {
        docker::capture(c.args([
            "exec",
            "-T",
            "-e",
            &format!("MSG={body}"),
            "backup",
            "sh",
            "-c",
            "[ -z \"$OPS_DISCORD_WEBHOOK\" ] || curl -fsS -m 10 -H 'Content-Type: application/json' -d \"$MSG\" \"$OPS_DISCORD_WEBHOOK\" >/dev/null",
        ]))
    });
    if sent.is_err() {
        r.warn("couldn't send the Discord notice");
    }
}

/// Adds one line to a log file in the install folder, such as `updates.log`.
pub fn append_log(ctx: &Ctx, file: &str, line: &str, r: &dyn Report) {
    let when = docker::capture(Command::new("date").args(["-u", "+%Y-%m-%dT%H:%M:%SZ"]))
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    let path = ctx.work.join(file);
    let mut text = std::fs::read_to_string(&path).unwrap_or_default();
    text.push_str(&format!("{when} {line}\n"));
    if docker::write_file(ctx, &path, &text, false).is_err() {
        r.warn(&format!("couldn't write {file}"));
    }
}

pub fn logs(ctx: &Ctx, tail: u32) -> Res<String> {
    let mut c = ctx.compose()?;
    c.args(["logs", "--no-color", "--tail", &tail.to_string(), "sovrel"]);
    let out = c.stdin(Stdio::null()).output().map_err(|e| e.to_string())?;
    let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&out.stderr));
    Ok(strip_ansi(&text))
}

/// Removes terminal colour codes, which a web page would show as junk.
pub fn strip_ansi(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' && chars.peek() == Some(&'[') {
            chars.next();
            for c in chars.by_ref() {
                if c.is_ascii_alphabetic() {
                    break;
                }
            }
            continue;
        }
        out.push(c);
    }
    out
}

/// Pulls the images and starts every service, then waits until they report healthy.
pub fn start(ctx: &Ctx, r: &dyn Report) -> Res<()> {
    r.step("Checking the settings");
    let checks = crate::doctor::settings(ctx);
    for c in checks
        .checks
        .iter()
        .filter(|c| c.level == crate::doctor::Level::Fail)
    {
        r.error(&c.text);
    }
    if checks.failed() {
        return Err("the settings above need fixing before Sovrel can start".into());
    }
    let env = ctx.read(&ctx.env_file())?;
    let project = ctx.project_name(&env);
    let port = envfile::get(&env, "SOVREL_PORT")
        .and_then(|p| p.trim().parse::<u16>().ok())
        .unwrap_or(8080);
    if let Some(other) = port_taken_by(port, Some(&project))? {
        return Err(format!(
            "port {port} is already used by {other}. Set SOVREL_PORT in this folder's .env \
             to a free port, then start again."
        ));
    }
    r.step("Downloading the images");
    docker::run(
        ctx.compose()?
            .args(["pull", "--quiet", "--policy", "missing"]),
        r,
    )?;
    r.step("Starting Sovrel");
    up(ctx, 300, r)?;
    r.ok("Sovrel is running and healthy.");
    Ok(())
}

/// The host ports containers on this Docker publish, with the container that holds each.
/// Ports held by programs outside Docker can't be seen from in here.
fn published_ports() -> Res<Vec<(u16, String, String)>> {
    let out = docker::capture(Command::new("docker").args([
        "ps",
        "--format",
        "{{.Names}}|{{.Label \"com.docker.compose.project\"}}|{{.Ports}}",
    ]))?;
    Ok(parse_published(&out))
}

fn parse_published(out: &str) -> Vec<(u16, String, String)> {
    let mut v = Vec::new();
    for line in out.lines() {
        let mut parts = line.splitn(3, '|');
        let (Some(name), Some(project), Some(ports)) = (parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        // "127.0.0.1:8090->8080/tcp, [::]:9000->9000/tcp, 5432/tcp"
        for p in ports.split(',') {
            let Some((host, _)) = p.trim().split_once("->") else {
                continue;
            };
            if let Some(port) = host.rsplit(':').next().and_then(|n| n.parse().ok()) {
                v.push((port, name.to_string(), project.to_string()));
            }
        }
    }
    v
}

/// The container (and its install) that already publishes `port`, other than `own` project's.
pub fn port_taken_by(port: u16, own: Option<&str>) -> Res<Option<String>> {
    Ok(published_ports()?
        .into_iter()
        .find(|(p, _, project)| *p == port && Some(project.as_str()) != own)
        .map(|(_, name, project)| {
            if project.is_empty() {
                format!("the container {name}")
            } else {
                format!("the container {name} of the install \"{project}\"")
            }
        }))
}

/// `http://localhost:8080/x` with its port set to `port`; any other address stays as it is.
fn local_url_on_port(url: &str, port: &str) -> String {
    for host in ["http://localhost", "http://127.0.0.1"] {
        if let Some(rest) = url.strip_prefix(host)
            && (rest.is_empty() || rest.starts_with(':') || rest.starts_with('/'))
        {
            let path = rest.trim_start_matches(|c: char| c == ':' || c.is_ascii_digit());
            return format!("{host}:{port}{path}");
        }
    }
    url.to_string()
}

/// The first port from 8091 up that no container publishes, for a test install.
pub fn free_port() -> Res<u16> {
    let used: Vec<u16> = published_ports()?.into_iter().map(|(p, _, _)| p).collect();
    (8091..9000)
        .find(|p| !used.contains(p))
        .ok_or_else(|| "no free port between 8091 and 8999".into())
}

/// Where the containers of an install named `sovrel` (the default project) come from, when
/// there are any on this Docker. A new install without a test install name would share them.
pub fn default_project_taken() -> Res<Option<String>> {
    let ids = docker::capture(Command::new("docker").args([
        "ps",
        "-aq",
        "--filter",
        "label=com.docker.compose.project=sovrel",
    ]))?;
    let Some(id) = ids.split_whitespace().next() else {
        return Ok(None);
    };
    let dir = docker::capture(Command::new("docker").args([
        "inspect",
        "--format",
        "{{index .Config.Labels \"com.docker.compose.project.working_dir\"}}",
        id,
    ]))?;
    Ok(Some(dir.trim().to_string()))
}

/// The answers a new install needs. The shell installer reads them from its environment.
#[derive(Debug, Default, Deserialize)]
pub struct InstallAnswers {
    pub eve_client_id: String,
    pub eve_client_secret: String,
    pub public_url: String,
    /// tunnel, caddy, proxy or none.
    pub https: String,
    #[serde(default)]
    pub tunnel_token: String,
    /// A separate test install next to another one: its own containers, data and port.
    #[serde(default)]
    pub install_name: String,
    #[serde(default)]
    pub install_port: String,
}

/// What a new install hands back, to be shown once and then forgotten.
#[derive(Debug, Default, Serialize)]
pub struct Secrets {
    pub backup_key: String,
    pub vault_key: String,
    pub setup_link: String,
}

/// Writes a new install with the shell installer, without a terminal, and returns the secrets
/// it printed. Lines holding a secret never reach the report.
pub fn install(ctx: &Ctx, a: &InstallAnswers, r: &dyn Report) -> Res<Secrets> {
    if ctx.installed() {
        return Err("this folder already has an install".into());
    }
    if a.install_name.trim().is_empty()
        && let Some(place) = default_project_taken()?
    {
        return Err(format!(
            "another Sovrel install already runs on this Docker as \"sovrel\" (from {place}). \
             Give this one a test install name under \"Test install next to another one\", \
             so it can't take over that install."
        ));
    }
    let mut port = a.install_port.trim().to_string();
    if !a.install_name.trim().is_empty() {
        if port.is_empty() {
            port = free_port()?.to_string();
        } else {
            let n: u16 = port
                .parse()
                .map_err(|_| format!("the test install's port \"{port}\" isn't a number"))?;
            if let Some(other) = port_taken_by(n, None)? {
                return Err(format!(
                    "port {n} is already used by {other}. Pick another port for the test \
                     install, or leave it empty to have one picked."
                ));
            }
        }
    }
    // A test install on this computer is reached on its own port, so a localhost address
    // follows it; otherwise EVE would send pilots back to the other install after sign-in.
    let mut public_url = a.public_url.trim().to_string();
    if !a.install_name.trim().is_empty() {
        public_url = local_url_on_port(&public_url, &port);
    }
    r.step("Writing docker-compose.yml and .env");
    let mut c = Command::new("sh");
    c.arg(ctx.script()).arg("init");
    for (k, v) in [
        ("EVE_CLIENT_ID", &a.eve_client_id),
        ("EVE_CLIENT_SECRET", &a.eve_client_secret),
        ("PUBLIC_URL", &public_url),
        ("HTTPS", &a.https),
        ("CLOUDFLARE_TUNNEL_TOKEN", &a.tunnel_token),
        ("INSTALL_NAME", &a.install_name),
        ("INSTALL_PORT", &port),
    ] {
        if !v.trim().is_empty() {
            c.env(k, v.trim());
        }
    }
    let out = c
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("installer: {e}"))?;
    let text = String::from_utf8_lossy(&out.stdout);
    let mut s = Secrets::default();
    // The installer's own text is written for a terminal ("Next: docker compose up -d"), so
    // the page shows it only when something went wrong.
    let mut lines = Vec::new();
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with("AGE-SECRET-KEY-") {
            s.backup_key = t.to_string();
            continue;
        }
        if t.starts_with("1:") && t.len() == 66 {
            s.vault_key = t.to_string();
            continue;
        }
        if t.contains("/sso/setup?token=") {
            s.setup_link = t.to_string();
            continue;
        }
        if !t.is_empty() && !t.starts_with('=') {
            lines.push(line);
        }
    }
    if !out.status.success() {
        for line in lines {
            r.output(line);
        }
    }
    for line in String::from_utf8_lossy(&out.stderr).lines() {
        r.output(line);
    }
    if !out.status.success() {
        return Err("the installer stopped; its last message says why".into());
    }
    if s.backup_key.is_empty() || s.vault_key.is_empty() {
        return Err("the installer didn't hand back the keys".into());
    }
    r.ok("Wrote docker-compose.yml, .env and backups/.");
    Ok(s)
}

/// Makes a backup key pair for an install that has none, and returns the secret half.
pub fn make_backup_key(ctx: &Ctx, r: &dyn Report) -> Res<String> {
    r.step("Making a backup key pair");
    let env_path = ctx.env_file();
    let env = ctx.read(&env_path)?;
    if has_backup_key(&env) {
        return Err(
            "this install already has a backup key. To replace it, see Backups in the docs.".into(),
        );
    }
    // Without -o, age-keygen prints the key file: a "# public key:" line and the secret key.
    let out = docker::capture(&mut Command::new("age-keygen"))?;
    let secret = out
        .lines()
        .find(|l| l.starts_with("AGE-SECRET-KEY-PQ-"))
        .ok_or("age-keygen made no post-quantum key")?
        .to_string();
    let recipient = out
        .lines()
        .find_map(|l| l.strip_prefix("# public key: "))
        .unwrap_or_default()
        .trim()
        .to_string();
    if !recipient.starts_with("age1pq1") {
        return Err("age-keygen did not make a post-quantum recipient".into());
    }
    docker::write_file(
        ctx,
        &env_path,
        &envfile::set(&env, "BACKUP_AGE_RECIPIENT", &recipient),
        true,
    )?;
    r.ok("BACKUP_AGE_RECIPIENT is set in .env.");
    if ctx.installed()
        && services(ctx)
            .map(|s| s.iter().any(|s| s.service == "backup"))
            .unwrap_or(false)
    {
        r.step("Restarting the backup service with the key");
        docker::run(ctx.compose()?.args(["up", "-d", "--wait", "backup"]), r)?;
    }
    Ok(secret)
}

#[cfg(test)]
mod ports {
    use super::*;

    #[test]
    fn reads_published_ports() {
        let out = "sovrel-sovrel-1|sovrel|127.0.0.1:8090->8080/tcp\n\
                   page|||0.0.0.0:9009->9000/tcp, [::]:9009->9000/tcp\n\
                   db|sovrel|5432/tcp\n";
        let v = parse_published(out);
        assert_eq!(v[0], (8090, "sovrel-sovrel-1".into(), "sovrel".into()));
        assert_eq!(v[1].0, 9009);
        assert_eq!(v.len(), 3);
    }

    #[test]
    fn local_address_follows_port() {
        assert_eq!(
            local_url_on_port("http://localhost:8080", "8093"),
            "http://localhost:8093"
        );
        assert_eq!(
            local_url_on_port("http://localhost", "8093"),
            "http://localhost:8093"
        );
        assert_eq!(
            local_url_on_port("http://127.0.0.1:8080/", "8093"),
            "http://127.0.0.1:8093/"
        );
        assert_eq!(
            local_url_on_port("https://example.org", "8093"),
            "https://example.org"
        );
        assert_eq!(
            local_url_on_port("http://localhostx.org", "8093"),
            "http://localhostx.org"
        );
    }
}

#[cfg(test)]
mod service_health {
    use super::*;

    fn svc(name: &str, state: &str, health: &str, code: i64) -> Service {
        Service {
            service: name.into(),
            state: state.into(),
            health: health.into(),
            image: String::new(),
            exit_code: code,
        }
    }

    #[test]
    fn migrate_that_finished_is_fine() {
        assert_eq!(svc("migrate", "exited", "", 0).problem(), None);
        let failed = svc("migrate", "exited", "", 1).problem().unwrap();
        assert!(failed.contains("exit code 1"), "{failed}");
        // While it runs, it counts like any other service.
        assert_eq!(svc("migrate", "running", "", 0).problem(), None);
    }

    #[test]
    fn long_running_services_must_run() {
        assert_eq!(svc("sovrel", "running", "healthy", 0).problem(), None);
        assert_eq!(svc("sovrel", "running", "", 0).problem(), None);
        assert!(svc("sovrel", "exited", "", 0).problem().is_some());
        assert!(svc("backup", "running", "unhealthy", 0).problem().is_some());
        assert_eq!(
            svc("sovrel", "", "", 0).problem().as_deref(),
            Some("sovrel is not running")
        );
    }

    #[test]
    fn reads_compose_ps_json() {
        let line = r#"{"Service":"migrate","State":"exited","Health":"","Image":"x","ExitCode":0}"#;
        let s: Service = serde_json::from_str(line).unwrap();
        assert_eq!(s.exit_code, 0);
        assert_eq!(s.problem(), None);
    }
}
