// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! What a new Sovrel install needs, whichever way it is installed.
//!
//! The installer image's `init` (Docker) and the bare-metal `sovrel setup` ask the same
//! questions, check the answers the same way, and generate the same secrets. They differ in how
//! they ask (a terminal, the browser page, environment variables or flags) and where the files
//! go, so this crate has no prompts, no Docker and no paths:
//!
//! 1. [`collect`] goes through the [`questions`], taking a value that was already given (an
//!    environment variable, a flag, a form field) or asking through an [`Ask`].
//! 2. [`Answers::check`] turns the answers into an [`Install`], or says what is wrong.
//! 3. [`Generated::new`] makes the database passwords, the vault key and the setup token;
//!    [`backup_key`] makes the backup key pair with `age-keygen`.
//! 4. [`env_file`] writes `.env` from the release's `.env.example`.
//! 5. [`save_screen`] and [`setup_link`] are what the operator sees once.

pub mod envfile;
pub mod updates;

use std::process::Command;

/// How pilots reach Sovrel over HTTPS.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Https {
    /// Cloudflare Tunnel.
    Tunnel,
    /// The built-in Caddy, with its own certificate.
    Caddy,
    /// The operator's own reverse proxy.
    Proxy,
    /// No HTTPS: this computer only.
    None,
}

impl Https {
    pub fn parse(s: &str) -> Result<Self, String> {
        match s.trim() {
            "tunnel" => Ok(Self::Tunnel),
            "caddy" => Ok(Self::Caddy),
            "proxy" => Ok(Self::Proxy),
            "none" => Ok(Self::None),
            _ => Err("HTTPS must be tunnel, caddy, proxy or none".into()),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Tunnel => "tunnel",
            Self::Caddy => "caddy",
            Self::Proxy => "proxy",
            Self::None => "none",
        }
    }

    /// `none` for an address on this computer, otherwise `tunnel`.
    pub fn default_for(public_url: &str) -> Self {
        match url_host(public_url).as_str() {
            "localhost" | "127.0.0.1" => Self::None,
            _ => Self::Tunnel,
        }
    }
}

/// One question. `key` is the setting it fills, which is also the environment variable or
/// form field that answers it without asking.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question {
    pub key: &'static str,
    pub prompt: &'static str,
    /// Shown above the question when it is asked: what the answer is and where to get it.
    pub note: Option<String>,
    /// The answer when the question is left empty.
    pub default: Option<String>,
    /// May be left empty: nothing is filled in, and it can be added later.
    pub optional: bool,
    /// Typed but not shown (a secret).
    pub secret: bool,
}

/// Asks one question and returns the answer, or why there is none (no terminal, say).
pub trait Ask {
    fn ask(&mut self, q: &Question) -> Result<String, String>;
}

pub const EVE_CLIENT_ID: &str = "EVE_CLIENT_ID";
pub const EVE_CLIENT_SECRET: &str = "EVE_CLIENT_SECRET";
pub const PUBLIC_URL: &str = "PUBLIC_URL";
pub const HTTPS: &str = "HTTPS";
pub const CLOUDFLARE_TUNNEL_TOKEN: &str = "CLOUDFLARE_TUNNEL_TOKEN";
pub const SITE_OPERATOR: &str = "SITE_OPERATOR";
pub const SITE_CONTACT: &str = "SITE_CONTACT";

/// Where the guide shows how to make the EVE application.
const EVE_APP_GUIDE: &str =
    "https://docs.thrainkrill.space/wiki/Installation/#1-register-an-eve-application";

/// The longest `SITE_OPERATOR` or `SITE_CONTACT`, in characters.
pub const SITE_TEXT_MAX: usize = 160;

/// Checks `SITE_OPERATOR` or `SITE_CONTACT`: one line of plain text for the privacy page. It
/// goes into `.env` and systemd's `EnvironmentFile`, unquoted, so the characters those read
/// specially (`$`, quotes, `\`, `` ` ``, `#`) are refused rather than escaped.
pub fn check_site_text(key: &str, value: &str) -> Result<String, String> {
    let v = value.trim();
    if v.chars().count() > SITE_TEXT_MAX {
        return Err(format!("{key} is longer than {SITE_TEXT_MAX} characters"));
    }
    if let Some(c) = v
        .chars()
        .find(|c| c.is_control() || matches!(c, '$' | '"' | '\'' | '\\' | '`' | '#'))
    {
        return Err(format!(
            "{key} can't hold {}: use plain text, such as \"the directors of Example Alliance\"",
            if c.is_control() {
                "a line break or control character".to_string()
            } else {
                format!("'{c}'")
            }
        ));
    }
    Ok(v.to_string())
}

/// What each HTTPS answer means, shown above the question. `none` is left out where the address
/// is already a public one.
pub fn https_note(with_none: bool) -> String {
    let mut s = String::from(
        "How will pilots reach this server over HTTPS?\n\n\
         \x20 tunnel  Cloudflare Tunnel. No ports to open. Your domain has to be on Cloudflare.\n\
         \x20 caddy   Sovrel runs the Caddy web server for you, which gets a free certificate.\n\
         \x20         Your domain has to point at this server, with ports 80 and 443 open.\n\
         \x20 proxy   You already run a web server or proxy that does HTTPS, such as nginx or\n\
         \x20         Traefik. You point it at Sovrel yourself.\n",
    );
    if with_none {
        s.push_str("  none    No HTTPS. Only for trying Sovrel on this computer.\n");
    }
    s.push_str("\nNot sure? Take tunnel if your domain is on Cloudflare, otherwise caddy.");
    s
}

/// The questions, in order. The address comes first: the EVE application's callback is made
/// from it, and so is the HTTPS default. The tunnel question depends on the HTTPS answer. So
/// the list is built from the answers so far.
pub fn questions(public_url: Option<&str>, https: Option<Https>) -> Vec<Question> {
    let mut q = vec![Question {
        key: PUBLIC_URL,
        prompt: "Address pilots will use (https://auth.example.com, or http://localhost:8080 to try it)",
        note: None,
        default: Some("http://localhost:8080".into()),
        optional: false,
        secret: false,
    }];
    let Some(url) = public_url else { return q };
    q.extend([
        Question {
            key: EVE_CLIENT_ID,
            prompt: "EVE application Client ID",
            note: Some(format!(
                "Sign-in needs an EVE application. Create one at https://developers.eveonline.com/applications\n\
                 with this callback URL, exactly:\n\n  {}/sso/callback\n\n\
                 The scopes to add are in the Installation guide:\n{EVE_APP_GUIDE}",
                trim_url(url)
            )),
            default: None,
            optional: false,
            secret: false,
        },
        Question {
            key: EVE_CLIENT_SECRET,
            prompt: "EVE application Secret Key (not shown as you paste it)",
            note: None,
            default: None,
            optional: false,
            secret: true,
        },
        Question {
            key: HTTPS,
            prompt: "Type tunnel, caddy, proxy or none",
            note: Some(https_note(true)),
            default: Some(Https::default_for(url).as_str().into()),
            optional: false,
            secret: false,
        },
    ]);
    if https == Some(Https::Tunnel) {
        q.push(Question {
            key: CLOUDFLARE_TUNNEL_TOKEN,
            prompt: "Cloudflare Tunnel connector token (eyJ..., or leave empty to add it later)",
            note: None,
            default: None,
            optional: true,
            secret: true,
        });
    }
    q
}

/// The two questions for the privacy page's "Who runs this site", asked after the others.
pub fn site_questions() -> [Question; 2] {
    [
        Question {
            key: SITE_OPERATOR,
            prompt: "Who runs this site, for the privacy page (such as: the directors of Example Alliance; empty to skip)",
            note: None,
            default: None,
            optional: true,
            secret: false,
        },
        Question {
            key: SITE_CONTACT,
            prompt: "How pilots reach them about their data (an EVE character, a Discord server or an email address; empty to skip)",
            note: None,
            default: None,
            optional: true,
            secret: false,
        },
    ]
}

/// The answers as given, before [`Answers::check`].
#[derive(Clone, Default, PartialEq, Eq, serde::Deserialize)]
pub struct Answers {
    pub eve_client_id: String,
    pub eve_client_secret: String,
    pub public_url: String,
    /// tunnel, caddy, proxy or none.
    pub https: String,
    #[serde(default)]
    pub tunnel_token: String,
    /// Who runs this site and how to reach them, for the privacy page. Optional.
    #[serde(default)]
    pub site_operator: String,
    #[serde(default)]
    pub site_contact: String,
    /// A separate test install next to another one: its own name, port and networks.
    #[serde(default)]
    pub install_name: String,
    #[serde(default)]
    pub install_port: String,
}

impl std::fmt::Debug for Answers {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Answers")
            .field("eve_client_id", &self.eve_client_id)
            .field("public_url", &self.public_url)
            .field("https", &self.https)
            .field("install_name", &self.install_name)
            .field("install_port", &self.install_port)
            .finish_non_exhaustive()
    }
}

/// Goes through the questions: a value from `given` (trimmed, not empty) is taken as it is;
/// otherwise `ask` asks. The test-install settings (`INSTALL_NAME`, `INSTALL_PORT`) are never
/// asked here; a front end that offers them asks on its own.
pub fn collect(
    given: impl Fn(&str) -> Option<String>,
    ask: &mut dyn Ask,
) -> Result<Answers, String> {
    let value = |q: &Question, ask: &mut dyn Ask| -> Result<String, String> {
        match given(q.key)
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
        {
            Some(v) => Ok(v),
            None => ask.ask(q),
        }
    };
    let mut a = Answers {
        install_name: given("INSTALL_NAME").unwrap_or_default(),
        install_port: given("INSTALL_PORT").unwrap_or_default(),
        ..Answers::default()
    };
    a.public_url = trim_url(&value(&questions(None, None)[0], ask)?);
    check_url(&a.public_url)?;
    for q in questions(Some(&a.public_url), None).iter().skip(1) {
        let v = value(q, ask)?;
        match q.key {
            EVE_CLIENT_ID => a.eve_client_id = v,
            EVE_CLIENT_SECRET => a.eve_client_secret = v,
            _ => a.https = v,
        }
    }
    let https = Https::parse(&a.https)?;
    if let Some(q) = questions(Some(&a.public_url), Some(https)).get(4) {
        a.tunnel_token = value(q, ask)?;
    }
    Ok(a)
}

/// The privacy page's two questions, after everything else a front end asks (`collect` and
/// its own questions), the same way: a value from `given`, otherwise `ask`.
pub fn collect_site(
    a: &mut Answers,
    given: impl Fn(&str) -> Option<String>,
    ask: &mut dyn Ask,
) -> Result<(), String> {
    for q in site_questions() {
        let v = match given(q.key)
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
        {
            Some(v) => v,
            None => ask.ask(&q)?,
        };
        let v = check_site_text(q.key, &v)?;
        match q.key {
            SITE_OPERATOR => a.site_operator = v,
            _ => a.site_contact = v,
        }
    }
    Ok(())
}

/// A checked, complete set of answers.
#[derive(Clone, PartialEq, Eq)]
pub struct Install {
    pub eve_client_id: String,
    pub eve_client_secret: String,
    /// Without a trailing slash.
    pub public_url: String,
    /// The host part of `public_url`.
    pub host: String,
    pub https: Https,
    pub tunnel_token: String,
    /// Checked by [`check_site_text`]; empty when not given.
    pub site_operator: String,
    pub site_contact: String,
    pub test: Option<TestInstall>,
}

impl std::fmt::Debug for Install {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Install")
            .field("eve_client_id", &self.eve_client_id)
            .field("public_url", &self.public_url)
            .field("https", &self.https)
            .field("test", &self.test)
            .finish_non_exhaustive()
    }
}

/// A test install next to another one on the same computer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TestInstall {
    pub name: String,
    pub port: u16,
    /// The first three octets of its two /24 networks, such as `172.31.156`.
    pub edge_net: String,
    pub internal_net: String,
}

impl Answers {
    pub fn check(&self) -> Result<Install, String> {
        let eve_client_id = self.eve_client_id.trim().to_string();
        let eve_client_secret = self.eve_client_secret.trim().to_string();
        if eve_client_id.is_empty() || eve_client_secret.is_empty() {
            return Err(
                "the EVE application's Client ID and Secret Key are both needed \
                 (developers.eveonline.com)"
                    .into(),
            );
        }
        let public_url = trim_url(&self.public_url);
        check_url(&public_url)?;
        let https = if self.https.trim().is_empty() {
            Https::default_for(&public_url)
        } else {
            Https::parse(&self.https)?
        };
        if https != Https::None && !public_url.starts_with("https://") {
            return Err(format!(
                "with HTTPS={}, PUBLIC_URL must start with https://",
                https.as_str()
            ));
        }
        let name = self.install_name.trim();
        let test = if name.is_empty() {
            None
        } else {
            if name.starts_with('-')
                || !name
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
            {
                return Err("INSTALL_NAME must be lowercase letters, digits and dashes".into());
            }
            if name == "sovrel" {
                return Err("INSTALL_NAME must not be sovrel, the name of a normal install".into());
            }
            let port = match self.install_port.trim() {
                "" => 8090,
                p => p
                    .parse::<u16>()
                    .map_err(|_| "INSTALL_PORT must be a number".to_string())?,
            };
            let (edge_net, internal_net) = test_networks(name);
            Some(TestInstall {
                name: name.to_string(),
                port,
                edge_net,
                internal_net,
            })
        };
        Ok(Install {
            eve_client_id,
            eve_client_secret,
            host: url_host(&public_url),
            public_url,
            https,
            tunnel_token: self.tunnel_token.trim().to_string(),
            site_operator: check_site_text(SITE_OPERATOR, &self.site_operator)?,
            site_contact: check_site_text(SITE_CONTACT, &self.site_contact)?,
            test,
        })
    }
}

pub fn trim_url(url: &str) -> String {
    url.trim().trim_end_matches('/').to_string()
}

fn check_url(url: &str) -> Result<(), String> {
    if url.starts_with("http://") || url.starts_with("https://") {
        Ok(())
    } else {
        Err("PUBLIC_URL must start with http:// or https://".into())
    }
}

/// The host of an `http(s)://` address, without port or path.
pub fn url_host(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    rest.split(['/', ':'])
        .next()
        .unwrap_or_default()
        .to_string()
}

/// Two /24 ranges picked from a test install's name, away from a normal install's
/// 172.31.250-251. The same as the shell installer's `cksum` pick, so a name always gets the
/// same ranges.
pub fn test_networks(name: &str) -> (String, String) {
    let slot = posix_cksum(name.as_bytes()) % 50;
    (
        format!("172.31.{}", 100 + slot * 2),
        format!("172.31.{}", 101 + slot * 2),
    )
}

/// POSIX `cksum`: CRC-32 (polynomial 0x04C11DB7, most significant bit first) over the data and
/// then its length, complemented.
fn posix_cksum(data: &[u8]) -> u32 {
    fn feed(crc: u32, byte: u8) -> u32 {
        let mut c = crc ^ (u32::from(byte) << 24);
        for _ in 0..8 {
            c = if c & 0x8000_0000 != 0 {
                (c << 1) ^ 0x04C1_1DB7
            } else {
                c << 1
            };
        }
        c
    }
    let mut crc = data.iter().fold(0, |c, b| feed(c, *b));
    let mut len = data.len();
    while len > 0 {
        crc = feed(crc, (len & 0xff) as u8);
        len >>= 8;
    }
    !crc
}

/// The secrets every install starts with.
#[derive(Clone, PartialEq, Eq)]
pub struct Generated {
    /// The schema owner's password (`POSTGRES_PASSWORD`).
    pub postgres_password: String,
    /// The app's database password (`POSTGRES_APP_PASSWORD`).
    pub postgres_app_password: String,
    /// `VAULT_MASTER_KEYS`: key id 1 and 32 random bytes in hex.
    pub vault_key: String,
    /// The one-time setup link's token (`SOVREL_SETUP_TOKEN`).
    pub setup_token: String,
}

impl std::fmt::Debug for Generated {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Generated { .. }")
    }
}

impl Default for Generated {
    fn default() -> Self {
        Self::new()
    }
}

impl Generated {
    pub fn new() -> Self {
        let mut key = [0u8; 32];
        rand::fill(&mut key);
        Self {
            postgres_password: random_alnum(32),
            postgres_app_password: random_alnum(32),
            vault_key: format!(
                "1:{}",
                key.iter().map(|b| format!("{b:02x}")).collect::<String>()
            ),
            setup_token: random_alnum(43),
        }
    }
}

/// Letters and digits, evenly: bytes at or above 248 (4 × 62) are dropped, not folded.
fn random_alnum(len: usize) -> String {
    const SET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
    let mut out = String::with_capacity(len);
    let mut buf = [0u8; 64];
    while out.len() < len {
        rand::fill(&mut buf);
        for b in buf {
            if out.len() < len && usize::from(b) < SET.len() * 4 {
                out.push(char::from(SET[usize::from(b) % SET.len()]));
            }
        }
    }
    out
}

/// A backup key pair. Only `recipient` is ever written to a file; `secret` is shown once.
#[derive(Clone, PartialEq, Eq)]
pub struct BackupKey {
    /// `age1pq1…`, for `BACKUP_AGE_RECIPIENT`.
    pub recipient: String,
    /// `AGE-SECRET-KEY-PQ-1…`.
    pub secret: String,
}

impl std::fmt::Debug for BackupKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BackupKey")
            .field("recipient", &self.recipient)
            .finish_non_exhaustive()
    }
}

/// Makes a post-quantum backup key pair with `age-keygen` (the `age` program, which both the
/// installer image and the bare-metal release ship). The key goes to standard output only,
/// never to a file.
pub fn backup_key(age_keygen: &str) -> Result<BackupKey, String> {
    let out = Command::new(age_keygen)
        .output()
        .map_err(|e| format!("can't run {age_keygen}: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "{age_keygen} failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    parse_age_keygen(&String::from_utf8_lossy(&out.stdout))
}

/// `age-keygen`'s output: a `# public key:` comment and the secret key.
pub fn parse_age_keygen(out: &str) -> Result<BackupKey, String> {
    let secret = out
        .lines()
        .map(str::trim)
        .find(|l| l.starts_with("AGE-SECRET-KEY-PQ-"))
        .ok_or("age-keygen made no post-quantum key")?
        .to_string();
    let recipient = out
        .lines()
        .find_map(|l| l.trim().strip_prefix("# public key: "))
        .unwrap_or_default()
        .trim()
        .to_string();
    if !recipient.starts_with("age1pq1") {
        return Err("age-keygen did not make a post-quantum recipient".into());
    }
    Ok(BackupKey { recipient, secret })
}

/// `.env` for a new install: the release's `.env.example` with the answers and secrets set.
pub fn env_file(example: &str, i: &Install, g: &Generated, backup_recipient: &str) -> String {
    use envfile::set;
    let mut env = example.to_string();
    for (k, v) in [
        ("POSTGRES_PASSWORD", g.postgres_password.as_str()),
        ("POSTGRES_APP_PASSWORD", &g.postgres_app_password),
        ("VAULT_MASTER_KEYS", &g.vault_key),
        (EVE_CLIENT_ID, &i.eve_client_id),
        (EVE_CLIENT_SECRET, &i.eve_client_secret),
        (PUBLIC_URL, &i.public_url),
        ("BACKUP_AGE_RECIPIENT", backup_recipient),
        ("SOVREL_SETUP_TOKEN", &g.setup_token),
        (SITE_OPERATOR, &i.site_operator),
        (SITE_CONTACT, &i.site_contact),
    ] {
        env = set(&env, k, v);
    }
    if let Some(t) = &i.test {
        env = set(&env, "COMPOSE_PROJECT_NAME", &t.name);
        env = set(&env, "SOVREL_PORT", &t.port.to_string());
        env = set(&env, "SOVREL_EDGE_NET", &t.edge_net);
        env = set(&env, "SOVREL_INTERNAL_NET", &t.internal_net);
    }
    match i.https {
        Https::Tunnel => {
            env = set(&env, CLOUDFLARE_TUNNEL_TOKEN, &i.tunnel_token);
            env = set(&env, "TRUST_CLOUDFLARE_IPS", "true");
        }
        Https::Caddy => {
            env = set(&env, "COMPOSE_PROFILES", "caddy");
        }
        Https::Proxy | Https::None => {}
    }
    env
}

/// The one-time link that makes the first character to sign in through it superadmin.
pub fn setup_link(public_url: &str, token: &str) -> String {
    format!("{}/sso/setup?token={token}", trim_url(public_url))
}

/// The secrets to save, shown once. Either may be left out.
pub fn save_screen(backup: Option<&BackupKey>, vault_key: Option<&str>) -> String {
    let rule = "=".repeat(80);
    let mut s = format!(
        "\n{rule}\n SAVE THESE NOW, in a password manager, away from this server.\n{rule}\n"
    );
    if let Some(b) = backup {
        s.push_str(
            "\n Backup secret key. Only this decrypts your backups. It is not stored here.\n\n",
        );
        s.push_str(&format!(
            "   # public key: {}\n   {}\n",
            b.recipient, b.secret
        ));
    }
    if let Some(v) = vault_key {
        s.push_str(
            "\n Vault key (VAULT_MASTER_KEYS, also in .env). Without it every pilot signs in again.\n\n",
        );
        s.push_str(&format!("   {v}\n"));
    }
    s.push_str(&format!("\n{rule}\n"));
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answers() -> Answers {
        Answers {
            eve_client_id: " id ".into(),
            eve_client_secret: "secret".into(),
            public_url: "https://auth.example.com/".into(),
            https: "tunnel".into(),
            tunnel_token: "eyJ".into(),
            ..Answers::default()
        }
    }

    #[test]
    fn checks_answers() {
        let i = answers().check().unwrap();
        assert_eq!(i.public_url, "https://auth.example.com");
        assert_eq!(i.host, "auth.example.com");
        assert_eq!(i.eve_client_id, "id");
        assert_eq!(i.https, Https::Tunnel);
        assert!(i.test.is_none());
        assert!(!format!("{i:?} {:?}", answers()).contains("secret\""));
        assert!(!format!("{i:?}").contains("eyJ"));

        let local = Answers {
            public_url: "http://localhost:8080".into(),
            https: String::new(),
            ..answers()
        };
        assert_eq!(local.check().unwrap().https, Https::None);
        assert_eq!(local.check().unwrap().host, "localhost");

        let bad = |a: Answers| a.check().unwrap_err();
        assert!(
            bad(Answers {
                public_url: "auth.example.com".into(),
                ..answers()
            })
            .contains("http://")
        );
        assert!(
            bad(Answers {
                public_url: "http://auth.example.com".into(),
                ..answers()
            })
            .contains("https://")
        );
        assert!(
            bad(Answers {
                https: "cloud".into(),
                ..answers()
            })
            .contains("tunnel, caddy")
        );
        assert!(
            bad(Answers {
                eve_client_secret: " ".into(),
                ..answers()
            })
            .contains("Secret Key")
        );
    }

    #[test]
    fn site_text() {
        assert_eq!(
            check_site_text(SITE_CONTACT, "  Jane Doe (EVE mail), discord.gg/example ").unwrap(),
            "Jane Doe (EVE mail), discord.gg/example"
        );
        assert_eq!(check_site_text(SITE_OPERATOR, "").unwrap(), "");
        assert!(check_site_text(SITE_CONTACT, "ops@example.com").is_ok());
        for bad in ["a\nb", "$HOME", "say \"hi\"", "it's", "a\\b", "`x`", "# no"] {
            assert!(check_site_text(SITE_OPERATOR, bad).is_err(), "{bad}");
        }
        assert!(check_site_text(SITE_OPERATOR, &"x".repeat(SITE_TEXT_MAX)).is_ok());
        assert!(check_site_text(SITE_OPERATOR, &"x".repeat(SITE_TEXT_MAX + 1)).is_err());
        let e = Answers {
            site_contact: "a#b".into(),
            ..answers()
        }
        .check()
        .unwrap_err();
        assert!(e.contains("SITE_CONTACT"));
    }

    #[test]
    fn test_installs() {
        let t = Answers {
            install_name: "test".into(),
            ..answers()
        }
        .check()
        .unwrap()
        .test
        .unwrap();
        assert_eq!(t.port, 8090);
        // The same ranges the shell installer picked with cksum.
        assert_eq!(
            (t.edge_net.as_str(), t.internal_net.as_str()),
            ("172.31.156", "172.31.157")
        );
        assert_eq!(test_networks("demo").0, "172.31.132");
        assert_eq!(test_networks("my-test-2").1, "172.31.197");
        assert_eq!(posix_cksum(b"a"), 1_220_704_766);
        for (name, port) in [
            ("Test", ""),
            ("-x", ""),
            ("a_b", ""),
            ("sovrel", ""),
            ("ok", "80a"),
        ] {
            let a = Answers {
                install_name: name.into(),
                install_port: port.into(),
                ..answers()
            };
            assert!(a.check().is_err(), "{name} {port}");
        }
    }

    #[test]
    fn generated_secrets() {
        let g = Generated::new();
        assert_eq!(g.postgres_password.len(), 32);
        assert!(
            g.postgres_password
                .chars()
                .all(|c| c.is_ascii_alphanumeric())
        );
        assert_ne!(g.postgres_password, g.postgres_app_password);
        assert_eq!(g.setup_token.len(), 43);
        assert!(g.vault_key.starts_with("1:") && g.vault_key.len() == 66);
        assert!(
            g.vault_key[2..]
                .chars()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
        );
        assert_eq!(format!("{g:?}"), "Generated { .. }");
    }

    #[test]
    fn writes_env() {
        let example = "# The owner.\nPOSTGRES_PASSWORD=\nPOSTGRES_APP_PASSWORD=\nVAULT_MASTER_KEYS=\nPUBLIC_URL=http://localhost:8080\nKEEP=1\n";
        let g = Generated::new();
        let caddy = Answers {
            https: "caddy".into(),
            ..answers()
        }
        .check()
        .unwrap();
        let env = env_file(example, &caddy, &g, "age1pq1abc");
        let get = |k| envfile::get(&env, k).unwrap();
        assert_eq!(get("POSTGRES_PASSWORD"), g.postgres_password);
        assert_eq!(get("PUBLIC_URL"), "https://auth.example.com");
        assert_eq!(get("BACKUP_AGE_RECIPIENT"), "age1pq1abc");
        assert_eq!(get("COMPOSE_PROFILES"), "caddy");
        assert_eq!(get("KEEP"), "1");
        assert!(env.starts_with("# The owner.\n"));
        assert_eq!(get("SITE_OPERATOR"), "");
        let named = Answers {
            site_operator: "the directors of Example Alliance".into(),
            site_contact: "ops@example.com".into(),
            ..answers()
        }
        .check()
        .unwrap();
        assert!(envfile::get(&env, "TRUST_CLOUDFLARE_IPS").is_none());
        let named_env = env_file(example, &named, &g, "age1pq1abc");
        assert_eq!(
            envfile::get(&named_env, "SITE_OPERATOR").as_deref(),
            Some("the directors of Example Alliance")
        );
        assert_eq!(
            envfile::get(&named_env, "SITE_CONTACT").as_deref(),
            Some("ops@example.com")
        );

        let tunnel = answers().check().unwrap();
        let env = env_file(example, &tunnel, &g, "age1pq1abc");
        assert_eq!(
            envfile::get(&env, "TRUST_CLOUDFLARE_IPS").as_deref(),
            Some("true")
        );
        assert_eq!(
            envfile::get(&env, "CLOUDFLARE_TUNNEL_TOKEN").as_deref(),
            Some("eyJ")
        );
    }

    #[test]
    fn age_keygen_output() {
        let out =
            "# created: 2026-12-20T00:00:00Z\n# public key: age1pq1xyz\nAGE-SECRET-KEY-PQ-1ABC\n";
        let k = parse_age_keygen(out).unwrap();
        assert_eq!(
            (k.recipient.as_str(), k.secret.as_str()),
            ("age1pq1xyz", "AGE-SECRET-KEY-PQ-1ABC")
        );
        assert!(!format!("{k:?}").contains("AGE-SECRET"));
        assert!(parse_age_keygen("# public key: age1abc\nAGE-SECRET-KEY-1ABC\n").is_err());
        assert!(parse_age_keygen("# public key: age1abc\nAGE-SECRET-KEY-PQ-1ABC\n").is_err());
    }

    #[test]
    fn link_and_screen() {
        assert_eq!(
            setup_link("https://a.example/", "t"),
            "https://a.example/sso/setup?token=t"
        );
        let k = BackupKey {
            recipient: "age1pq1x".into(),
            secret: "AGE-SECRET-KEY-PQ-1Y".into(),
        };
        let s = save_screen(Some(&k), Some("1:ab"));
        assert!(s.contains("\n   AGE-SECRET-KEY-PQ-1Y\n"));
        assert!(s.contains("\n   1:ab\n"));
        assert!(!save_screen(None, Some("1:ab")).contains("Backup secret key"));
    }

    struct Script(Vec<&'static str>, Vec<&'static str>);
    impl Ask for Script {
        fn ask(&mut self, q: &Question) -> Result<String, String> {
            self.1.push(q.key);
            Ok(if self.0.is_empty() {
                String::new()
            } else {
                self.0.remove(0).into()
            })
        }
    }

    #[test]
    fn collects_in_order() {
        let given = |k: &str| (k == EVE_CLIENT_ID).then(|| "from-env".to_string());
        let mut s = Script(
            vec![
                "https://auth.example.com/",
                "sec",
                "tunnel",
                "eyJtok",
                " the directors of Example Alliance ",
                "",
            ],
            vec![],
        );
        let mut a = collect(given, &mut s).unwrap();
        collect_site(&mut a, given, &mut s).unwrap();
        assert_eq!(
            s.1,
            [
                PUBLIC_URL,
                EVE_CLIENT_SECRET,
                HTTPS,
                CLOUDFLARE_TUNNEL_TOKEN,
                SITE_OPERATOR,
                SITE_CONTACT
            ]
        );
        assert_eq!(a.site_operator, "the directors of Example Alliance");
        assert_eq!(a.site_contact, "");
        assert_eq!(a.eve_client_id, "from-env");
        assert_eq!(a.public_url, "https://auth.example.com");
        assert_eq!(a.tunnel_token, "eyJtok");
        // No tunnel: no token question. The HTTPS default follows the address.
        let mut s = Script(vec!["http://localhost:8080", "id", "sec", "none"], vec![]);
        collect(|_| None, &mut s).unwrap();
        assert_eq!(s.1.len(), 4);
        // The EVE application's callback is shown for the address just given.
        let q = questions(Some("https://auth.example.com/"), None);
        assert_eq!(q[1].key, EVE_CLIENT_ID);
        let note = q[1].note.as_deref().unwrap();
        assert!(note.contains("\n  https://auth.example.com/sso/callback\n"));
        // Every HTTPS answer is explained above the question.
        let note = q[3].note.as_deref().unwrap();
        for word in ["tunnel", "caddy", "proxy", "none"] {
            assert!(Https::parse(word).is_ok());
            assert!(note.contains(&format!("\n  {word} ")), "{word}: {note}");
        }
        assert!(!https_note(false).contains("  none "));
        assert!(note.lines().all(|l| l.len() <= 88), "{note}");
        // A refused answer stops with the reason; a given one isn't asked.
        let mut a = Answers::default();
        let mut s = Script(vec!["costs $5"], vec![]);
        assert!(
            collect_site(&mut a, |_| None, &mut s)
                .unwrap_err()
                .contains("'$'")
        );
        let mut s = Script(vec![], vec![]);
        let given = |k: &str| (k == SITE_CONTACT).then(|| "ops@example.com".to_string());
        collect_site(&mut a, given, &mut s).unwrap();
        assert_eq!(s.1, [SITE_OPERATOR]);
        assert_eq!(a.site_contact, "ops@example.com");
        assert_eq!(
            questions(Some("http://127.0.0.1:9"), None)[3]
                .default
                .as_deref(),
            Some("none")
        );
        assert_eq!(
            questions(Some("https://a.example"), None)[3]
                .default
                .as_deref(),
            Some("tunnel")
        );
    }
}
