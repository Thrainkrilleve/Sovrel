// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

// sqlx::migrate!() embeds migration files at compile time; without this, editing a migration
// doesn't trigger a rebuild and the binary keeps applying the stale version.
fn main() {
    println!("cargo:rerun-if-changed=../../migrations");
    // Retired. An old install may still set this. The file is not compiled in. The server
    // logs the same fact at startup. Build rules under Admin → Background Checks → Rules.
    println!("cargo:rerun-if-env-changed=SOVREL_REPORTER_CHECKS");
    if let Ok(path) = std::env::var("SOVREL_REPORTER_CHECKS")
        && !path.trim().is_empty()
    {
        println!(
            "cargo:warning=SOVREL_REPORTER_CHECKS is no longer compiled in. Build rules under Admin → Background Checks → Rules."
        );
    }
}
