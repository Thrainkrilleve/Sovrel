// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! `sovrel doctor`'s lines: each check is one, and any failure makes the exit code 1.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Ok,
    Warn,
    Fail,
}

pub type Check = (Level, String);

pub fn line(c: &Check) -> String {
    let tag = match c.0 {
        Level::Ok => "ok  ",
        Level::Warn => "warn",
        Level::Fail => "FAIL",
    };
    format!("{tag}  {}", c.1)
}

pub fn ok(v: &mut Vec<Check>, s: impl Into<String>) {
    v.push((Level::Ok, s.into()));
}
pub fn warn(v: &mut Vec<Check>, s: impl Into<String>) {
    v.push((Level::Warn, s.into()));
}
pub fn fail(v: &mut Vec<Check>, s: impl Into<String>) {
    v.push((Level::Fail, s.into()));
}

pub fn main(args: &[String]) -> i32 {
    if args.iter().any(|a| a == "-h" || a == "--help") {
        println!("sovrel doctor: check this bare-metal install. Exit code 1 when a check fails.");
        return 0;
    }
    let all = super::platform::doctor();
    for c in &all {
        println!("{}", line(c));
    }
    i32::from(all.iter().any(|c| c.0 == Level::Fail))
}
