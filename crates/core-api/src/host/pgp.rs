// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! The vendor apt keys `sovrel setup` installs, and a check of their fingerprints.
//!
//! The keys ship inside the binary (`keys/`), so setup downloads no key at install time. Before
//! writing one to `/etc/apt/keyrings`, setup checks that its primary keys are exactly the pinned
//! ones, so a wrong file in a build can't slip through. The fingerprint is OpenPGP's v4 one:
//! SHA-1 over `0x99`, the key packet's two-byte length and its body (RFC 4880, 12.2).

use base64::Engine as _;
use sha1::{Digest, Sha1};

/// One vendor repository: its key, the key's pinned primary fingerprints, and the apt line.
pub struct Vendor {
    pub name: &'static str,
    /// The file name under `/etc/apt/keyrings` (`.asc` armored, `.gpg` binary; apt reads both).
    pub keyring: &'static str,
    pub key: &'static [u8],
    pub fingerprints: &'static [&'static str],
}

/// PostgreSQL's own repository (apt.postgresql.org), the PostgreSQL Debian Repository key.
pub const POSTGRESQL: Vendor = Vendor {
    name: "PostgreSQL (apt.postgresql.org)",
    keyring: "sovrel-postgresql.asc",
    key: include_bytes!("keys/postgresql.asc"),
    fingerprints: &["B97B0AFCAA1A47F044F244A07FCC7D46ACCC4CF8"],
};

/// Caddy's stable repository on Cloudsmith.
pub const CADDY: Vendor = Vendor {
    name: "Caddy (dl.cloudsmith.io/public/caddy/stable)",
    keyring: "sovrel-caddy.asc",
    key: include_bytes!("keys/caddy.asc"),
    fingerprints: &["65760C51EDEA2017CEA2CA15155B6D79CA56EA34"],
};

/// Cloudflare's package repository (pkg.cloudflare.com), its 2025 key.
pub const CLOUDFLARE: Vendor = Vendor {
    name: "Cloudflare (pkg.cloudflare.com)",
    keyring: "sovrel-cloudflare.gpg",
    key: include_bytes!("keys/cloudflare.gpg"),
    fingerprints: &["CC94B39C77AE7342A68B89628A682D308D4E5E73"],
};

impl Vendor {
    /// Refuses a key file whose primary keys aren't exactly the pinned ones.
    pub fn check(&self) -> Result<(), String> {
        let mut found = primary_fingerprints(self.key)
            .map_err(|e| format!("{}: the key file can't be read: {e}", self.name))?;
        found.sort();
        let mut want: Vec<String> = self.fingerprints.iter().map(|s| s.to_string()).collect();
        want.sort();
        if found == want {
            Ok(())
        } else {
            Err(format!(
                "{}: the key's fingerprint is {}, not the pinned {}",
                self.name,
                found.join(", "),
                want.join(", ")
            ))
        }
    }
}

/// The fingerprints of the primary keys in an armored or binary key file, upper-case hex.
pub fn primary_fingerprints(data: &[u8]) -> Result<Vec<String>, String> {
    let bytes = if data.starts_with(b"-----BEGIN PGP") {
        dearmor(data)?
    } else {
        data.to_vec()
    };
    let mut out = Vec::new();
    let mut rest = bytes.as_slice();
    while !rest.is_empty() {
        let (tag, body, next) = packet(rest)?;
        if tag == 6 {
            out.push(v4_fingerprint(body)?);
        }
        rest = next;
    }
    if out.is_empty() {
        return Err("no public key in it".into());
    }
    Ok(out)
}

fn dearmor(data: &[u8]) -> Result<Vec<u8>, String> {
    let text = std::str::from_utf8(data).map_err(|_| "armor isn't text")?;
    let mut b64 = String::new();
    let mut in_body = false;
    let mut headers_done = false;
    for line in text.lines() {
        let line = line.trim_end_matches('\r');
        if line.starts_with("-----BEGIN PGP") {
            in_body = true;
            continue;
        }
        if !in_body {
            continue;
        }
        if line.starts_with("-----END PGP") {
            break;
        }
        if !headers_done {
            // Armor headers ("Version: …") end at the first empty line.
            if line.is_empty() {
                headers_done = true;
            } else if !line.contains(": ") {
                headers_done = true;
                b64.push_str(line);
            }
            continue;
        }
        if line.starts_with('=') {
            // The CRC-24 checksum line.
            continue;
        }
        b64.push_str(line.trim());
    }
    base64::engine::general_purpose::STANDARD
        .decode(b64.as_bytes())
        .map_err(|e| format!("bad base64 in the armor: {e}"))
}

/// One packet: its tag, its body and what follows it.
fn packet(data: &[u8]) -> Result<(u8, &[u8], &[u8]), String> {
    let first = *data.first().ok_or("truncated")?;
    if first & 0x80 == 0 {
        return Err("not an OpenPGP packet".into());
    }
    let (tag, len, header) = if first & 0x40 != 0 {
        let tag = first & 0x3f;
        let o = usize::from(*data.get(1).ok_or("truncated")?);
        match o {
            0..=191 => (tag, o, 2),
            192..=223 => {
                let o2 = usize::from(*data.get(2).ok_or("truncated")?);
                (tag, ((o - 192) << 8) + o2 + 192, 3)
            }
            255 => {
                let b = data.get(2..6).ok_or("truncated")?;
                (
                    tag,
                    u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize,
                    6,
                )
            }
            _ => return Err("partial-length packets aren't used in key files".into()),
        }
    } else {
        let tag = (first >> 2) & 0x0f;
        match first & 0x03 {
            0 => (tag, usize::from(*data.get(1).ok_or("truncated")?), 2),
            1 => {
                let b = data.get(1..3).ok_or("truncated")?;
                (tag, usize::from(u16::from_be_bytes([b[0], b[1]])), 3)
            }
            2 => {
                let b = data.get(1..5).ok_or("truncated")?;
                (
                    tag,
                    u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize,
                    5,
                )
            }
            _ => return Err("indeterminate-length packets aren't used in key files".into()),
        }
    };
    let end = usize::checked_add(header, len).ok_or("length overflow")?;
    let body = data.get(header..end).ok_or("truncated packet")?;
    Ok((tag, body, &data[end..]))
}

fn v4_fingerprint(body: &[u8]) -> Result<String, String> {
    if body.first() != Some(&4) {
        return Err(format!(
            "key version {} (only version 4 is expected)",
            body.first().copied().unwrap_or(0)
        ));
    }
    let len = u16::try_from(body.len()).map_err(|_| "key packet too long")?;
    let mut h = Sha1::new();
    h.update([0x99]);
    h.update(len.to_be_bytes());
    h.update(body);
    Ok(h.finalize().iter().map(|b| format!("{b:02X}")).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shipped_keys_match_their_pins() {
        for v in [POSTGRESQL, CADDY, CLOUDFLARE] {
            v.check().unwrap();
        }
    }

    #[test]
    fn a_wrong_key_is_refused() {
        let swapped = Vendor {
            key: CADDY.key,
            ..POSTGRESQL
        };
        let err = swapped.check().unwrap_err();
        assert!(
            err.contains("65760C51EDEA2017CEA2CA15155B6D79CA56EA34"),
            "{err}"
        );
        assert!(primary_fingerprints(b"not a key").is_err());
        assert!(primary_fingerprints(b"").is_err());
    }

    #[test]
    fn armored_and_binary_agree() {
        let armored = std::str::from_utf8(POSTGRESQL.key).unwrap();
        let binary = dearmor(armored.as_bytes()).unwrap();
        assert_eq!(
            primary_fingerprints(&binary).unwrap(),
            primary_fingerprints(POSTGRESQL.key).unwrap()
        );
    }
}
