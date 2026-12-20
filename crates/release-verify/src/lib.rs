// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! Checks that a release file was signed by Sovrel's release workflow.
//!
//! Each release attaches files with a Sigstore bundle next to them (today `docker-compose.yml`
//! and `docker-compose.yml.sigstore.json`). [`Trust::verify`] checks the bundle the way
//! `cosign verify-blob` does: the Fulcio certificate chains to Sigstore's root, its SCT, the
//! Rekor transparency-log entry, and the signature over the file's bytes. It then requires the
//! signer to be [`WORKFLOW`] through GitHub's OIDC issuer, run on a `v*` tag or on `main`.
//!
//! Nothing is fetched. [`Trust::builtin`] uses the production trusted root compiled into
//! `sigstore-trust-root`; [`Trust::from_json`] takes a newer `trusted_root.json` if Sigstore
//! rotates its keys before this crate is updated.

use sigstore_trust_root::TrustedRoot;
use sigstore_types::Bundle;
use sigstore_verify::{VerificationPolicy, Verifier};

/// GitHub Actions' OIDC issuer, which keyless signing in the release workflow goes through.
pub const ISSUER: &str = "https://token.actions.githubusercontent.com";

/// The release workflow. A signature's identity is this, `@`, and the ref the run was on.
pub const WORKFLOW: &str = "https://github.com/Thrainkrilleve/Sovrel/.github/workflows/release.yml";

/// The same rule as [`source_of`], for `cosign --certificate-identity-regexp` (RE2 syntax), so
/// cosign checks and this crate agree.
pub const IDENTITY_REGEXP: &str = r"^https://github\.com/Thrainkrilleve/Sovrel/\.github/workflows/release\.yml@refs/(heads/main|tags/v[0-9][^/]*)$";

/// Which run of the release workflow signed a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    /// The Release button, which runs the workflow on `main` only.
    Main,
    /// A pushed tag, such as `v0.7.0`.
    Tag(String),
}

/// What a successful check proved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Signed {
    /// The run that signed the file.
    pub source: Source,
    /// The certificate's identity, as cosign prints it.
    pub identity: String,
    /// When the transparency log recorded the signature, in Unix seconds.
    pub logged_at: Option<i64>,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("the trusted root can't be used: {0}")]
    Root(String),
    #[error("the signature bundle can't be read: {0}")]
    Bundle(String),
    #[error("the signature doesn't verify: {0}")]
    Signature(String),
    #[error("signed by {identity} (issuer {issuer}), not by Sovrel's release workflow")]
    Signer { identity: String, issuer: String },
}

/// The release workflow run behind `identity`, or `None` if it isn't Sovrel's release workflow
/// on `main` or a `v<digit>…` tag. Matches [`IDENTITY_REGEXP`].
pub fn source_of(identity: &str) -> Option<Source> {
    let reference = identity.strip_prefix(WORKFLOW)?.strip_prefix("@refs/")?;
    if reference == "heads/main" {
        return Some(Source::Main);
    }
    let tag = reference.strip_prefix("tags/")?;
    let version = tag.strip_prefix('v')?;
    (version.starts_with(|c: char| c.is_ascii_digit()) && !tag.contains('/'))
        .then(|| Source::Tag(tag.to_string()))
}

/// Sigstore's trusted root, prepared for checking signatures.
pub struct Trust {
    verifier: Verifier,
}

impl Trust {
    /// The production trusted root built into `sigstore-trust-root`.
    pub fn builtin() -> Result<Self, Error> {
        Self::from_json(sigstore_trust_root::SIGSTORE_PRODUCTION_TRUSTED_ROOT)
    }

    /// A `trusted_root.json`, for example one fetched with `cosign trusted-root create` or from
    /// Sigstore's TUF repository.
    pub fn from_json(json: &str) -> Result<Self, Error> {
        let root = TrustedRoot::from_json(json).map_err(|e| Error::Root(e.to_string()))?;
        let verifier = Verifier::new(&root).map_err(|e| Error::Root(e.to_string()))?;
        Ok(Self { verifier })
    }

    /// Checks that `bundle_json` is a valid signature over `file` by the release workflow.
    ///
    /// A `Source::Main` signature doesn't name a version: the caller compares the version inside
    /// the file (or the release it came from) with the one it expected.
    pub fn verify(&self, file: &[u8], bundle_json: &str) -> Result<Signed, Error> {
        let bundle = Bundle::from_json(bundle_json).map_err(|e| Error::Bundle(e.to_string()))?;
        // The identity is checked below, so the error can name who did sign it.
        let policy = VerificationPolicy::any_identity();
        let result = self
            .verifier
            .verify(file, &bundle, &policy)
            .map_err(|e| Error::Signature(e.to_string()))?;
        if !(result.certificate_verified() && result.sct_verified() && result.tlog_verified()) {
            return Err(Error::Signature(
                "the certificate, its SCT or the transparency log entry wasn't checked".into(),
            ));
        }
        let identity = result
            .identity()
            .map(|i| i.as_str().to_string())
            .unwrap_or_default();
        let issuer = result.issuer().unwrap_or_default().to_string();
        let source = (issuer == ISSUER)
            .then(|| source_of(&identity))
            .flatten()
            .ok_or_else(|| Error::Signer {
                identity: identity.clone(),
                issuer: issuer.clone(),
            })?;
        Ok(Signed {
            source,
            identity,
            logged_at: result.integrated_time().map(|t| t.as_second()),
        })
    }
}

#[cfg(test)]
mod identity {
    use super::{Source, WORKFLOW, source_of};

    #[test]
    fn main_and_version_tags() {
        assert_eq!(
            source_of(&format!("{WORKFLOW}@refs/heads/main")),
            Some(Source::Main)
        );
        assert_eq!(
            source_of(&format!("{WORKFLOW}@refs/tags/v0.6.8")),
            Some(Source::Tag("v0.6.8".into()))
        );
        assert_eq!(
            source_of(&format!("{WORKFLOW}@refs/tags/v1.0.0-rc.1")),
            Some(Source::Tag("v1.0.0-rc.1".into()))
        );
    }

    #[test]
    fn anything_else() {
        for other in [
            format!("{WORKFLOW}@refs/heads/feature"),
            format!("{WORKFLOW}@refs/heads/main-old"),
            format!("{WORKFLOW}@refs/heads/mainx"),
            format!("{WORKFLOW}@refs/tags/latest"),
            format!("{WORKFLOW}@refs/tags/v"),
            format!("{WORKFLOW}@refs/tags/v0.6.8/x"),
            format!("{WORKFLOW}@refs/pull/1/merge"),
            format!("{WORKFLOW}x@refs/heads/main"),
            "https://github.com/someone/Sovrel/.github/workflows/release.yml@refs/heads/main"
                .into(),
            "https://github.com/Thrainkrilleve/Sovrel/.github/workflows/ci.yml@refs/heads/main"
                .into(),
            format!("x{WORKFLOW}@refs/heads/main"),
            String::new(),
        ] {
            assert_eq!(source_of(&other), None, "{other}");
        }
    }
}
