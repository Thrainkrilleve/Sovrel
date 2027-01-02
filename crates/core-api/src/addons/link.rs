// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! What an admin pastes to install an add-on, turned into the address of its package.
//!
//! People paste the page they are looking at: the add-on's folder on GitHub, its repository or
//! a release. None of those is a package, so Sovrel asks GitHub's API for the release's files
//! and takes the `.sovrel-addon` among them. Any other address is read as it is.

use serde::Deserialize;
use url::Url;

const EXT: &str = ".sovrel-addon";

/// Where a pasted link leads.
#[derive(Debug, PartialEq)]
pub enum Link {
    /// Read this address; it should be the package.
    File(Url),
    /// Look in a GitHub release.
    Release(Release),
}

#[derive(Debug, PartialEq)]
pub struct Release {
    /// GitHub's API address for the release.
    pub api: Url,
    /// The add-on's folder, when the link named one.
    pub folder: Option<String>,
}

/// An address as people paste it: `github.com/...` without `https://` is fine.
pub fn with_scheme(raw: &str) -> String {
    let raw = raw.trim();
    if raw.contains("://") {
        raw.to_string()
    } else {
        format!("https://{raw}")
    }
}

pub fn read(url: Url) -> Link {
    if !matches!(url.host_str(), Some("github.com" | "www.github.com")) || url.scheme() != "https" {
        return Link::File(url);
    }
    let path = url.path().to_string();
    let segs: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    let [owner, repo, rest @ ..] = segs.as_slice() else {
        return Link::File(url);
    };
    let repo = repo.strip_suffix(".git").unwrap_or(repo);
    // A branch name can hold slashes, so only the end of a path counts.
    let (tag, folder) = match rest {
        [] | ["releases"] | ["releases", "latest"] => (None, None),
        ["releases", "tag", tag] => (Some(*tag), None),
        ["tree", _branch, path @ ..] => (None, path.last().copied()),
        ["blob", _branch, .., file] if file.ends_with(EXT) => {
            let mut raw = url.clone();
            raw.set_path(&path.replacen("/blob/", "/raw/", 1));
            return Link::File(raw);
        }
        ["blob", _branch, path @ ..] => (None, path.iter().rev().nth(1).copied()),
        _ => return Link::File(url),
    };
    let mut api = Url::parse("https://api.github.com/").expect("a fixed address");
    {
        let mut p = api.path_segments_mut().expect("https has a path");
        p.pop_if_empty().extend(["repos", owner, repo, "releases"]);
        match tag {
            Some(tag) => p.extend(["tags", &decoded(tag)]),
            None => p.push("latest"),
        };
    }
    Link::Release(Release {
        api,
        folder: folder.map(decoded),
    })
}

/// A path segment without its `%xx`, so building another address doesn't encode it twice.
fn decoded(segment: &str) -> String {
    url::form_urlencoded::parse(format!("x={}", segment.replace('+', "%2B")).as_bytes())
        .next()
        .map(|(_, v)| v.into_owned())
        .unwrap_or_default()
}

#[derive(Deserialize)]
struct GithubRelease {
    tag_name: String,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
}

/// The package in a release, from GitHub's answer. Errors are messages for the admin.
pub fn pick(answer: &[u8], folder: Option<&str>) -> Result<Url, String> {
    let release: GithubRelease = serde_json::from_slice(answer)
        .map_err(|_| "GitHub's answer about that release can't be read".to_string())?;
    let tag = &release.tag_name;
    let packages: Vec<&Asset> = release
        .assets
        .iter()
        .filter(|a| a.name.ends_with(EXT))
        .collect();
    let found: Vec<&Asset> = match folder {
        Some(f) => packages
            .iter()
            .copied()
            .filter(|a| belongs_to(&a.name, f))
            .collect(),
        None => packages.clone(),
    };
    let names = || {
        packages
            .iter()
            .map(|a| a.name.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    };
    match (found.as_slice(), packages.as_slice()) {
        ([one], _) => Url::parse(&one.browser_download_url)
            .map_err(|_| "GitHub gave an address that can't be read".to_string()),
        (_, []) => Err(format!(
            "The project's release {tag} has no add-on package ({EXT} file). Ask its author to \
             attach one, or build it yourself and upload it."
        )),
        ([], _) => Err(format!(
            "Release {tag} has no package for \"{}\". It has: {}. Paste the link of one of those.",
            folder.unwrap_or_default(),
            names()
        )),
        _ => Err(format!(
            "Release {tag} has more than one package that fits: {}. Paste the link of the one you \
             want.",
            names()
        )),
    }
}

/// `structure-fuel.sovrel-addon` and `structure-fuel-0.1.0.sovrel-addon` (the name `pack`
/// gives it) belong to the folder `structure-fuel`.
fn belongs_to(file: &str, folder: &str) -> bool {
    let plain = |s: &str| s.to_ascii_lowercase().replace('_', "-");
    let file = plain(file.strip_suffix(EXT).unwrap_or(file));
    file.strip_prefix(&plain(folder)).is_some_and(|rest| {
        rest.is_empty()
            || rest
                .strip_prefix('-')
                .is_some_and(|v| semver::Version::parse(v).is_ok())
    })
}

/// A web page where a package was expected, which a zip never looks like.
pub fn is_web_page(bytes: &[u8]) -> bool {
    bytes.trim_ascii_start().starts_with(b"<")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link(raw: &str) -> Link {
        read(Url::parse(&with_scheme(raw)).unwrap())
    }

    #[test]
    fn github_pages_lead_to_a_release() {
        let latest = "https://api.github.com/repos/o/r/releases/latest";
        for (raw, api, folder) in [
            ("https://github.com/o/r", latest, None),
            ("github.com/o/r/", latest, None),
            ("https://www.github.com/o/r.git", latest, None),
            ("https://github.com/o/r/releases", latest, None),
            ("https://github.com/o/r/releases/latest", latest, None),
            ("https://github.com/o/r/tree/main", latest, None),
            (
                "https://github.com/o/r/tree/main/addons/structure-fuel?tab=readme#install",
                latest,
                Some("structure-fuel"),
            ),
            (
                "https://github.com/o/r/blob/main/addons/structure-fuel/README.md",
                latest,
                Some("structure-fuel"),
            ),
            ("https://github.com/o/r/blob/main/README.md", latest, None),
            (
                "https://github.com/o/r/releases/tag/v1.0%2Bb",
                "https://api.github.com/repos/o/r/releases/tags/v1.0+b",
                None,
            ),
        ] {
            let want = Link::Release(Release {
                api: Url::parse(api).unwrap(),
                folder: folder.map(String::from),
            });
            assert_eq!(link(raw), want, "{raw}");
        }
    }

    #[test]
    fn a_link_cannot_leave_the_repository_api() {
        for raw in [
            "https://github.com/o/r/releases/tag/..%2F..%2F..%2Fuser",
            "https://github.com/o/r/releases/tag/x%3Fa=b%23c",
        ] {
            let Link::Release(r) = link(raw) else {
                panic!("{raw}")
            };
            assert!(
                r.api.path().starts_with("/repos/o/r/releases/tags/"),
                "{}",
                r.api
            );
            assert!(r.api.query().is_none() && r.api.fragment().is_none());
        }
    }

    #[test]
    fn files_and_other_sites_are_read_as_they_are() {
        for raw in [
            "https://example.com/a.sovrel-addon",
            "https://github.com/o/r/releases/download/v1/a.sovrel-addon",
            "https://github.com/o/r/releases/latest/download/a.sovrel-addon",
            "https://github.com/o",
            "https://github.com.evil.example/o/r",
        ] {
            assert_eq!(link(raw), Link::File(Url::parse(raw).unwrap()), "{raw}");
        }
        assert_eq!(
            link("https://github.com/o/r/blob/main/dist/a.sovrel-addon"),
            Link::File(Url::parse("https://github.com/o/r/raw/main/dist/a.sovrel-addon").unwrap())
        );
    }

    fn release(names: &[&str]) -> Vec<u8> {
        let assets: Vec<_> = names
            .iter()
            .map(|n| {
                serde_json::json!({
                    "name": n,
                    "browser_download_url": format!("https://github.com/o/r/releases/download/v1/{n}"),
                })
            })
            .collect();
        serde_json::to_vec(&serde_json::json!({ "tag_name": "v1", "assets": assets })).unwrap()
    }

    #[test]
    fn the_package_is_picked_from_the_release() {
        let many = release(&[
            "install.sh",
            "fleet-activity.sovrel-addon",
            "structure-fuel-0.1.0.sovrel-addon",
            "structure-fuel-extra.sovrel-addon",
        ]);
        let got = pick(&many, Some("structure-fuel")).unwrap();
        assert!(got.as_str().ends_with("/structure-fuel-0.1.0.sovrel-addon"));
        assert!(pick(&many, Some("Fleet_Activity")).is_ok());
        // The folder that holds every add-on, or no folder: say what there is.
        for folder in [Some("addons"), None] {
            let e = pick(&many, folder).unwrap_err();
            assert!(e.contains("fleet-activity.sovrel-addon"), "{e}");
        }
        assert!(pick(&release(&["zkill-2.0.0.sovrel-addon"]), None).is_ok());
        let e = pick(&release(&["install.sh"]), Some("structure-fuel")).unwrap_err();
        assert!(e.contains("no add-on package"), "{e}");
        assert!(pick(b"<html>", None).is_err());
    }

    #[test]
    fn web_pages_are_told_from_packages() {
        assert!(is_web_page(b"\n <!DOCTYPE html><html>"));
        assert!(!is_web_page(b"PK\x03\x04"));
    }
}
