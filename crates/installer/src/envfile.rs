// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! Reading `.env`, `.env.example` and compose files as text. `get` and `set` come from
//! `sovrel-setup`, which bare-metal setup shares; the shell script's `upgrade`
//! (`docker/installer/sovrel-install.sh`) follows the same rules.

use std::sync::LazyLock;

use regex::Regex;

static SOVREL_TAG: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"/sovrel:(v[0-9][0-9A-Za-z.\-+]*)").expect("valid regex"));
static POSTGRES_MAJOR: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?m)^\s*image:\s*postgres:([0-9]+)").expect("valid regex"));
static KEY_LINE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^([A-Z][A-Z0-9_]*)=(.*)$").expect("valid regex"));

pub use sovrel_setup::envfile::{get, set};

/// The Sovrel release a compose file runs, such as `v0.7.0`.
pub fn sovrel_version(compose: &str) -> Option<String> {
    SOVREL_TAG.captures(compose).map(|c| c[1].to_string())
}

/// The PostgreSQL major version a compose file runs.
pub fn postgres_major(compose: &str) -> Option<u32> {
    POSTGRES_MAJOR
        .captures(compose)
        .and_then(|c| c[1].parse().ok())
}

pub fn parse_version(v: &str) -> Option<semver::Version> {
    semver::Version::parse(v.trim_start_matches('v')).ok()
}

/// A setting in the new `.env.example` that `.env` lacks.
#[derive(Debug, Clone, serde::Serialize)]
pub struct NewSetting {
    pub key: String,
    pub default: String,
    /// The comment lines above it in `.env.example`.
    pub about: String,
    /// Compose requires it (`${KEY:?…}`) and it has no default, so someone must give a value.
    pub required: bool,
}

pub fn new_settings(example: &str, env: &str, new_compose: &str) -> Vec<NewSetting> {
    let mut out = Vec::new();
    let mut about = String::new();
    for line in example.lines() {
        if let Some(comment) = line.strip_prefix('#') {
            about.push_str(comment.trim_start_matches(' '));
            about.push('\n');
            continue;
        }
        if let Some(c) = KEY_LINE.captures(line) {
            let key = c[1].to_string();
            let default = c[2].to_string();
            if get(env, &key).is_none() {
                let required = default.is_empty() && new_compose.contains(&format!("${{{key}:?"));
                out.push(NewSetting {
                    key,
                    default,
                    about: about.trim_end().to_string(),
                    required,
                });
            }
        }
        about.clear();
    }
    out
}

/// True for an absolute path on Linux (`/srv/sovrel`) or Windows (`C:\Sovrel`, `C:/Sovrel`).
pub fn is_absolute_host_path(p: &str) -> bool {
    let b = p.as_bytes();
    p.starts_with('/')
        || (b.len() >= 3
            && b[0].is_ascii_alphabetic()
            && b[1] == b':'
            && (b[2] == b'\\' || b[2] == b'/'))
}

/// Joins a path from `.env` to the install folder on the host, so Compose running inside the
/// installer container still mounts the host's folder. Absolute paths stay as they are.
pub fn host_join(host_dir: &str, path: &str) -> String {
    if is_absolute_host_path(path) {
        return path.to_string();
    }
    let rest = path.trim_start_matches("./").trim_start_matches(".\\");
    let sep = if host_dir.contains('\\') && !host_dir.contains('/') {
        '\\'
    } else {
        '/'
    };
    let base = host_dir.trim_end_matches(['/', '\\']);
    if rest.is_empty() || rest == "." {
        base.to_string()
    } else {
        format!("{base}{sep}{rest}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        let c = "    image: ${SOVREL_IMAGE:-ghcr.io/thrainkrilleve/sovrel:v0.7.0@sha256:ab}\n    image: postgres:18.7-alpine\n";
        assert_eq!(sovrel_version(c).as_deref(), Some("v0.7.0"));
        assert_eq!(postgres_major(c), Some(18));
        assert!(parse_version("v0.7.1").unwrap() > parse_version("v0.7.0").unwrap());
    }

    #[test]
    fn new_settings_found() {
        let example = "# The first.\n# Two lines.\nOLD=1\n\n# New and needed.\nNEED=\n# Has a default.\nSOFT=on\n";
        let env = "OLD=5\n";
        let compose = "x: ${NEED:?set it}\n";
        let s = new_settings(example, env, compose);
        assert_eq!(s.len(), 2);
        assert_eq!(s[0].key, "NEED");
        assert!(s[0].required);
        assert_eq!(s[0].about, "New and needed.");
        assert_eq!(s[1].key, "SOFT");
        assert!(!s[1].required);
        assert_eq!(s[1].default, "on");
    }

    #[test]
    fn host_paths() {
        assert_eq!(host_join("/srv/sovrel", "./backups"), "/srv/sovrel/backups");
        assert_eq!(host_join("/srv/sovrel/", "backups"), "/srv/sovrel/backups");
        assert_eq!(host_join(r"C:\Sovrel", "./backups"), r"C:\Sovrel\backups");
        assert_eq!(host_join(r"C:\Sovrel", "/mnt/nas"), "/mnt/nas");
        assert_eq!(host_join("/srv/sovrel", r"D:\nas"), r"D:\nas");
        assert!(!is_absolute_host_path("backups"));
    }
}
