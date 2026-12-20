// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! The backup settings, read from the environment. An empty variable counts as unset, as
//! `${NAME:-}` did in the shell script this replaces.

use std::path::{Path, PathBuf};

/// Looks up one environment variable; empty counts as unset.
pub type Env<'a> = &'a dyn Fn(&str) -> Option<String>;

/// The process environment.
pub fn process_env(key: &str) -> Option<String> {
    std::env::var(key).ok().filter(|v| !v.is_empty())
}

/// The newest daily backups are never pruned, locally or remotely.
pub const MIN_KEEP: usize = 3;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    /// Where the backups are (`/backups` in the image).
    pub dir: PathBuf,
    /// Where the lock and the health mark go (`/tmp` in the image).
    pub state: PathBuf,
    /// The hour (UTC) of the daily backup.
    pub hour: u32,
    /// Local daily backups older than this are deleted (the newest three stay).
    pub keep_days: u32,
}

impl Settings {
    pub fn from_env(env: Env) -> Result<Self, String> {
        let hour = env("BACKUP_HOUR").unwrap_or_else(|| "3".into());
        let keep = env("BACKUP_KEEP_DAYS").unwrap_or_else(|| "14".into());
        if !digits(&hour) {
            return Err("BACKUP_HOUR must be 0-23".into());
        }
        if !digits(&keep) {
            return Err("BACKUP_KEEP_DAYS must be a number of days".into());
        }
        let (hour, keep_days) = (hour.parse::<u64>(), keep.parse::<u64>());
        match (hour, keep_days) {
            (Ok(h), Ok(k)) if h <= 23 && (1..=100_000).contains(&k) => Ok(Self {
                dir: PathBuf::from(env("SOVREL_BACKUP_DIR").unwrap_or_else(|| "/backups".into())),
                state: PathBuf::from(env("SOVREL_BACKUP_STATE").unwrap_or_else(|| "/tmp".into())),
                hour: h as u32,
                keep_days: k as u32,
            }),
            _ => Err("BACKUP_HOUR must be 0-23 and BACKUP_KEEP_DAYS at least 1".into()),
        }
    }

    pub fn health_file(&self) -> PathBuf {
        self.state.join("sovrel-backup.health")
    }
    pub fn lock_dir(&self) -> PathBuf {
        self.state.join("sovrel-backup.lock")
    }
}

fn digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

/// Whether a backup is encrypted, written in plain (development only), or refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mode {
    /// To this age recipient (`age1…`).
    Encrypt(String),
    /// `BACKUP_ALLOW_PLAINTEXT=1`.
    Plain,
    /// No usable key. The reason never holds the value that was given.
    Refuse(String),
}

impl Mode {
    pub fn name(&self) -> &'static str {
        match self {
            Mode::Encrypt(_) => "encrypt",
            Mode::Plain => "plain",
            Mode::Refuse(_) => "refuse",
        }
    }
}

const NO_DUMP: &str = "No plaintext dump was written.";

fn is_recipient(s: &str) -> bool {
    s.strip_prefix("age1").is_some_and(|r| {
        !r.is_empty()
            && r.bytes()
                .all(|b| b.is_ascii_digit() || b.is_ascii_lowercase())
    })
}

/// Reads `BACKUP_AGE_RECIPIENT_FILE`, then `BACKUP_AGE_RECIPIENT`, then the plaintext opt-out.
/// A secret key in the recipient's place is refused and never repeated.
pub fn mode(env: Env, read: &dyn Fn(&Path) -> Option<String>) -> Mode {
    if let Some(file) = env("BACKUP_AGE_RECIPIENT_FILE") {
        let Some(text) = read(Path::new(&file)) else {
            return Mode::Refuse(format!(
                "BACKUP_AGE_RECIPIENT_FILE is set but the file cannot be read. {NO_DUMP}"
            ));
        };
        if text.contains("AGE-SECRET-KEY-") {
            return Mode::Refuse(format!(
                "BACKUP_AGE_RECIPIENT_FILE contains a secret key. Put only the public recipient (age1...) in it. The file was not logged. {NO_DUMP}"
            ));
        }
        let found = text.lines().find(|l| is_recipient(l)).or_else(|| {
            text.lines()
                .filter_map(|l| l.strip_prefix("# public key: "))
                .find(|r| is_recipient(r))
        });
        return match found {
            Some(r) => Mode::Encrypt(r.to_string()),
            None => Mode::Refuse(format!(
                "BACKUP_AGE_RECIPIENT_FILE has no age public recipient (a line age1...). The file was not logged. {NO_DUMP}"
            )),
        };
    }
    if let Some(r) = env("BACKUP_AGE_RECIPIENT") {
        if r.contains("AGE-SECRET-KEY-") || r.contains(' ') {
            return Mode::Refuse(format!(
                "BACKUP_AGE_RECIPIENT must be the public recipient (age1...), not a secret key. The value was not logged. {NO_DUMP}"
            ));
        }
        return if is_recipient(&r) {
            Mode::Encrypt(r)
        } else {
            Mode::Refuse(format!(
                "BACKUP_AGE_RECIPIENT is not an age public recipient (age1...). The value was not logged. {NO_DUMP}"
            ))
        };
    }
    if env("BACKUP_ALLOW_PLAINTEXT").as_deref() == Some("1") {
        return Mode::Plain;
    }
    Mode::Refuse(format!(
        "backup encryption is not configured. Set BACKUP_AGE_RECIPIENT (or BACKUP_AGE_RECIPIENT_FILE) to an age public recipient. BACKUP_ALLOW_PLAINTEXT=1 is the dev-only opt-out. {NO_DUMP}"
    ))
}

/// The S3-compatible copy.
#[derive(Clone, PartialEq, Eq)]
pub enum Offsite {
    Off,
    /// Set up wrong. A local backup still runs.
    Invalid(String),
    Ready(Box<S3>),
}

impl Offsite {
    pub fn name(&self) -> &'static str {
        match self {
            Offsite::Off => "off",
            Offsite::Invalid(_) => "invalid",
            Offsite::Ready(_) => "ready",
        }
    }
}

impl std::fmt::Debug for Offsite {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Offsite::Off => f.write_str("Off"),
            Offsite::Invalid(r) => f.debug_tuple("Invalid").field(r).finish(),
            Offsite::Ready(s) => f.debug_tuple("Ready").field(s).finish(),
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct S3 {
    pub endpoint: url::Url,
    pub bucket: String,
    /// Empty, or ends in `/`.
    pub prefix: String,
    pub region: String,
    pub access_key: String,
    pub secret: String,
    /// 0 turns the day limit off.
    pub keep_days: u32,
    pub keep_count: Option<usize>,
}

impl std::fmt::Debug for S3 {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("S3")
            .field("endpoint", &self.endpoint.as_str())
            .field("bucket", &self.bucket)
            .field("prefix", &self.prefix)
            .field("region", &self.region)
            .field("keep_days", &self.keep_days)
            .field("keep_count", &self.keep_count)
            .finish_non_exhaustive()
    }
}

/// The `BACKUP_S3_*` settings, checked in the same order and with the same messages as the
/// shell script.
pub fn offsite(env: Env, keep_days: u32) -> Offsite {
    let bad = |s: &str| Offsite::Invalid(s.to_string());
    let ep = env("BACKUP_S3_ENDPOINT");
    let bucket = env("BACKUP_S3_BUCKET");
    let key = env("BACKUP_S3_ACCESS_KEY_ID");
    let secret = env("BACKUP_S3_SECRET_ACCESS_KEY");
    let given = [&ep, &bucket, &key, &secret]
        .iter()
        .filter(|v| v.is_some())
        .count();
    if given == 0 {
        return Offsite::Off;
    }
    let (Some(ep), Some(bucket), Some(key), Some(secret)) = (ep, bucket, key, secret) else {
        return bad(
            "S3 settings are incomplete (endpoint, bucket, access key id and secret are all required)",
        );
    };
    if ep.starts_with("http://") {
        if env("BACKUP_S3_ALLOW_HTTP").as_deref() != Some("1") {
            return bad(
                "BACKUP_S3_ENDPOINT must be https (BACKUP_S3_ALLOW_HTTP=1 is only for a local test)",
            );
        }
    } else if !ep.starts_with("https://") {
        return bad("BACKUP_S3_ENDPOINT must be an https URL");
    }
    if ep
        .split_once("://")
        .is_some_and(|(_, rest)| rest.contains('@'))
    {
        return bad("BACKUP_S3_ENDPOINT must not contain a username or password");
    }
    if ep.contains('?') || ep.contains('#') {
        return bad("BACKUP_S3_ENDPOINT must not contain a query or fragment");
    }
    if !bucket
        .bytes()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.' || b == b'-')
    {
        return bad("BACKUP_S3_BUCKET must be a DNS-style name (letters, digits, dots, hyphens)");
    }
    if !(3..=63).contains(&bucket.len()) {
        return bad("BACKUP_S3_BUCKET must be 3 to 63 characters");
    }
    let edge = |b: Option<u8>| b.is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
    if !edge(bucket.bytes().next()) || !edge(bucket.bytes().last()) {
        return bad("BACKUP_S3_BUCKET must start and end with a letter or digit");
    }
    let mut prefix = env("BACKUP_S3_PREFIX").unwrap_or_default();
    if prefix.starts_with('/') || prefix.contains("..") {
        return bad("BACKUP_S3_PREFIX must not start with / or contain ..");
    }
    if !prefix
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'/' | b'-'))
    {
        return bad("BACKUP_S3_PREFIX may contain only letters, digits, and . _ / -");
    }
    if !prefix.is_empty() && !prefix.ends_with('/') {
        prefix.push('/');
    }
    let region = env("BACKUP_S3_REGION").unwrap_or_else(|| "auto".into());
    if !region
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    {
        return bad("BACKUP_S3_REGION must be letters, digits, or hyphen");
    }
    let mut days = keep_days;
    if let Some(d) = env("BACKUP_S3_KEEP_DAYS") {
        match d.parse::<u32>() {
            Ok(n) if digits(&d) => days = n,
            _ => {
                return bad(
                    "BACKUP_S3_KEEP_DAYS must be a number of days, or 0 to turn the day limit off",
                );
            }
        }
    }
    let mut count = None;
    if let Some(c) = env("BACKUP_S3_KEEP_COUNT") {
        let Some(c) = c.parse::<usize>().ok().filter(|_| digits(&c)) else {
            return bad("BACKUP_S3_KEEP_COUNT must be a number");
        };
        if c < MIN_KEEP {
            return bad("BACKUP_S3_KEEP_COUNT must be at least 3 (the newest three always stay)");
        }
        count = Some(c);
    }
    if key.contains('\n') || secret.contains('\n') {
        return bad("S3 credentials must be a single line. They were not logged.");
    }
    let Ok(endpoint) = url::Url::parse(&ep) else {
        return bad("BACKUP_S3_ENDPOINT must be an https URL");
    };
    if endpoint.host_str().is_none() {
        return bad("BACKUP_S3_ENDPOINT must be an https URL");
    }
    Offsite::Ready(Box::new(S3 {
        endpoint,
        bucket,
        prefix,
        region,
        access_key: key,
        secret,
        keep_days: days,
        keep_count: count,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn env_of(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let m: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        move |k| m.get(k).filter(|v| !v.is_empty()).cloned()
    }

    #[test]
    fn settings() {
        let s = Settings::from_env(&env_of(&[])).unwrap();
        assert_eq!((s.hour, s.keep_days), (3, 14));
        assert_eq!(s.dir, PathBuf::from("/backups"));
        assert!(Settings::from_env(&env_of(&[("BACKUP_HOUR", "24")])).is_err());
        assert!(Settings::from_env(&env_of(&[("BACKUP_HOUR", "x")])).is_err());
        assert!(Settings::from_env(&env_of(&[("BACKUP_KEEP_DAYS", "0")])).is_err());
        assert!(Settings::from_env(&env_of(&[("BACKUP_KEEP_DAYS", "-1")])).is_err());
    }

    #[test]
    fn modes() {
        let none = |_: &Path| None;
        let m = |pairs: &[(&str, &str)]| mode(&env_of(pairs), &none);
        assert!(matches!(m(&[]), Mode::Refuse(r) if r.contains("not configured")));
        assert_eq!(m(&[("BACKUP_ALLOW_PLAINTEXT", "1")]), Mode::Plain);
        assert_eq!(
            m(&[("BACKUP_AGE_RECIPIENT", "age1pq1abc")]),
            Mode::Encrypt("age1pq1abc".into())
        );
        let secret = m(&[("BACKUP_AGE_RECIPIENT", "AGE-SECRET-KEY-PQ-1XYZ")]);
        assert!(
            matches!(&secret, Mode::Refuse(r) if r.contains("not a secret key") && !r.contains("XYZ"))
        );
        assert!(matches!(
            m(&[("BACKUP_AGE_RECIPIENT", "nope")]),
            Mode::Refuse(_)
        ));
        // The file wins over the variable, and a missing file is refused.
        assert!(matches!(
            m(&[("BACKUP_AGE_RECIPIENT_FILE", "/x"), ("BACKUP_AGE_RECIPIENT", "age1pq1abc")]),
            Mode::Refuse(r) if r.contains("cannot be read")
        ));
        let read = |text: &'static str| move |_: &Path| Some(text.to_string());
        let f =
            |text: &'static str| mode(&env_of(&[("BACKUP_AGE_RECIPIENT_FILE", "/k")]), &read(text));
        assert_eq!(f("age1pq1abc\n"), Mode::Encrypt("age1pq1abc".into()));
        assert_eq!(
            f("# created: x\n# public key: age1pq1def\nAGE-SECRET-KEY-PQ-1Z\n"),
            Mode::Refuse(
                "BACKUP_AGE_RECIPIENT_FILE contains a secret key. Put only the public recipient (age1...) in it. The file was not logged. No plaintext dump was written."
                    .into()
            )
        );
        assert_eq!(
            f("# public key: age1pq1def\n"),
            Mode::Encrypt("age1pq1def".into())
        );
        assert!(
            matches!(f("hello\n"), Mode::Refuse(r) if r.contains("has no age public recipient"))
        );
    }

    #[test]
    fn offsite_settings() {
        let full = [
            ("BACKUP_S3_ENDPOINT", "https://acct.r2.example.com"),
            ("BACKUP_S3_BUCKET", "sovrel-backups"),
            ("BACKUP_S3_ACCESS_KEY_ID", "key"),
            ("BACKUP_S3_SECRET_ACCESS_KEY", "secret"),
        ];
        let o = |extra: &[(&str, &str)]| {
            let mut v = full.to_vec();
            v.extend_from_slice(extra);
            offsite(&env_of(&v), 14)
        };
        assert_eq!(offsite(&env_of(&[]), 14), Offsite::Off);
        let Offsite::Ready(s) = o(&[("BACKUP_S3_PREFIX", "daily")]) else {
            panic!()
        };
        assert_eq!(
            (s.prefix.as_str(), s.region.as_str(), s.keep_days),
            ("daily/", "auto", 14)
        );
        assert!(!format!("{s:?}").contains("secret\""));
        let reason = |extra: &[(&str, &str)]| match o(extra) {
            Offsite::Invalid(r) => r,
            other => panic!("{other:?}"),
        };
        assert!(reason(&[("BACKUP_S3_ENDPOINT", "http://s3:9000")]).contains("must be https"));
        assert!(matches!(
            o(&[
                ("BACKUP_S3_ENDPOINT", "http://s3:9000"),
                ("BACKUP_S3_ALLOW_HTTP", "1")
            ]),
            Offsite::Ready(_)
        ));
        assert!(reason(&[("BACKUP_S3_ENDPOINT", "https://u:p@h")]).contains("username"));
        assert!(reason(&[("BACKUP_S3_ENDPOINT", "https://h/?a")]).contains("query"));
        assert!(reason(&[("BACKUP_S3_BUCKET", "Bad")]).contains("DNS-style"));
        assert!(reason(&[("BACKUP_S3_BUCKET", "ab")]).contains("3 to 63"));
        assert!(reason(&[("BACKUP_S3_BUCKET", "-ab")]).contains("start and end"));
        assert!(reason(&[("BACKUP_S3_PREFIX", "../x")]).contains("must not start"));
        assert!(reason(&[("BACKUP_S3_PREFIX", "a b")]).contains("may contain only"));
        assert!(reason(&[("BACKUP_S3_REGION", "a_b")]).contains("REGION"));
        assert!(reason(&[("BACKUP_S3_KEEP_DAYS", "x")]).contains("KEEP_DAYS"));
        assert!(reason(&[("BACKUP_S3_KEEP_DAYS", "+5")]).contains("KEEP_DAYS"));
        assert!(reason(&[("BACKUP_S3_KEEP_COUNT", "+5")]).contains("must be a number"));
        assert!(reason(&[("BACKUP_S3_KEEP_COUNT", "2")]).contains("at least 3"));
        assert!(reason(&[("BACKUP_S3_SECRET_ACCESS_KEY", "a\nb")]).contains("single line"));
        let partial = offsite(&env_of(&full[..2]), 14);
        assert!(matches!(partial, Offsite::Invalid(r) if r.contains("incomplete")));
    }
}
