// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! Releases for `sovrel update`: finding one, checking its signature, and its folder in
//! `/opt/sovrel/releases`.
//!
//! A release is found through its `SHA256SUMS`, which the release workflow signs with a Sigstore
//! bundle (`SHA256SUMS.sigstore.json`). The bundle is checked here, with Sigstore's trusted root
//! built in, before the tarball's hash is compared with the list. The version comes from the
//! signed list, so a newer-looking file name can't sneak in. Nothing is unpacked until the
//! hash matches, and nothing running changes while a release is staged.

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use sha2::{Digest as _, Sha256};

use super::setup::Out;
use super::sys::{self, Res};

/// Where GitHub serves releases: `<this>/latest/download/<file>` and
/// `<this>/download/<tag>/<file>`.
pub const RELEASES: &str = "https://github.com/Thrainkrilleve/Sovrel/releases";
/// A server laid out the same way, in place of GitHub. Tests use it; a test build
/// (`--features test-unsigned`) also accepts an unsigned `SHA256SUMS` from it.
pub const RELEASES_URL: &str = "SOVREL_RELEASES_URL";
pub const RELEASES_DIR: &str = "/opt/sovrel/releases";
pub const CURRENT: &str = "/opt/sovrel/current";
/// In a staged release's folder: the tarball's hash, written once it was checked.
const VERIFIED: &str = ".sovrel-verified";

/// The tarball's architecture name for this machine.
pub fn arch() -> Res<&'static str> {
    match std::env::consts::ARCH {
        "x86_64" => Ok("amd64"),
        "aarch64" => Ok("arm64"),
        other => Err(format!("no Linux release is built for {other}")),
    }
}

/// `v` and a semantic version, with nothing that could leave a folder name.
pub fn valid_version(v: &str) -> bool {
    semver_of(v).is_some()
        && v.len() <= 64
        && v.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-+".contains(&b))
}

pub fn semver_of(v: &str) -> Option<semver::Version> {
    semver::Version::parse(v.strip_prefix('v')?).ok()
}

pub fn dir(version: &str) -> PathBuf {
    Path::new(RELEASES_DIR).join(version)
}

/// The release `/opt/sovrel/current` points at.
pub fn current() -> Option<String> {
    let target = std::fs::read_link(CURRENT).ok()?;
    let name = target.file_name()?.to_str()?.to_string();
    valid_version(&name).then_some(name)
}

/// The releases on disk, oldest version first.
pub fn on_disk() -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(RELEASES_DIR)
        .map(|d| {
            d.flatten()
                .filter_map(|e| e.file_name().to_str().map(str::to_string))
                .filter(|n| valid_version(n) && dir(n).join("sovrel").is_file())
                .collect()
        })
        .unwrap_or_default();
    v.sort_by_key(|n| semver_of(n));
    v
}

/// Points `current` at `version`, in one rename.
pub fn point_current(version: &str) -> Res<()> {
    if !dir(version).join("sovrel").is_file() {
        return Err(format!("{} has no sovrel binary", dir(version).display()));
    }
    let tmp = format!("{CURRENT}.sovrel-new");
    let _ = std::fs::remove_file(&tmp);
    std::os::unix::fs::symlink(format!("releases/{version}"), &tmp)
        .map_err(|e| format!("can't link {tmp}: {e}"))?;
    std::fs::rename(&tmp, CURRENT).map_err(|e| format!("can't switch {CURRENT}: {e}"))
}

/// Deletes releases other than `keep`, and leftovers of interrupted downloads.
pub fn prune(keep: &[&str]) -> Vec<String> {
    let mut gone = Vec::new();
    let Ok(entries) = std::fs::read_dir(RELEASES_DIR) else {
        return gone;
    };
    let current = current();
    for e in entries.flatten() {
        let Some(name) = e.file_name().to_str().map(str::to_string) else {
            continue;
        };
        let leftover = name.starts_with(".staging-") || name.starts_with(".download-");
        let old = valid_version(&name)
            && !keep.contains(&name.as_str())
            && current.as_deref() != Some(name.as_str());
        if (leftover || old)
            && std::fs::remove_dir_all(e.path())
                .or_else(|_| std::fs::remove_file(e.path()))
                .is_ok()
            && old
        {
            gone.push(name);
        }
    }
    gone
}

/// The release's manual step: the lines of `manual-step.txt` that aren't comments.
pub fn manual_step(version: &str) -> Option<String> {
    let text = std::fs::read_to_string(dir(version).join("manual-step.txt")).ok()?;
    let lines: Vec<&str> = text
        .lines()
        .filter(|l| !l.trim().is_empty() && !l.trim_start().starts_with('#'))
        .collect();
    (!lines.is_empty()).then(|| lines.join("\n"))
}

/// The tarball for `arch` in `SHA256SUMS`: its version, file name and hash.
pub fn find_tarball(sums: &str, arch: &str) -> Option<(String, String, String)> {
    let suffix = format!("-linux-{arch}.tar.gz");
    sums.lines().find_map(|l| {
        let mut f = l.split_whitespace();
        let (hash, name) = (f.next()?, f.next()?.trim_start_matches('*'));
        let version = name.strip_prefix("sovrel-")?.strip_suffix(&suffix)?;
        (hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()) && valid_version(version))
            .then(|| {
                (
                    version.to_string(),
                    name.to_string(),
                    hash.to_ascii_lowercase(),
                )
            })
    })
}

/// A release on disk, checked and ready to switch to.
pub struct Staged {
    pub version: String,
    /// How it was checked, for the operator.
    pub checked: String,
}

fn base() -> (String, bool) {
    match std::env::var(RELEASES_URL) {
        Ok(u) if !u.trim().is_empty() => (u.trim().trim_end_matches('/').to_string(), true),
        _ => (RELEASES.to_string(), false),
    }
}

/// Where the files of `want` (or the newest release) are.
fn folder_url(want: Option<&str>) -> (String, bool) {
    let (base, custom) = base();
    match want {
        Some(v) => (format!("{base}/download/{v}"), custom),
        None => (format!("{base}/latest/download"), custom),
    }
}

/// GETs a file; `None` on 404.
async fn get(client: &reqwest::Client, url: &str) -> Res<Option<Vec<u8>>> {
    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("{url}: {e}"))?;
    if resp.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if !resp.status().is_success() {
        return Err(format!("{url}: {}", resp.status()));
    }
    Ok(Some(
        resp.bytes()
            .await
            .map_err(|e| format!("{url}: {e}"))?
            .to_vec(),
    ))
}

fn client() -> Res<reqwest::Client> {
    reqwest::Client::builder()
        .user_agent(concat!("sovrel-update/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(20))
        .timeout(Duration::from_secs(600))
        .build()
        .map_err(|e| e.to_string())
}

/// Checks the bundle over `SHA256SUMS`, and that a tag signature names `version`.
fn check_signature(sums: &[u8], bundle: Option<&[u8]>, version: &str, custom: bool) -> Res<String> {
    let Some(bundle) = bundle else {
        if cfg!(feature = "test-unsigned") && custom {
            return Ok(format!(
                "NOT signature-checked: a test build, reading {RELEASES_URL}"
            ));
        }
        return Err(
            "SHA256SUMS.sigstore.json is missing, so the release can't be checked. Releases before the Linux tarballs have none: update to a newer one."
                .into(),
        );
    };
    let bundle = std::str::from_utf8(bundle).map_err(|_| "the signature bundle isn't text")?;
    let trust = release_verify::Trust::builtin().map_err(|e| e.to_string())?;
    let signed = trust
        .verify(sums, bundle)
        .map_err(|e| format!("SHA256SUMS: {e}"))?;
    if let release_verify::Source::Tag(tag) = &signed.source
        && tag != version
    {
        return Err(format!(
            "SHA256SUMS was signed for {tag} but lists {version}"
        ));
    }
    Ok(format!(
        "signed by Sovrel's release workflow ({})",
        signed.identity
    ))
}

fn hash_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

/// A staged release whose hash is the one `SHA256SUMS` lists.
fn already_staged(version: &str, hash: &str) -> bool {
    std::fs::read_to_string(dir(version).join(VERIFIED)).is_ok_and(|h| h.trim() == hash)
        && dir(version).join("sovrel").is_file()
}

/// A release found through its signed `SHA256SUMS`; nothing downloaded beyond that.
pub struct Found {
    pub version: String,
    /// How it was checked, for the operator.
    pub checked: String,
    url: String,
    file: String,
    hash: String,
}

fn runtime() -> Res<tokio::runtime::Runtime> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())
}

/// Finds `want` (or the newest release) and checks the signature over its `SHA256SUMS`.
pub fn look(want: Option<&str>, out: &Out) -> Res<Found> {
    if let Some(v) = want
        && !valid_version(v)
    {
        return Err(format!("\"{v}\" isn't a release name like v0.7.0"));
    }
    let arch = arch()?;
    let (url, custom) = folder_url(want);
    if custom {
        out.say(format!("    releases from {url} ({RELEASES_URL})"));
    }
    let rt = runtime()?;
    let client = client()?;
    let sums = rt
        .block_on(get(&client, &format!("{url}/SHA256SUMS")))?
        .ok_or_else(|| match want {
            Some(v) => format!("there's no release {v} with Linux files ({url}/SHA256SUMS)"),
            None => format!("the newest release has no Linux files ({url}/SHA256SUMS)"),
        })?;
    let text = String::from_utf8_lossy(&sums).into_owned();
    let (version, file, hash) = find_tarball(&text, arch)
        .ok_or_else(|| format!("SHA256SUMS lists no sovrel-*-linux-{arch}.tar.gz"))?;
    if let Some(v) = want
        && v != version
    {
        return Err(format!("{v}'s SHA256SUMS lists {version}"));
    }
    let bundle = rt.block_on(get(&client, &format!("{url}/SHA256SUMS.sigstore.json")))?;
    let checked = check_signature(&sums, bundle.as_deref(), &version, custom)?;
    Ok(Found {
        version,
        checked,
        url,
        file,
        hash,
    })
}

/// Downloads a found release, checks its hash, and unpacks it into
/// `/opt/sovrel/releases/<version>`, unless it is there already. Nothing running changes.
pub fn stage(f: &Found, out: &Out) -> Res<()> {
    if current().as_deref() == Some(f.version.as_str()) || already_staged(&f.version, &f.hash) {
        return Ok(());
    }
    out.say(format!("    downloading {}", f.file));
    let tarball = runtime()?
        .block_on(get(&client()?, &format!("{}/{}", f.url, f.file)))?
        .ok_or_else(|| format!("{} is missing from the release", f.file))?;
    if hash_hex(&tarball) != f.hash {
        return Err(format!(
            "{} doesn't match SHA256SUMS: the download is damaged or was changed",
            f.file
        ));
    }
    unpack(&f.version, &f.file, &tarball, &f.hash)
}

/// [`look`], then [`stage`].
pub fn fetch(want: Option<&str>, out: &Out) -> Res<Staged> {
    let f = look(want, out)?;
    stage(&f, out)?;
    Ok(Staged {
        version: f.version,
        checked: f.checked,
    })
}

/// Unpacks a checked tarball into `releases/<version>`.
fn unpack(version: &str, file: &str, tarball: &[u8], hash: &str) -> Res<()> {
    std::fs::create_dir_all(RELEASES_DIR).map_err(|e| format!("{RELEASES_DIR}: {e}"))?;
    let download = Path::new(RELEASES_DIR).join(format!(".download-{version}.tar.gz"));
    let staging = Path::new(RELEASES_DIR).join(format!(".staging-{version}"));
    let _ = std::fs::remove_dir_all(&staging);
    std::fs::create_dir_all(&staging).map_err(|e| format!("{}: {e}", staging.display()))?;
    let written = std::fs::File::create(&download)
        .and_then(|mut f| f.write_all(tarball).and_then(|_| f.sync_all()));
    if let Err(e) = written {
        return Err(format!("can't keep {file}: {e}"));
    }
    let result = sys::run(
        Command::new("tar")
            .args(["-xzf"])
            .arg(&download)
            .arg("--no-same-owner")
            .arg("-C")
            .arg(&staging),
    );
    let _ = std::fs::remove_file(&download);
    result?;
    let inner = staging.join(file.trim_end_matches(".tar.gz"));
    let named = std::fs::read_to_string(inner.join("VERSION")).unwrap_or_default();
    if named.trim() != version {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(format!("{file} says it is {}, not {version}", named.trim()));
    }
    std::fs::write(inner.join(VERIFIED), format!("{hash}\n"))
        .map_err(|e| format!("can't mark {version} checked: {e}"))?;
    let target = dir(version);
    if target.exists() {
        std::fs::remove_dir_all(&target).map_err(|e| format!("{}: {e}", target.display()))?;
    }
    std::fs::rename(&inner, &target).map_err(|e| format!("{}: {e}", target.display()))?;
    let _ = std::fs::remove_dir_all(&staging);
    sys::set_owner(&target.to_string_lossy(), "root", "root")?;
    std::fs::set_permissions(&target, std::os::unix::fs::PermissionsExt::from_mode(0o755))
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const HASH: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    #[test]
    fn versions() {
        assert!(valid_version("v0.7.0"));
        assert!(valid_version("v1.0.0-rc.1"));
        assert!(!valid_version("0.7.0"));
        assert!(!valid_version("v0.7"));
        assert!(!valid_version("v0.7.0/../x"));
        assert!(!valid_version("latest"));
        assert!(semver_of("v0.6.10") > semver_of("v0.6.9"));
    }

    #[test]
    fn tarball_in_sums() {
        let sums = format!(
            "{HASH}  sovrel-v0.7.0-linux-arm64.tar.gz\n{HASH}  sovrel-v0.7.0-windows-x64.zip\n{}  sovrel-v0.7.0-linux-amd64.tar.gz\n{HASH}  install.sh\n{HASH}  install.ps1\n",
            HASH.to_uppercase()
        );
        assert_eq!(
            find_tarball(&sums, "amd64"),
            Some((
                "v0.7.0".into(),
                "sovrel-v0.7.0-linux-amd64.tar.gz".into(),
                HASH.into()
            ))
        );
        assert_eq!(
            find_tarball(
                &format!("{HASH} *sovrel-v0.7.0-linux-arm64.tar.gz\n"),
                "arm64"
            )
            .map(|t| t.0),
            Some("v0.7.0".into())
        );
        for bad in [
            format!("{HASH}  sovrel-latest-linux-amd64.tar.gz"),
            format!("{HASH}  sovrel-v0.7.0/x-linux-amd64.tar.gz"),
            "abc  sovrel-v0.7.0-linux-amd64.tar.gz".to_string(),
            format!("{HASH}  sovrel-v0.7.0-linux-amd64.tar.gz.sig"),
        ] {
            assert_eq!(find_tarball(&bad, "amd64"), None, "{bad}");
        }
    }

    #[test]
    fn unsigned_refused() {
        let e = check_signature(b"x", None, "v0.7.0", false).unwrap_err();
        assert!(e.contains("sigstore.json is missing"));
        assert_eq!(
            check_signature(b"x", None, "v0.7.0", true).is_ok(),
            cfg!(feature = "test-unsigned")
        );
    }
}
