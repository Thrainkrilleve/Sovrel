// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! Secrets from files, so they need not sit in the environment, where they show up in
//! `/proc/<pid>/environ`, `docker inspect` and crash reports.
//!
//! For each name in [`SECRETS`], the first of these that is set wins:
//!
//! 1. `$CREDENTIALS_DIRECTORY/<name in kebab case>`: systemd credentials (`LoadCredential=`),
//!    for example `vault-master-keys`. Used by the bare-metal install.
//! 2. `<NAME>_FILE`: a path to a file holding the value, as with Docker and Compose secrets.
//! 3. `<NAME>`: the variable itself, as before.
//!
//! Setting both `<NAME>_FILE` and `<NAME>` is refused, so it's never a guess which one is in
//! use. A trailing line break in a file is dropped. Errors name the file, never its contents.
//! Every other setting is read from the environment only.

use std::path::{Path, PathBuf};

/// The settings that hold a secret, and so may come from a file.
pub const SECRETS: [&str; 7] = [
    "DATABASE_URL",
    "DATABASE_MIGRATE_URL",
    "EVE_CLIENT_SECRET",
    "VAULT_MASTER_KEYS",
    "DISCORD_CLIENT_SECRET",
    "DISCORD_BOT_TOKEN",
    "SOVREL_SETUP_TOKEN",
];

/// No secret is anywhere near this long; a bigger file is a wrong path.
const MAX_BYTES: u64 = 64 * 1024;

/// A setting's value. For the names in [`SECRETS`], also from a credential or `<NAME>_FILE`.
/// `Ok(None)` when it isn't set at all, like `std::env::var` failing.
pub fn var(name: &str) -> Result<Option<String>, String> {
    resolve(name, &|k| std::env::var(k).ok(), &read_file)
}

/// The systemd credential name for a setting: `VAULT_MASTER_KEYS` → `vault-master-keys`.
pub fn credential_name(name: &str) -> String {
    name.to_ascii_lowercase().replace('_', "-")
}

/// `Ok(None)` when the file doesn't exist.
/// Where a missing secret was looked for, for its error message: "" when only the variable was.
pub fn looked_in(name: &str) -> String {
    match std::env::var("CREDENTIALS_DIRECTORY") {
        Ok(dir) if !dir.trim().is_empty() => format!(
            "; looked in {} (empty or missing), then {name}_FILE and {name}",
            PathBuf::from(dir).join(credential_name(name)).display()
        ),
        _ => String::new(),
    }
}

fn read_file(path: &Path) -> Result<Option<String>, String> {
    let meta = match std::fs::metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("can't read {}: {e}", path.display())),
    };
    if !meta.is_file() {
        return Err(format!("{} isn't a file", path.display()));
    }
    if meta.len() > MAX_BYTES {
        return Err(format!(
            "{} is {} bytes, too big for a secret; check the path",
            path.display(),
            meta.len()
        ));
    }
    std::fs::read_to_string(path)
        .map(Some)
        .map_err(|e| format!("can't read {}: {e}", path.display()))
}

type Lookup<'a> = &'a dyn Fn(&str) -> Option<String>;
type Reader<'a> = &'a dyn Fn(&Path) -> Result<Option<String>, String>;

fn resolve(name: &str, env: Lookup, read: Reader) -> Result<Option<String>, String> {
    if !SECRETS.contains(&name) {
        return Ok(env(name));
    }
    let set = |k: &str| env(k).filter(|v| !v.trim().is_empty());

    if let Some(dir) = set("CREDENTIALS_DIRECTORY") {
        let path = PathBuf::from(dir).join(credential_name(name));
        if let Some(text) = read(&path)? {
            return Ok(Some(strip_line_end(text)));
        }
    }

    let file_var = format!("{name}_FILE");
    if let Some(path) = set(&file_var) {
        if set(name).is_some() {
            return Err(format!(
                "both {name} and {file_var} are set; keep one of them"
            ));
        }
        let path = PathBuf::from(path.trim());
        return match read(&path)? {
            Some(text) => Ok(Some(strip_line_end(text))),
            None => Err(format!(
                "{file_var} points at {}, which doesn't exist",
                path.display()
            )),
        };
    }

    Ok(env(name))
}

/// Editors and `echo` add a line break; secrets never end in one.
fn strip_line_end(mut text: String) -> String {
    while text.ends_with('\n') || text.ends_with('\r') {
        text.pop();
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn run(
        env: &[(&str, &str)],
        files: &[(&str, &str)],
        name: &str,
    ) -> Result<Option<String>, String> {
        let env: HashMap<String, String> = env
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        let files: HashMap<PathBuf, String> = files
            .iter()
            .map(|(k, v)| (PathBuf::from(k), v.to_string()))
            .collect();
        resolve(name, &|k| env.get(k).cloned(), &|p| {
            Ok(files.get(p).cloned())
        })
    }

    #[test]
    fn credential_names() {
        assert_eq!(credential_name("VAULT_MASTER_KEYS"), "vault-master-keys");
        assert_eq!(credential_name("EVE_CLIENT_SECRET"), "eve-client-secret");
    }

    #[test]
    fn plain_variable_as_before() {
        assert_eq!(
            run(&[("EVE_CLIENT_SECRET", "s3cret")], &[], "EVE_CLIENT_SECRET"),
            Ok(Some("s3cret".into()))
        );
        assert_eq!(run(&[], &[], "EVE_CLIENT_SECRET"), Ok(None));
        // An empty variable stays empty, so callers keep their own messages for it.
        assert_eq!(
            run(&[("VAULT_MASTER_KEYS", "")], &[], "VAULT_MASTER_KEYS"),
            Ok(Some(String::new()))
        );
    }

    #[test]
    fn file_variable() {
        let env = [("EVE_CLIENT_SECRET_FILE", "/run/secrets/eve")];
        assert_eq!(
            run(
                &env,
                &[("/run/secrets/eve", "from-file\n")],
                "EVE_CLIENT_SECRET"
            ),
            Ok(Some("from-file".into()))
        );
        // CRLF from a Windows editor, too.
        assert_eq!(
            run(
                &env,
                &[("/run/secrets/eve", "from-file\r\n")],
                "EVE_CLIENT_SECRET"
            ),
            Ok(Some("from-file".into()))
        );
        let missing = run(&env, &[], "EVE_CLIENT_SECRET").unwrap_err();
        assert!(missing.contains("/run/secrets/eve"), "{missing}");
        // An empty _FILE is the same as unset.
        assert_eq!(
            run(
                &[("EVE_CLIENT_SECRET_FILE", " "), ("EVE_CLIENT_SECRET", "v")],
                &[],
                "EVE_CLIENT_SECRET"
            ),
            Ok(Some("v".into()))
        );
    }

    #[test]
    fn both_set_is_refused() {
        let err = run(
            &[
                ("EVE_CLIENT_SECRET_FILE", "/run/secrets/eve"),
                ("EVE_CLIENT_SECRET", "s3cret"),
            ],
            &[("/run/secrets/eve", "other")],
            "EVE_CLIENT_SECRET",
        )
        .unwrap_err();
        assert!(err.contains("keep one"), "{err}");
        // The message never carries a value.
        assert!(!err.contains("s3cret") && !err.contains("other"), "{err}");
    }

    #[test]
    fn credentials_directory_first() {
        let env = [
            ("CREDENTIALS_DIRECTORY", "/run/credentials/sovrel.service"),
            ("VAULT_MASTER_KEYS_FILE", "/etc/other"),
            ("VAULT_MASTER_KEYS", "from-env"),
        ];
        let files = [(
            "/run/credentials/sovrel.service/vault-master-keys",
            "from-credential\n",
        )];
        assert_eq!(
            run(&env, &files, "VAULT_MASTER_KEYS"),
            Ok(Some("from-credential".into()))
        );
        // No credential for this one: falls through to the variable.
        assert_eq!(
            run(
                &[
                    ("CREDENTIALS_DIRECTORY", "/run/credentials/sovrel.service"),
                    ("DATABASE_URL", "postgres://x")
                ],
                &files,
                "DATABASE_URL"
            ),
            Ok(Some("postgres://x".into()))
        );
    }

    #[test]
    fn other_settings_ignore_files() {
        let env = [
            ("PUBLIC_URL_FILE", "/etc/url"),
            ("CREDENTIALS_DIRECTORY", "/run/c"),
        ];
        let files = [
            ("/etc/url", "https://x"),
            ("/run/c/public-url", "https://y"),
        ];
        assert_eq!(run(&env, &files, "PUBLIC_URL"), Ok(None));
    }

    #[test]
    fn real_files() {
        let dir = std::env::temp_dir().join(format!("sovrel-secrets-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let ok = dir.join("ok");
        std::fs::write(&ok, "value\n").unwrap();
        assert_eq!(read_file(&ok), Ok(Some("value\n".into())));
        assert_eq!(read_file(&dir.join("missing")), Ok(None));
        assert!(read_file(&dir).unwrap_err().contains("isn't a file"));
        let big = dir.join("big");
        std::fs::write(&big, vec![b'a'; (MAX_BYTES + 1) as usize]).unwrap();
        assert!(read_file(&big).unwrap_err().contains("too big"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
