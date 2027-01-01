// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! `sovrel <command> --help` says what a command does, for every command, and runs none.

use std::process::{Command, Output};

/// Without settings, in a folder without a `.env`: a command that did run would fail.
fn sovrel(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_core-api"))
        .args(args)
        .current_dir(std::env::temp_dir())
        .env_remove("DATABASE_URL")
        .env_remove("DATABASE_MIGRATE_URL")
        .output()
        .expect("core-api runs")
}

#[test]
fn every_command_answers_help() {
    let all = sovrel(&["--help"]);
    assert!(all.status.success());
    let text = String::from_utf8_lossy(&all.stdout).into_owned();
    let list = text
        .lines()
        .find_map(|l| l.strip_prefix("Commands: "))
        .expect("the list of commands");
    let commands: Vec<&str> = list
        .split(", ")
        .filter_map(|c| c.split(' ').next())
        .filter(|c| !c.starts_with('-'))
        .collect();
    assert!(commands.len() > 12, "{commands:?}");
    for command in commands {
        let out = sovrel(&[command, "--help"]);
        assert!(
            out.status.success() && !out.stdout.is_empty(),
            "{command} --help: {out:?}"
        );
    }
}
