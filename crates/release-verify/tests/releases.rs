// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! Real release files and signatures, checked offline against the built-in trusted root.

use release_verify::{Error, IDENTITY_REGEXP, Source, Trust, WORKFLOW, source_of};

fn fixture(name: &str) -> Vec<u8> {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn release(version: &str) -> (Vec<u8>, String) {
    let file = fixture(&format!("{version}.compose"));
    let bundle = String::from_utf8(fixture(&format!("{version}.compose.sigstore.json"))).unwrap();
    (file, bundle)
}

#[test]
fn past_releases_verify() {
    let trust = Trust::builtin().unwrap();
    for version in ["v0.6.6", "v0.6.7", "v0.6.8"] {
        let (file, bundle) = release(version);
        let signed = trust
            .verify(&file, &bundle)
            .unwrap_or_else(|e| panic!("{version}: {e}"));
        assert_eq!(signed.source, Source::Main, "{version}");
        assert_eq!(signed.identity, format!("{WORKFLOW}@refs/heads/main"));
        assert!(signed.logged_at.is_some_and(|t| t > 1_700_000_000));
        // The file says which release it is; the caller compares that with what it expected.
        let text = String::from_utf8(file).unwrap();
        assert!(
            text.contains(&format!("sovrel:{version}@sha256:")),
            "{version}"
        );
    }
}

#[test]
fn a_changed_file_fails() {
    let trust = Trust::builtin().unwrap();
    let (file, bundle) = release("v0.6.8");
    let changed = String::from_utf8(file)
        .unwrap()
        .replace("v0.6.8", "v0.6.9")
        .into_bytes();
    assert!(matches!(
        trust.verify(&changed, &bundle),
        Err(Error::Signature(_))
    ));
    // One byte is enough.
    let (mut file, _) = release("v0.6.8");
    let last = file.len() - 1;
    file[last] ^= 1;
    assert!(matches!(
        trust.verify(&file, &bundle),
        Err(Error::Signature(_))
    ));
}

#[test]
fn another_releases_bundle_fails() {
    let trust = Trust::builtin().unwrap();
    let (file, _) = release("v0.6.8");
    let (_, other) = release("v0.6.7");
    assert!(matches!(
        trust.verify(&file, &other),
        Err(Error::Signature(_))
    ));
}

#[test]
fn another_signer_fails_and_is_named() {
    let trust = Trust::builtin().unwrap();
    let file = fixture("other-signer.txt");
    let bundle = String::from_utf8(fixture("other-signer.sigstore.json")).unwrap();
    match trust.verify(&file, &bundle) {
        Err(Error::Signer { identity, issuer }) => {
            assert!(!identity.is_empty());
            assert_eq!(issuer, "https://github.com/login/oauth");
        }
        other => panic!("expected a signer error, got {other:?}"),
    }
}

#[test]
fn a_damaged_bundle_fails() {
    let trust = Trust::builtin().unwrap();
    let (file, bundle) = release("v0.6.8");
    assert!(matches!(trust.verify(&file, "{}"), Err(Error::Bundle(_))));
    assert!(matches!(
        trust.verify(&file, &bundle[..bundle.len() / 2]),
        Err(Error::Bundle(_))
    ));
    // A valid bundle whose certificate was swapped for another release's.
    let mut swapped: serde_json::Value = serde_json::from_str(&bundle).unwrap();
    let other: serde_json::Value =
        serde_json::from_slice(&fixture("v0.6.7.compose.sigstore.json")).unwrap();
    swapped["verificationMaterial"]["certificate"] =
        other["verificationMaterial"]["certificate"].clone();
    assert!(trust.verify(&file, &swapped.to_string()).is_err());
}

#[test]
fn a_root_that_is_not_sigstores_fails() {
    assert!(matches!(Trust::from_json("{}"), Err(Error::Root(_))));
}

#[test]
fn the_cosign_regexp_agrees() {
    let re = regex::Regex::new(IDENTITY_REGEXP).unwrap();
    for reference in [
        "heads/main",
        "heads/main-old",
        "heads/feature",
        "tags/v0.6.8",
        "tags/v1.0.0-rc.1",
        "tags/v",
        "tags/vx",
        "tags/latest",
        "tags/v0.6.8/x",
        "pull/1/merge",
    ] {
        let identity = format!("{WORKFLOW}@refs/{reference}");
        assert_eq!(
            re.is_match(&identity),
            source_of(&identity).is_some(),
            "{identity}"
        );
    }
}
