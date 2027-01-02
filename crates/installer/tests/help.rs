// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! Asking a command for help says what it does, and doesn't do it.

use std::process::Command;

#[test]
fn asking_for_help_never_runs_the_command() {
    for command in [
        "backup",
        "start",
        "update",
        "rollback",
        "restore",
        "backup-key",
        "upgrade",
    ] {
        for ask in ["--help", "-h"] {
            let out = Command::new(env!("CARGO_BIN_EXE_sovrel-installer"))
                .args([command, ask])
                .current_dir(std::env::temp_dir())
                .output()
                .expect("the program runs");
            let text = String::from_utf8_lossy(&out.stdout);
            assert!(
                out.status.success() && text.contains("Sovrel installer"),
                "{command} {ask}: {out:?}"
            );
        }
    }
}
