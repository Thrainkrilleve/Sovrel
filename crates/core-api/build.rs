// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

// sqlx::migrate!() embeds migration files at compile time; without this, editing a migration
// doesn't trigger a rebuild and the binary keeps applying the stale version.
fn main() {
    println!("cargo:rerun-if-changed=../../migrations");
    println!("cargo:rustc-check-cfg=cfg(sovrel_private_reporter_checks)");
    // Unset in the public build. An operator points this at a Rust file outside the
    // repository; that file is compiled into reporter::checks and supplies the real checks.
    println!("cargo:rerun-if-env-changed=SOVREL_REPORTER_CHECKS");
    let Ok(path) = std::env::var("SOVREL_REPORTER_CHECKS") else {
        return;
    };
    let path = path.trim();
    if path.is_empty() {
        return;
    }
    let src = std::path::Path::new(path);
    if !src.is_file() {
        panic!("SOVREL_REPORTER_CHECKS ({path}) is not a file");
    }
    println!("cargo:rerun-if-changed={path}");
    let out =
        std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("reporter_checks.rs");
    std::fs::copy(src, &out)
        .unwrap_or_else(|e| panic!("could not read SOVREL_REPORTER_CHECKS: {e}"));
    println!("cargo:rustc-cfg=sovrel_private_reporter_checks");
}
