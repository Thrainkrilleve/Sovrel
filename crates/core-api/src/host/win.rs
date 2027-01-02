// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! `sovrel setup` on Windows (docs/design/bare-metal.md): the steps [`super::flow`] runs. It
//! installs PostgreSQL 18 with EnterpriseDB's installer, gives each database role a password of
//! its own in the credentials folder of the service that uses it, adds Caddy or cloudflared as a
//! service when chosen, writes the settings, migrates the database, starts everything, waits for
//! health and the first backup, and runs the doctor.
//!
//! Everything downloaded is a fixed version, checked against the SHA-256 in this file before it
//! runs. Running setup again repairs the install and makes no secret again.

use std::ffi::OsString;
use std::fs;
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant, SystemTime};

use sha2::{Digest as _, Sha256};
use sovrel_setup::{Generated, Https, envfile};

use super::change::follow;
use super::cmd::{self, Res};
use super::flow::{
    Checked, Ctx, Decided, Move, Out, Step, Tunnel, move_tunnel, provision_tunnel, step,
};
use super::winrender::{self as r, Site};

pub const INTRO: &str = "\
sovrel setup: install Sovrel on this Windows machine as services, or repair an install.

In an administrator PowerShell:
  sovrel setup                      questions in the terminal
  sovrel setup --web                a page in the browser, on 127.0.0.1
  sovrel setup --dry-run ...        check this machine and show the plan; change nothing
";

pub const AS_ADMIN: &str = "run it in an administrator PowerShell: sovrel setup";

/// The password of an existing PostgreSQL's `postgres` user, for a server setup didn't install.
pub const PG_PASSWORD_VAR: &str = "SOVREL_POSTGRES_PASSWORD";
/// A folder with files downloaded beforehand, for a machine without internet access.
const DOWNLOADS_VAR: &str = "SOVREL_DOWNLOADS";

// ---------------------------------------------------------------------------------------------
// Where things are
// ---------------------------------------------------------------------------------------------

pub fn root() -> PathBuf {
    sovrel_winsvc::data_root()
}

pub fn env_path() -> PathBuf {
    root().join(sovrel_winsvc::APP.env_file)
}

pub fn backup_env_path() -> PathBuf {
    root().join(sovrel_winsvc::BACKUP.env_file)
}

/// A credential file: `credentials\<folder>\<name>`.
pub fn cred(folder: &str, name: &str) -> PathBuf {
    root().join("credentials").join(folder).join(name)
}

pub fn database_url_file() -> PathBuf {
    cred("sovrel", "database-url")
}

pub fn pgpass_file() -> PathBuf {
    cred("backup", "pgpass")
}

/// Only there when setup installed PostgreSQL, so it also marks the server as setup's own.
pub fn superuser_file() -> PathBuf {
    cred("postgres", "superuser-password")
}

pub fn tunnel_token_file() -> PathBuf {
    cred("tunnel", r::CRED_TUNNEL)
}

/// The folder the services run Sovrel's programs from: `C:\Program Files\Sovrel\current`.
pub fn programs() -> Res<PathBuf> {
    let exe = std::env::current_exe().map_err(|e| format!("can't find this program: {e}"))?;
    // current_exe may give \\?\C:\...; the service manager wants C:\...
    // Do not canonicalize: that would resolve the `current` junction and pin the services to
    // one versioned release folder.
    let shown = exe.display().to_string();
    let plain = PathBuf::from(shown.strip_prefix(r"\\?\").unwrap_or(&shown));
    let dir = plain.parent().map(Path::to_path_buf).unwrap_or_default();
    Ok(sovrel_winsvc::programs_dir(&dir))
}

/// A program of Windows itself, by its full path.
pub fn system32(exe: &str) -> PathBuf {
    let windows =
        std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from);
    windows.join("System32").join(exe)
}

pub fn read(path: &Path) -> Option<String> {
    fs::read_to_string(path)
        .ok()
        .map(|t| t.trim_start_matches('\u{feff}').trim().to_string())
        .filter(|t| !t.is_empty())
}

/// Writes in place, so a file keeps the permissions it has; a new one gets its folder's.
pub fn write(path: &Path, text: &str) -> Res<()> {
    fs::write(path, text).map_err(|e| format!("can't write {}: {e}", path.display()))
}

// ---------------------------------------------------------------------------------------------
// The install that is there
// ---------------------------------------------------------------------------------------------

/// Setup finished its settings here before: this run is a repair. `sovrel service install` alone
/// writes an empty settings file, which doesn't count.
pub fn installed() -> bool {
    match fs::read_to_string(env_path()) {
        Ok(text) => envfile::get(&text, r::KEY_HTTPS).is_some(),
        // There, but not for this user: reading it back says so.
        Err(e) => e.kind() == std::io::ErrorKind::PermissionDenied,
    }
}

pub fn env_file() -> String {
    env_path().display().to_string()
}

pub fn credentials() -> String {
    root().join("credentials").display().to_string()
}

pub fn vault_key() -> Option<String> {
    read(&cred("sovrel", r::CRED_VAULT))
}

pub fn setup_token() -> String {
    read(&cred("sovrel", r::CRED_SETUP_TOKEN)).unwrap_or_default()
}

pub fn is_admin() -> bool {
    sovrel_winsvc::is_admin()
}

pub fn guard() -> Res<()> {
    super::pgmove::guard()
}

/// `sovrel setup --units`, which an update runs in the release it switched to: the folders,
/// their permissions and the services as this release expects them.
pub fn write_units() -> Res<Vec<String>> {
    sovrel_winsvc::install(&programs()?).map(|_| Vec::new())
}

pub fn doctor() -> Vec<super::check::Check> {
    super::windoctor::checks()
}

pub fn installed_site() -> Res<Site> {
    let text = fs::read_to_string(env_path())
        .map_err(|e| format!("can't read {}: {e} ({AS_ADMIN})", env_file()))?;
    let get = |k: &str| envfile::get(&text, k).unwrap_or_default();
    let public_url = get("PUBLIC_URL");
    let https = Https::parse(&get(r::KEY_HTTPS))
        .map_err(|e| format!("{} in {}: {e}", r::KEY_HTTPS, env_file()))?;
    Ok(Site {
        host: sovrel_setup::url_host(&public_url),
        public_url,
        eve_client_id: get("EVE_CLIENT_ID"),
        https,
        port: get(r::KEY_PORT).parse().unwrap_or(8080),
        pg_port: 0,
        pg_major: get(r::KEY_PG_MAJOR).parse().unwrap_or(r::PG_MAJOR),
        tunnel_from_token: get("TUNNEL_CONNECTOR").eq_ignore_ascii_case("external"),
        site_operator: get(sovrel_setup::SITE_OPERATOR),
        site_contact: get(sovrel_setup::SITE_CONTACT),
    })
}

pub fn installed_backup_hour() -> Option<u8> {
    let text = fs::read_to_string(backup_env_path()).ok()?;
    envfile::get(&text, "BACKUP_HOUR")?
        .parse()
        .ok()
        .filter(|h| *h < 24)
}

/// What `admin`, `mfa-reset` and `superadmin` need: the database as its owner, the vault key and
/// `PUBLIC_URL`. Empty for anyone who can't read the credentials (they aren't an administrator).
pub fn account_env() -> Vec<(&'static str, String)> {
    let given =
        |k: &str| std::env::var_os(k).is_some() || std::env::var_os(format!("{k}_FILE")).is_some();
    if given("DATABASE_URL") {
        return Vec::new();
    }
    let Some((port, password)) = read(&pgpass_file()).and_then(|t| r::parse_pgpass(&t)) else {
        return Vec::new();
    };
    let mut v = vec![(
        "DATABASE_URL",
        r::database_url(r::OWNER_ROLE, &password, port),
    )];
    if !given("VAULT_MASTER_KEYS") {
        let file = cred("sovrel", r::CRED_VAULT);
        v.push(("VAULT_MASTER_KEYS_FILE", file.display().to_string()));
    }
    // So the commands' own hints name `sovrel …`, as the service does.
    v.push(("SOVREL_INSTALL", "windows".to_string()));
    if std::env::var_os("PUBLIC_URL").is_none()
        && let Some(url) = read(&env_path()).and_then(|t| envfile::get(&t, "PUBLIC_URL"))
    {
        v.push(("PUBLIC_URL", url));
    }
    v
}

// ---------------------------------------------------------------------------------------------
// Checks
// ---------------------------------------------------------------------------------------------

/// Something answers on this port, or holds it. A bind alone doesn't tell: Windows lets a
/// program bind 127.0.0.1 while another has the same port on every address.
pub fn port_taken(port: u16) -> bool {
    let local = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    std::net::TcpStream::connect_timeout(&local, Duration::from_millis(300)).is_ok()
        || !cmd::port_free("127.0.0.1", port)
        || !cmd::port_free("0.0.0.0", port)
}

/// The Windows versions Sovrel is installed and tested on (docs: Requirements).
const TESTED: [&str; 2] = ["Windows Server 2022", "Windows Server 2025"];

/// What this Windows is called. Windows 11 still says "Windows 10" in `ProductName`; its build
/// number tells them apart.
fn windows_name(product: &str, build: u32) -> String {
    if build >= 22_000 && product.starts_with("Windows 10") {
        product.replacen("Windows 10", "Windows 11", 1)
    } else {
        product.to_string()
    }
}

/// The name of this Windows: `Ok` on a tested version, `Err` on any other.
pub fn tested_windows() -> Result<String, String> {
    const KEY: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    let value = |name| sovrel_winsvc::registry_value(KEY, name);
    let build = value("CurrentBuildNumber")
        .and_then(|b| b.parse().ok())
        .unwrap_or(0);
    let name = windows_name(
        &value("ProductName").unwrap_or_else(|| "this Windows".into()),
        build,
    );
    if TESTED.iter().any(|t| name.starts_with(t)) {
        Ok(name)
    } else {
        Err(name)
    }
}

pub fn untested(name: &str) -> String {
    format!(
        "Sovrel hasn't been tested on {name}, so it may not work. Tested are {}",
        TESTED.join(" and ")
    )
}

pub fn check_host(dry_run: bool, first: bool, https: Option<Https>, port: u16) -> Checked {
    let mut c = Checked {
        codename: String::new(),
        warnings: Vec::new(),
        errors: Vec::new(),
    };
    if !is_admin() && !dry_run {
        c.errors.push(AS_ADMIN.into());
    }
    if std::env::consts::ARCH != "x86_64" {
        c.errors.push(format!(
            "{} isn't supported on Windows (x64 is)",
            std::env::consts::ARCH
        ));
    }
    if let Err(name) = tested_windows() {
        c.warnings.push(untested(&name));
    }
    let data = root();
    let volume = data.parent().unwrap_or(&data);
    match sovrel_winsvc::free_bytes(volume) {
        Some(b) if b < 3 << 30 => c.errors.push(format!(
            "only {} MiB free on the drive of {}; setup needs at least 3 GiB",
            b >> 20,
            volume.display()
        )),
        Some(b) if b < 8 << 30 => c.warnings.push(format!(
            "{} MiB free on the drive of {}; backups and the database will want more",
            b >> 20,
            volume.display()
        )),
        _ => {}
    }
    match programs() {
        Ok(dir) => {
            for need in ["sovrel-backup.exe", "age.exe", "age-keygen.exe"] {
                if !dir.join(need).is_file() {
                    c.errors.push(format!(
                        "{} is missing: install the release with install.ps1 first",
                        dir.join(need).display()
                    ));
                }
            }
        }
        Err(e) => c.errors.push(e),
    }
    if !first {
        return c;
    }
    if cmd::run(Command::new("docker").args(["ps", "--format", "{{.Image}}"]))
        .is_ok_and(|o| o.lines().any(|l| l.contains("thrainkrilleve/sovrel")))
    {
        c.errors.push(
            "Sovrel already runs in Docker on this machine. Moving it to bare metal (backup, then restore here) isn't built yet; use another machine"
                .into(),
        );
    }
    if Pg::find(r::PG_MAJOR).is_some()
        && !superuser_file().exists()
        && std::env::var_os(PG_PASSWORD_VAR).is_none()
    {
        c.errors.push(format!(
            "PostgreSQL {} is already installed here, and setup doesn't know its postgres password. \
             To let setup add Sovrel's database to it, put the password in the environment variable {PG_PASSWORD_VAR} for this run (it isn't stored)",
            r::PG_MAJOR
        ));
    }
    if port > u16::MAX - 2 {
        c.errors
            .push("--port must be 65533 or lower: the next two ports are used too".into());
        return c;
    }
    let running = sovrel_winsvc::state(sovrel_winsvc::APP.name).is_some_and(|s| s.running);
    let edge = https.and_then(|h| r::edge_port(h, port));
    for p in [Some(port), edge].into_iter().flatten() {
        if !running && port_taken(p) {
            c.errors.push(format!(
                "127.0.0.1:{p} is taken; choose another port with --port"
            ));
        }
    }
    if https == Some(Https::Caddy) {
        c.errors.extend(web_ports_taken());
    }
    c
}

/// Ports 80 and 443 in use by something else, when Caddy isn't installed yet.
fn web_ports_taken() -> Vec<String> {
    if sovrel_winsvc::state(sovrel_winsvc::CADDY.name).is_some() {
        return Vec::new();
    }
    [80, 443]
        .into_iter()
        .filter(|p| port_taken(*p))
        .map(|p| {
            format!("port {p} is taken (by IIS?), and Caddy needs it; stop what uses it, or choose another HTTPS option")
        })
        .collect()
}

/// What a changed setting needs from this machine: free ports for what is new.
pub fn check_change(was: &Site, new: &Site) -> Vec<String> {
    if new.port > u16::MAX - 2 {
        return vec!["--port must be 65533 or lower: the next two ports are used too".into()];
    }
    let ports = |s: &Site| [Some(s.port), r::edge_port(s.https, s.port)];
    let had = ports(was);
    ports(new)
        .into_iter()
        .filter(|p| !had.contains(p))
        .flatten()
        .filter(|p| port_taken(*p))
        .map(|p| format!("127.0.0.1:{p} is taken; choose another port with --port"))
        .collect()
}

/// A connector token is saved here already.
pub fn has_tunnel_token() -> bool {
    tunnel_token_file().exists()
}

/// Removes what an earlier HTTPS choice left running in front of Sovrel.
fn drop_other_edges(https: Https, out: &Out) -> Res<()> {
    if https != Https::Caddy && sovrel_winsvc::remove_external(&sovrel_winsvc::CADDY)? {
        remove_firewall_rules();
        out.say("    Caddy and its firewall rules removed");
    }
    if https != Https::Tunnel && sovrel_winsvc::remove_external(&sovrel_winsvc::TUNNEL)? {
        out.say("    the tunnel's connector removed");
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Downloads
// ---------------------------------------------------------------------------------------------

/// One vendor file: this exact version, and nothing else.
pub struct Download {
    pub name: &'static str,
    pub version: &'static str,
    url: &'static str,
    sha256: &'static str,
}

/// For [`r::PG_MAJOR`], which a new install gets.
const POSTGRESQL: Download = Download {
    name: "PostgreSQL",
    version: "18.7-4",
    url: "https://get.enterprisedb.com/postgresql/postgresql-18.7-4-windows-x64.exe",
    sha256: "876970dc052a2d519510d746ad71f48950257f9311ee7884b85b5002e890b714",
};

/// For [`r::PG_NEWEST`], where `sovrel upgrade postgres` goes.
const POSTGRESQL_NEWEST: Download = Download {
    name: "PostgreSQL",
    version: "19.0-4",
    url: "https://get.enterprisedb.com/postgresql/postgresql-19.0-4-windows-x64.exe",
    sha256: "2295d28cb6821e830dfd9593624e15dc178b3ce81a79fdc1e1daee5956f536ee",
};

/// The installer of one PostgreSQL major.
pub fn postgresql(major: u32) -> Option<&'static Download> {
    match major {
        r::PG_MAJOR => Some(&POSTGRESQL),
        r::PG_NEWEST => Some(&POSTGRESQL_NEWEST),
        _ => None,
    }
}

pub const CADDY: Download = Download {
    name: "Caddy",
    version: "2.11.9",
    url: "https://github.com/caddyserver/caddy/releases/download/v2.11.9/caddy_2.11.9_windows_amd64.zip",
    sha256: "ad93112d335ee687100c4c9f11bced16ca590377976b7fe7883882b9e797e472",
};

pub const CLOUDFLARED: Download = Download {
    name: "cloudflared",
    version: "2026.12.2",
    url: "https://github.com/cloudflare/cloudflared/releases/download/2026.12.2/cloudflared-windows-amd64.exe",
    sha256: "6957105acaf646bd45a85f651057bde93738a7124dc41d6324f8abfe530a7264",
};

impl Download {
    fn file(&self) -> &'static str {
        self.url.rsplit('/').next().unwrap_or(self.name)
    }

    pub fn plan(&self) -> String {
        format!(
            "{} {} from {} (SHA-256 {}…, checked before use)",
            self.name,
            self.version,
            self.url,
            &self.sha256[..12]
        )
    }

    /// The checked file, in the downloads folder only Administrators can write to.
    pub fn fetch(&self, out: &Out) -> Res<PathBuf> {
        let path = root().join("downloads").join(self.file());
        let given = std::env::var_os(DOWNLOADS_VAR).map(|d| PathBuf::from(d).join(self.file()));
        if let Some(from) = given.filter(|p| p.is_file()) {
            out.say(format!("    {} from {}", self.name, from.display()));
            let mut src =
                fs::File::open(&from).map_err(|e| format!("can't read {}: {e}", from.display()))?;
            let mut dst = fs::File::create(&path)
                .map_err(|e| format!("can't write {}: {e}", path.display()))?;
            std::io::copy(&mut src, &mut dst).map_err(|e| format!("{}: {e}", path.display()))?;
        } else {
            out.say(format!("    downloading {} {}", self.name, self.version));
            let rt = tokio::runtime::Runtime::new().map_err(|e| e.to_string())?;
            rt.block_on(download(self.url, &path)).map_err(|e| {
                format!(
                    "couldn't download {}: {e}. Setup can also take it from a folder: put {} there and set {DOWNLOADS_VAR} to it",
                    self.url,
                    self.file()
                )
            })?;
        }
        // Checked on the copy that is used, after the last write to it.
        let got = sha256(&path)?;
        if got != self.sha256 {
            let _ = fs::remove_file(&path);
            return Err(format!(
                "{} has the SHA-256 {got}, not {}. It was deleted and not run",
                self.file(),
                self.sha256
            ));
        }
        Ok(path)
    }

    /// `C:\Program Files\Sovrel\components\<name>-<version>\<exe>`: a folder per version, so a
    /// running program is never overwritten. `unpack` writes the program to the path it gets.
    fn place(
        &self,
        exe: &str,
        out: &Out,
        unpack: impl FnOnce(&Path, &Path) -> Res<()>,
    ) -> Res<PathBuf> {
        let dir = component_dir(self)?;
        let path = dir.join(exe);
        if path.is_file() {
            return Ok(path);
        }
        let file = self.fetch(out)?;
        fs::create_dir_all(&dir).map_err(|e| format!("can't create {}: {e}", dir.display()))?;
        let part = dir.join(format!("{exe}.partial"));
        unpack(&file, &part)?;
        fs::rename(&part, &path).map_err(|e| format!("can't write {}: {e}", path.display()))?;
        let _ = fs::remove_file(&file);
        Ok(path)
    }
}

pub fn component_dir(d: &Download) -> Res<PathBuf> {
    Ok(sovrel_winsvc::release_root(&programs()?)
        .join("components")
        .join(format!("{}-{}", d.name.to_lowercase(), d.version)))
}

fn sha256(path: &Path) -> Res<String> {
    let mut f = fs::File::open(path).map_err(|e| format!("can't read {}: {e}", path.display()))?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f
            .read(&mut buf)
            .map_err(|e| format!("can't read {}: {e}", path.display()))?;
        if n == 0 {
            return Ok(hex::encode(h.finalize()));
        }
        h.update(&buf[..n]);
    }
}

async fn download(url: &str, path: &Path) -> Res<()> {
    let http = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(30))
        // Per read, not in total: PostgreSQL is hundreds of megabytes.
        .read_timeout(Duration::from_secs(60))
        .build()
        .map_err(|e| e.to_string())?;
    let mut answer = http
        .get(url)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|e| e.to_string())?;
    let mut f =
        fs::File::create(path).map_err(|e| format!("can't write {}: {e}", path.display()))?;
    while let Some(chunk) = answer.chunk().await.map_err(|e| e.to_string())? {
        f.write_all(&chunk)
            .map_err(|e| format!("can't write {}: {e}", path.display()))?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// PostgreSQL
// ---------------------------------------------------------------------------------------------

/// A PostgreSQL that EnterpriseDB's installer put here, as it notes it in the registry.
pub struct Pg {
    pub bin: PathBuf,
    pub data: PathBuf,
    pub service: String,
    pub port: u16,
}

impl Pg {
    pub fn find(major: u32) -> Option<Pg> {
        let id = format!("postgresql-x64-{major}");
        let install = format!(r"SOFTWARE\PostgreSQL\Installations\{id}");
        let base = sovrel_winsvc::registry_value(&install, "Base Directory")?;
        let service = sovrel_winsvc::registry_value(&install, "Service ID").unwrap_or(id);
        let port = sovrel_winsvc::registry_value(
            &format!(r"SOFTWARE\PostgreSQL\Services\{service}"),
            "Port",
        )
        .and_then(|p| p.parse().ok())
        .unwrap_or(5432);
        let base = PathBuf::from(base);
        let data = sovrel_winsvc::registry_value(&install, "Data Directory")
            .map_or_else(|| base.join("data"), PathBuf::from);
        let bin = base.join("bin");
        // A leftover registry entry without its programs is not an install.
        bin.join("psql.exe").is_file().then_some(Pg {
            bin,
            data,
            service,
            port,
        })
    }

    /// One of its programs, pointed at this server as `role`. The password goes in the
    /// environment, so it doesn't show in the process list.
    pub fn command(&self, tool: &str, port: u16, role: &str, password: &str) -> Command {
        let mut c = Command::new(self.bin.join(format!("{tool}.exe")));
        connect(&mut c, port, role, password);
        c
    }

    /// Runs SQL through psql, on its standard input.
    pub fn sql(&self, role: &str, password: &str, db: &str, sql: &str) -> Res<String> {
        cmd::run_with_input(
            self.command("psql", self.port, role, password).args([
                "-X",
                "-q",
                "-t",
                "-A",
                "-v",
                "ON_ERROR_STOP=1",
                "-d",
                db,
            ]),
            sql,
        )
    }

    fn signs_in(&self, role: &str, password: &str) -> bool {
        self.sql(role, password, r::DB, "SELECT 1;\n").is_ok()
    }

    /// Both roles sign in with the stored passwords.
    pub fn stored_passwords_work(&self) -> bool {
        match stored_passwords() {
            Some((app, owner)) => {
                self.signs_in(r::APP_ROLE, &app) && self.signs_in(r::OWNER_ROLE, &owner)
            }
            _ => false,
        }
    }
}

/// The app's and the owner's passwords, as setup keeps them.
pub fn stored_passwords() -> Option<(String, String)> {
    let app = read(&database_url_file()).and_then(|u| r::url_password(&u, r::APP_ROLE))?;
    let owner = read(&pgpass_file()).and_then(|t| r::parse_pgpass(&t))?.1;
    Some((app, owner))
}

/// Points one of PostgreSQL's programs at the server on `port`, never asking for a password.
pub fn connect(c: &mut Command, port: u16, role: &str, password: &str) {
    c.args(["-w", "-h", "127.0.0.1", "-p", &port.to_string(), "-U", role])
        .env("PGPASSWORD", password)
        .env("PGCONNECT_TIMEOUT", "15");
    for v in ["PGSERVICE", "PGOPTIONS", "PGSSLMODE", "PGPASSFILE"] {
        c.env_remove(v);
    }
}

fn install_postgresql(cx: &Ctx, major: u32) -> Res<Pg> {
    let d = postgresql(major).ok_or_else(|| {
        format!("PostgreSQL {major} isn't here any more, and this release can't install it")
    })?;
    // Kept from an earlier try, whose data folder may already have it.
    let password = match read(&superuser_file()) {
        Some(p) => p,
        None => {
            let p = Generated::new().postgres_password;
            write(&superuser_file(), &p)?;
            p
        }
    };
    let port = free_pg_port()?;
    let installer = d.fetch(cx.out)?;
    run_installer(&installer, major, port, &password, cx.out)
}

pub fn free_pg_port() -> Res<u16> {
    (5432..5500)
        .find(|p| !port_taken(*p))
        .ok_or_else(|| "no free port from 5432 to 5499 for PostgreSQL".into())
}

/// EnterpriseDB's programs give files to `%USERDOMAIN%\%USERNAME%` and stop when that is no
/// account, as over SSH, where the domain is `WORKGROUP`. This gives them the real one.
pub fn as_this_account(cmd: &mut Command) {
    if let Some((domain, name)) = sovrel_winsvc::account() {
        cmd.env("USERDOMAIN", domain).env("USERNAME", name);
    }
}

/// The log EnterpriseDB's installer wrote since `started`. One that stops early only writes
/// InstallBuilder's own, under another name.
fn installer_log(temp: &Path, started: SystemTime) -> PathBuf {
    let usual = temp.join("install-postgresql.log");
    let written = |p: &Path| {
        fs::metadata(p)
            .and_then(|m| m.modified())
            .is_ok_and(|t| t >= started)
    };
    [
        usual.clone(),
        temp.join("installbuilder_installer.log"),
        temp.join("bitrock_installer.log"),
    ]
    .into_iter()
    .find(|p| written(p))
    .unwrap_or(usual)
}

/// Runs EnterpriseDB's installer: a new server on `port`, or a newer minor version over the one
/// that is there, which keeps its data. Deletes the installer afterwards.
pub fn run_installer(
    installer: &Path,
    major: u32,
    port: u16,
    password: &str,
    out: &Out,
) -> Res<Pg> {
    out.say("    running EnterpriseDB's installer (a few minutes, no window)");
    // In a file, so it isn't in the process list. Only Administrators can read the folder.
    let options = root().join("downloads").join("postgresql-options");
    write(&options, &format!("superpassword={password}\n"))?;
    let mut installer_cmd = Command::new(installer);
    installer_cmd
        .args(["--mode", "unattended", "--unattendedmodeui", "none"])
        .args(["--serverport", &port.to_string()])
        .args(["--enable-components", "server,commandlinetools"])
        .args(["--disable-components", r::pg_disable_components(major)]);
    // PostgreSQL 19 no longer bundles pgAdmin. Unattended mode downloads it only when
    // `--install-pgadmin` is set; keep that off. 18 has no such option.
    if major >= r::PG_NEWEST {
        installer_cmd.args(["--install-pgadmin", "0"]);
    }
    as_this_account(&mut installer_cmd);
    let started = SystemTime::now();
    let ran = cmd::run(installer_cmd.arg("--optionfile").arg(&options));
    let _ = fs::remove_file(&options);
    let _ = fs::remove_file(installer);
    let log = installer_log(&std::env::temp_dir(), started);
    ran.map_err(|e| format!("{e}\n(its log: {})", log.display()))?;
    Pg::find(major).ok_or_else(|| {
        format!(
            "the installer finished, but PostgreSQL {major} isn't registered (its log: {})",
            log.display()
        )
    })
}

fn postgres(cx: &mut Ctx) -> Res<()> {
    let major = cx.pg_major;
    let pg = match Pg::find(major) {
        Some(pg) => pg,
        None => install_postgresql(cx, major)?,
    };
    sovrel_winsvc::start(&pg.service, Duration::from_secs(120))?;
    cx.pg_port = pg.port;

    // The passwords: kept when they are there, only the port is put right.
    let app = match read(&database_url_file()) {
        Some(url) => r::url_password(&url, r::APP_ROLE).ok_or_else(|| {
            format!(
                "{} isn't an address setup wrote; move it away to have a new one made",
                database_url_file().display()
            )
        })?,
        None => Generated::new().postgres_app_password,
    };
    let owner = match read(&pgpass_file()) {
        Some(line) => {
            r::parse_pgpass(&line)
                .ok_or_else(|| {
                    format!(
                        "{} isn't a line setup wrote; move it away to have a new one made",
                        pgpass_file().display()
                    )
                })?
                .1
        }
        None => Generated::new().postgres_password,
    };
    write(
        &database_url_file(),
        &r::database_url(r::APP_ROLE, &app, pg.port),
    )?;
    write(&pgpass_file(), &r::pgpass(&owner, pg.port))?;

    let ours = read(&superuser_file());
    if let Some(password) = &ours {
        // The installer listens on every address. Only this machine needs it.
        let now = pg.sql("postgres", password, "postgres", "SHOW listen_addresses;\n")?;
        if now.trim() != "127.0.0.1" {
            pg.sql(
                "postgres",
                password,
                "postgres",
                "ALTER SYSTEM SET listen_addresses = '127.0.0.1';\n",
            )?;
            sovrel_winsvc::stop(&pg.service, Duration::from_secs(120))?;
            sovrel_winsvc::start(&pg.service, Duration::from_secs(120))?;
        }
        // LocalService may not reach a folder the installer locked down.
        sovrel_winsvc::grant_backup_rx(&pg.bin)?;
    }
    if !pg.stored_passwords_work() {
        let password = ours
            .or_else(|| std::env::var(PG_PASSWORD_VAR).ok())
            .ok_or_else(|| {
                format!(
                    "Sovrel's roles can't sign in to PostgreSQL. Setup can put that right with the postgres password in {PG_PASSWORD_VAR}"
                )
            })?;
        pg.sql(
            "postgres",
            &password,
            "postgres",
            &r::roles_sql(&owner, &app),
        )?;
        if !pg.stored_passwords_work() {
            return Err(
                "Sovrel's roles still can't sign in with their passwords; check pg_hba.conf (127.0.0.1 needs scram-sha-256)"
                    .into(),
            );
        }
    }
    cx.out
        .say(format!("    {} on port {}", pg.service, pg.port));
    Ok(())
}

pub fn owner_url() -> Res<String> {
    let (port, password) = read(&pgpass_file())
        .and_then(|t| r::parse_pgpass(&t))
        .ok_or_else(|| format!("can't read {}", pgpass_file().display()))?;
    Ok(r::database_url(r::OWNER_ROLE, &password, port))
}

// ---------------------------------------------------------------------------------------------
// The other steps
// ---------------------------------------------------------------------------------------------

fn settings(
    cx: &mut Ctx,
    secrets: Option<(Generated, String)>,
    new_eve_secret: Option<String>,
    site: &Site,
    backup_hour: u8,
) -> Res<()> {
    if let Some(v) = &new_eve_secret {
        write(&cred("sovrel", r::CRED_EVE_SECRET), v)?;
    }
    if let Some((g, eve_secret)) = &secrets {
        for (name, value) in [
            (r::CRED_VAULT, g.vault_key.as_str()),
            (r::CRED_EVE_SECRET, eve_secret.as_str()),
            (r::CRED_SETUP_TOKEN, g.setup_token.as_str()),
        ] {
            let path = cred("sovrel", name);
            // An earlier try's vault key stays: the database may hold what it sealed.
            if !path.exists() {
                write(&path, value)?;
            }
        }
    }
    for name in [r::CRED_VAULT, r::CRED_EVE_SECRET, r::CRED_SETUP_TOKEN] {
        let path = cred("sovrel", name);
        if !path.exists() {
            return Err(format!(
                "{} is missing; Sovrel can't start without it",
                path.display()
            ));
        }
    }
    if installed() {
        let old = fs::read_to_string(env_path())
            .map_err(|e| format!("can't read {}: {e}", env_file()))?;
        let (new, ours) = follow(&old, site, r::listen);
        if !ours {
            cx.out
                .say("    LISTEN was set by hand, so it is kept as it is");
        }
        if new != old {
            write(&env_path(), &new)?;
        }
    } else {
        write(&env_path(), &r::sovrel_env(site))?;
    }
    drop_other_edges(site.https, cx.out)?;
    let text = fs::read_to_string(backup_env_path())
        .map_err(|e| format!("can't read {}: {e}", backup_env_path().display()))?;
    let get = |k: &str| envfile::get(&text, k).filter(|v| !v.is_empty());
    if get("BACKUP_AGE_RECIPIENT").is_none() {
        let pg = Pg::find(cx.pg_major).ok_or("PostgreSQL isn't installed")?;
        let keygen = programs()?.join("age-keygen.exe");
        let key = sovrel_setup::backup_key(&keygen.display().to_string())?;
        // Noted first: once the public half is written, the secret half must be shown.
        let recipient = key.recipient.clone();
        cx.backup_key = Some(key);
        write(
            &backup_env_path(),
            &r::backup_env(
                &recipient,
                pg.port,
                &pg.bin.display().to_string(),
                backup_hour,
            ),
        )?;
    } else {
        let mut new = text.clone();
        for (k, v) in [
            ("BACKUP_HOUR", backup_hour.to_string()),
            ("PGPORT", cx.pg_port.to_string()),
        ] {
            if get(k).as_deref() != Some(&v) {
                new = envfile::set(&new, k, &v);
            }
        }
        if new != text {
            write(&backup_env_path(), &new)?;
        }
    }
    Ok(())
}

fn tunnel_step(
    cx: &mut Ctx,
    host: &str,
    origin: &str,
    tunnel: Tunnel,
    movable: Option<Move>,
) -> Res<()> {
    let token_file = tunnel_token_file();
    match tunnel {
        Tunnel::Token(t) => {
            write(&token_file, &t)?;
            cx.out.say(format!(
                "    connector token saved; in the Cloudflare dashboard, route {host} to {origin}"
            ));
        }
        Tunnel::Api { token, replace_dns } => {
            let rt = tokio::runtime::Runtime::new().map_err(|e| e.to_string())?;
            let connector = rt.block_on(provision_tunnel(
                &cred("sovrel", r::CRED_VAULT),
                &owner_url()?,
                origin,
                host,
                &token,
                replace_dns,
                cx.out,
            ))?;
            write(&token_file, &connector)?;
            cx.out.say(format!(
                "    tunnel created; {host} points at it. Admin → Tunnel manages it from now on"
            ));
        }
        Tunnel::Keep | Tunnel::No => {
            if let Some(how) = movable {
                let rt = tokio::runtime::Runtime::new().map_err(|e| e.to_string())?;
                let moved = rt.block_on(move_tunnel(
                    &cred("sovrel", r::CRED_VAULT),
                    &owner_url()?,
                    origin,
                    host,
                    how,
                    cx.out,
                ))?;
                if let Some(t) = moved {
                    write(&token_file, &t)?;
                }
            }
            if !token_file.exists() {
                cx.out.say(
                    "    no connector token yet: run sovrel setup again with --tunnel-token or --cloudflare-api-token",
                );
            }
        }
    }
    register_tunnel(&place_cloudflared(cx.out)?)
}

pub fn place_cloudflared(out: &Out) -> Res<PathBuf> {
    CLOUDFLARED.place("cloudflared.exe", out, |from, to| {
        fs::copy(from, to)
            .map(|_| ())
            .map_err(|e| format!("can't write {}: {e}", to.display()))
    })
}

pub fn register_tunnel(exe: &Path) -> Res<()> {
    let args = tunnel_args(&root(), &tunnel_token_file());
    sovrel_winsvc::install_external(&sovrel_winsvc::TUNNEL, exe, args)
}

fn tunnel_args(root: &Path, token_file: &Path) -> Vec<OsString> {
    let log = root.join("tunnel").join("cloudflared.log");
    vec![
        "tunnel".into(),
        "--no-autoupdate".into(),
        "--metrics".into(),
        r::TUNNEL_METRICS.into(),
        "--logfile".into(),
        log.into(),
        "run".into(),
        "--token-file".into(),
        token_file.into(),
    ]
}

fn caddy_step(cx: &mut Ctx, host: &str, upstream: u16) -> Res<()> {
    let exe = place_caddy(cx.out)?;
    let data = root().join("caddy").join("data").display().to_string();
    write(&caddy_config(), &r::caddyfile(host, upstream, &data))?;
    register_caddy(&exe)
}

fn caddy_config() -> PathBuf {
    root().join("caddy").join("Caddyfile")
}

pub fn place_caddy(out: &Out) -> Res<PathBuf> {
    CADDY.place("caddy.exe", out, |from, to| {
        let bad = |e: &dyn std::fmt::Display| format!("{}: {e}", from.display());
        let f = fs::File::open(from).map_err(|e| bad(&e))?;
        let mut z = zip::ZipArchive::new(f).map_err(|e| bad(&e))?;
        let mut entry = z.by_name("caddy.exe").map_err(|e| bad(&e))?;
        let mut dst =
            fs::File::create(to).map_err(|e| format!("can't write {}: {e}", to.display()))?;
        std::io::copy(&mut entry, &mut dst)
            .map(|_| ())
            .map_err(|e| format!("can't write {}: {e}", to.display()))
    })
}

/// Checks the Caddyfile that is there with this Caddy, and makes it the service's program and
/// the one the firewall lets in.
pub fn register_caddy(exe: &Path) -> Res<()> {
    let config_args = |verb: &str| -> Vec<OsString> {
        vec![
            verb.into(),
            "--adapter".into(),
            "caddyfile".into(),
            "--config".into(),
            caddy_config().into(),
        ]
    };
    cmd::run(Command::new(exe).args(config_args("validate")))?;
    sovrel_winsvc::install_external(&sovrel_winsvc::CADDY, exe, config_args("run"))?;
    remove_firewall_rules();
    for (name, protocol, ports) in FIREWALL {
        cmd::run(
            Command::new(system32("netsh.exe"))
                .args(["advfirewall", "firewall", "add", "rule"])
                .arg(format!("name={name}"))
                .args(["dir=in", "action=allow"])
                .arg(format!("program={}", exe.display()))
                .arg(format!("protocol={protocol}"))
                .arg(format!("localport={ports}")),
        )?;
    }
    Ok(())
}

/// Caddy's rules in Windows Firewall: name, protocol, ports. UDP 443 is HTTP/3.
pub const FIREWALL: [(&str, &str, &str); 2] = [
    ("Sovrel Caddy (TCP)", "TCP", "80,443"),
    ("Sovrel Caddy (UDP)", "UDP", "443"),
];

pub fn firewall_rule_exists(name: &str) -> bool {
    cmd::ok(
        Command::new(system32("netsh.exe"))
            .args(["advfirewall", "firewall", "show", "rule"])
            .arg(format!("name={name}")),
    )
}

/// Takes setup's firewall rules away again; the names of those that were there.
pub fn remove_firewall_rules() -> Vec<&'static str> {
    FIREWALL
        .iter()
        .map(|(name, ..)| *name)
        .filter(|name| {
            cmd::ok(
                Command::new(system32("netsh.exe"))
                    .args(["advfirewall", "firewall", "delete", "rule"])
                    .arg(format!("name={name}")),
            )
        })
        .collect()
}

/// The newest of a log's daily files.
pub fn newest_log(key: &str) -> Option<PathBuf> {
    fs::read_dir(root().join("logs"))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            name.starts_with(&format!("{key}-")) && name.ends_with(".log")
        })
        .map(|e| e.path())
        .max()
}

/// The last lines of a service's newest log file.
pub fn log_tail(key: &str) -> String {
    let Some(path) = newest_log(key) else {
        return format!("(no {key} log in {})", root().join("logs").display());
    };
    let bytes = fs::read(&path).unwrap_or_default();
    let text = String::from_utf8_lossy(&bytes);
    let lines: Vec<&str> = text.lines().collect();
    let last = &lines[lines.len().saturating_sub(30)..];
    format!("{}:\n{}", path.display(), last.join("\n"))
}

/// The newest finished daily backup's time.
pub fn newest_backup() -> Option<SystemTime> {
    fs::read_dir(root().join("backups"))
        .ok()?
        .flatten()
        .filter(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            name.starts_with("sovrel-") && name.ends_with(".dump.age")
        })
        .filter_map(|e| e.metadata().ok()?.modified().ok())
        .max()
}

pub fn restart(name: &str) -> Res<()> {
    sovrel_winsvc::stop(name, Duration::from_secs(60))?;
    sovrel_winsvc::start(name, Duration::from_secs(60))
}

/// Restarts Caddy or cloudflared. One that doesn't stop in time is ended.
pub fn restart_edge(svc: &sovrel_winsvc::External) -> Res<()> {
    stop_edge(svc)?;
    sovrel_winsvc::start(svc.name, Duration::from_secs(60))
}

/// Stops Caddy or cloudflared, or ends it. Returns whether it had to be ended.
pub fn stop_edge(svc: &sovrel_winsvc::External) -> Res<bool> {
    sovrel_winsvc::stop_or_end(svc, Duration::from_secs(20))
}

fn start_step(cx: &mut Ctx, port: u16, https: Https) -> Res<()> {
    let app = sovrel_winsvc::APP;
    let failed = |e: String| format!("{e}\n{}", log_tail(app.key));
    restart(app.name).map_err(failed)?;
    let deadline = Instant::now() + Duration::from_secs(120);
    while !cmd::healthy(port) {
        if Instant::now() > deadline {
            return Err(failed("Sovrel didn't become healthy in two minutes".into()));
        }
        std::thread::sleep(Duration::from_secs(1));
    }
    cx.out.say("    Sovrel is up and healthy");
    if https == Https::Caddy {
        restart_edge(&sovrel_winsvc::CADDY)?;
    }
    if https == Https::Tunnel && tunnel_token_file().exists() {
        restart_edge(&sovrel_winsvc::TUNNEL)?;
    }
    let first = newest_backup().is_none();
    let backup = sovrel_winsvc::BACKUP;
    let failed = |e: String| format!("{e}\n{}", log_tail(backup.key));
    // It takes a backup when it starts and has none from the last day.
    restart(backup.name).map_err(failed)?;
    if first {
        cx.out.say("    taking the first backup");
        let deadline = Instant::now() + Duration::from_secs(300);
        while newest_backup().is_none() {
            if Instant::now() > deadline {
                return Err(failed("no first backup after five minutes".into()));
            }
            std::thread::sleep(Duration::from_secs(1));
        }
        cx.out.say("    first backup written");
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// The plan
// ---------------------------------------------------------------------------------------------

pub fn steps(d: &Decided) -> Vec<Step> {
    let site = d.site.clone();
    let https = site.https;
    let major = site.pg_major;
    let data = root().display().to_string();
    let mut s = Vec::new();

    s.push(step(
        "Folders and services",
        vec![
            format!(
                "{data}: settings, credentials, backups and logs, each readable only by Administrators, SYSTEM and the service that needs it"
            ),
            "the services Sovrel and SovrelBackup, as NT AUTHORITY\\LocalService, starting with Windows"
                .into(),
        ],
        Box::new(|_| sovrel_winsvc::install(&programs()?).map(|_| ())),
    ));

    let found = Pg::find(major);
    let mut detail = match &found {
        Some(pg) => vec![format!(
            "the PostgreSQL {major} that is here ({}, port {})",
            pg.service, pg.port
        )],
        None => vec![
            postgresql(major).unwrap_or(&POSTGRESQL).plan(),
            "installed with EnterpriseDB's own installer, without pgAdmin and Stack Builder; it listens on 127.0.0.1 only".into(),
        ],
    };
    detail.push(format!(
        "roles {} and {}, database {} owned by {}",
        r::OWNER_ROLE,
        r::APP_ROLE,
        r::DB,
        r::OWNER_ROLE
    ));
    detail.push(
        "a random password for each role, in credentials\\ and readable only by the service that uses it; ones already there are kept"
            .into(),
    );
    s.push(step(
        format!("PostgreSQL {major}"),
        detail,
        Box::new(postgres),
    ));

    let detail = if d.first {
        vec![
            format!(
                "credentials\\sovrel\\{{{},{},{}}}: a new vault key, the EVE Secret Key, the setup link's token",
                r::CRED_VAULT,
                r::CRED_EVE_SECRET,
                r::CRED_SETUP_TOKEN
            ),
            "a backup key pair from age-keygen: the public key is written, the secret key is shown once".into(),
            format!(
                "sovrel.env: PUBLIC_URL={}, EVE_CLIENT_ID, LISTEN={}",
                site.public_url,
                r::listen(&site)
            ),
            format!("backup.env: the backup settings, daily at {:02}:00 UTC", d.backup_hour),
        ]
    } else {
        vec![
            format!(
                "sovrel.env: LISTEN and the tunnel's settings follow PUBLIC_URL, {} and {}; the rest is kept",
                r::KEY_HTTPS,
                r::KEY_PORT
            ),
            format!(
                "backup.env and the credentials are kept{}; permissions are put right",
                if d.change.eve_secret.is_some() {
                    ", but for the new EVE Secret Key"
                } else {
                    ""
                }
            ),
            format!("backups daily at {:02}:00 UTC", d.backup_hour),
        ]
    };
    let secrets = d.secrets.clone();
    let new_eve_secret = d.change.eve_secret.clone();
    let hour = d.backup_hour;
    let for_env = site.clone();
    s.push(step(
        "Secrets and settings",
        detail,
        Box::new(move |cx| settings(cx, secrets, new_eve_secret, &for_env, hour)),
    ));

    s.push(step(
        "Database schema",
        vec![format!("sovrel migrate, as {}", r::OWNER_ROLE)],
        Box::new(|cx| {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let out = cmd::run(
                Command::new(exe)
                    .arg("migrate")
                    .env("DATABASE_MIGRATE_URL", owner_url()?)
                    .env_remove("DATABASE_URL"),
            )?;
            cx.out.say(format!("    {}", out.trim()));
            Ok(())
        }),
    ));

    let edge = r::edge_port(https, site.port).unwrap_or(site.port);
    if https == Https::Tunnel {
        let tunnel = d.tunnel.clone();
        let host = site.host.clone();
        // One made on the dashboard can't be moved from here.
        let movable = (!site.tunnel_from_token).then_some(Move {
            replace_dns: d.replace_dns,
            rerouted: d.change.was.as_ref().is_some_and(|w| w.port != site.port),
        });
        let origin = format!("http://127.0.0.1:{edge}");
        let mut detail = match &tunnel {
            Tunnel::Api { replace_dns, .. } => vec![
                format!(
                    "Cloudflare API: the zone holding {host}, a remotely managed tunnel, its route to {origin}, the DNS record{}",
                    if *replace_dns { " (replacing one already there)" } else { "" }
                ),
                "the API token is sealed into the database with the vault key, as Admin → Tunnel does".into(),
            ],
            Tunnel::Token(_) => vec![format!(
                "the connector token from the dashboard; point its public hostname at {origin}"
            )],
            _ => vec![
                "the connector token is kept as it is; with none yet, the connector waits until one is added (sovrel setup --tunnel-token, or --cloudflare-api-token)".into(),
            ],
        };
        detail.push(CLOUDFLARED.plan());
        detail.push(
            "the service SovrelTunnel; only it can read the connector token, and it can read nothing else".into(),
        );
        s.push(step(
            "Cloudflare Tunnel",
            detail,
            Box::new(move |cx| tunnel_step(cx, &host, &origin, tunnel, movable)),
        ));
    }
    if https == Https::Caddy {
        let host = site.host.clone();
        s.push(step(
            "Caddy",
            vec![
                CADDY.plan(),
                format!("the service SovrelCaddy: {host} → 127.0.0.1:{edge}, configured by {data}\\caddy\\Caddyfile"),
                "Windows Firewall: ports 80 and 443 opened for caddy.exe".into(),
                "Caddy gets its certificate for the host on first start: DNS must already point here, and ports 80 and 443 be reachable from the internet".into(),
            ],
            Box::new(move |cx| caddy_step(cx, &host, edge)),
        ));
    }

    s.push(step(
        "Start",
        vec![
            "the services (the connector only with a token)".into(),
            format!("wait for http://127.0.0.1:{}/api/v1/health", site.port),
            "the first backup, if there is none yet".into(),
        ],
        Box::new(move |cx| start_step(cx, site.port, https)),
    ));
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_of_windows() {
        assert_eq!(windows_name("Windows 10 Pro", 26_100), "Windows 11 Pro");
        assert_eq!(windows_name("Windows 10 Pro", 19_045), "Windows 10 Pro");
        let server = "Windows Server 2025 Datacenter";
        assert_eq!(windows_name(server, 26_100), server);
        assert!(untested("Windows 11 Pro").contains("Windows Server 2022 and Windows Server 2025"));
        // Whatever runs the tests has a name.
        let (Ok(name) | Err(name)) = tested_windows();
        assert!(name.contains("Windows"), "{name}");
    }

    fn decided(https: Https) -> Decided {
        Decided {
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
            codename: String::new(),
            tunnel: if https == Https::Tunnel {
                Tunnel::Token("eyJ-connector".into())
            } else {
                Tunnel::No
            },
            secrets: Some((Generated::new(), "eve-secret-value".into())),
            backup_hour: 3,
            replace_dns: false,
            change: Default::default(),
        }
    }

    #[test]
    fn the_plan_follows_the_https_choice_and_shows_no_secret() {
        let titles = |h| {
            steps(&decided(h))
                .into_iter()
                .map(|s| s.title)
                .collect::<Vec<_>>()
        };
        let has = |h, t: &str| titles(h).iter().any(|x| x == t);
        assert!(has(Https::Caddy, "Caddy") && !has(Https::Caddy, "Cloudflare Tunnel"));
        assert!(has(Https::Tunnel, "Cloudflare Tunnel") && !has(Https::Tunnel, "Caddy"));
        assert!(!has(Https::None, "Caddy") && !has(Https::None, "Cloudflare Tunnel"));
        let d = decided(Https::Tunnel);
        let text: String = steps(&d).into_iter().flat_map(|s| s.detail).collect();
        let (g, eve) = d.secrets.unwrap();
        for secret in [
            g.vault_key.as_str(),
            &g.setup_token,
            &g.postgres_password,
            &g.postgres_app_password,
            &eve,
            "eyJ-connector",
        ] {
            assert!(!text.contains(secret));
        }
        assert!(text.contains("http://127.0.0.1:8082"));
    }

    #[test]
    fn downloads_are_pinned() {
        for d in [&POSTGRESQL, &POSTGRESQL_NEWEST, &CADDY, &CLOUDFLARED] {
            assert!(d.url.starts_with("https://"));
            assert!(d.url.contains(d.version), "{}", d.name);
            assert_eq!(d.sha256.len(), 64);
            assert!(
                d.sha256
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            );
        }
        for major in r::PG_MAJOR..=r::PG_NEWEST {
            let d = postgresql(major).unwrap();
            assert!(d.version.starts_with(&format!("{major}.")));
        }
    }

    #[test]
    fn the_installer_gets_the_real_account() {
        let mut c = Command::new("x");
        c.env("USERDOMAIN", "WORKGROUP");
        as_this_account(&mut c);
        let (domain, name) = sovrel_winsvc::account().expect("this process has an account");
        assert!(!domain.is_empty() && !name.is_empty());
        let got = |k: &str| {
            c.get_envs()
                .find(|(n, _)| *n == k)
                .and_then(|(_, v)| v)
                .map(|v| v.to_string_lossy().into_owned())
        };
        assert_eq!(got("USERDOMAIN"), Some(domain));
        assert_eq!(got("USERNAME"), Some(name));
    }

    #[test]
    fn the_installer_log_named_is_the_one_written() {
        let dir = std::env::temp_dir().join(format!("sovrel-log-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let usual = dir.join("install-postgresql.log");
        let early = dir.join("installbuilder_installer.log");
        let before = SystemTime::now() - Duration::from_secs(60);
        assert_eq!(installer_log(&dir, before), usual);
        fs::write(&early, "x").unwrap();
        assert_eq!(installer_log(&dir, before), early);
        fs::write(&usual, "x").unwrap();
        assert_eq!(installer_log(&dir, before), usual);
        // One left by an earlier run isn't this run's.
        let later = SystemTime::now() + Duration::from_secs(60);
        fs::remove_file(&usual).unwrap();
        assert_eq!(installer_log(&dir, later), usual);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_port_in_use_is_taken() {
        // On every address: a bind to 127.0.0.1 alone could still succeed.
        let l = std::net::TcpListener::bind("0.0.0.0:0").unwrap();
        assert!(port_taken(l.local_addr().unwrap().port()));
    }
}
