// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! Automatic updates.
//!
//! - `update policy <off|patch|all> [--window HH:MM-HH:MM]` saves the policy in `.env`
//!   (`UPDATE_POLICY`, `UPDATE_WINDOW`, the window in UTC) and writes the schedule for the
//!   host: a systemd service and timer on Linux, a `.cmd` file for Task Scheduler on Windows.
//!   A container can't register a schedule on its host, so it prints the one command that
//!   does. The schedule runs `update auto` every hour.
//! - `update auto` is what the schedule runs. It stops at once when the policy is off or the
//!   time is outside the window. Otherwise it downloads the newest installer image, checks its
//!   signature against the release workflow, and runs that image's `update --auto`, pinned by
//!   digest. The scheduled image is pinned too, so nothing unsigned ever gets the Docker socket.
//! - `update --auto` is the update itself, in the newest installer. It applies the policy
//!   (patch releases only, or all), refuses anything that needs a person (a manual step, a
//!   new required setting, SOVREL_IMAGE in `.env`) and tells Discord once per release, then
//!   runs the same update as by hand, with its backup, health check and rollback.
//!
//! Automatic updates start only after one update has finished by hand on the install, so the
//! operator has seen one go through before it happens at night.

use std::process::Command;

use crate::docker::{self, Ctx, Res};
use crate::envfile;
use crate::history;
use crate::ops;
use crate::report::Report;
use crate::update;

pub const INSTALLER: &str = "ghcr.io/thrainkrilleve/sovrel-installer";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Policy {
    Off,
    Patch,
    All,
}

impl Policy {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim() {
            "off" | "" => Some(Policy::Off),
            "patch" => Some(Policy::Patch),
            "all" => Some(Policy::All),
            _ => None,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Policy::Off => "off",
            Policy::Patch => "patch",
            Policy::All => "all",
        }
    }
    /// Whether this policy lets an install on `current` move to `target` by itself.
    pub fn allows(self, current: &semver::Version, target: &semver::Version) -> bool {
        match self {
            Policy::Off => false,
            Policy::Patch => current.major == target.major && current.minor == target.minor,
            Policy::All => true,
        }
    }
}

/// `HH:MM-HH:MM` as minutes after midnight, UTC. The end may be before the start, for a window
/// across midnight.
pub fn parse_window(s: &str) -> Option<(u32, u32)> {
    let (a, b) = s.trim().split_once('-')?;
    let m = |t: &str| {
        let (h, m) = t.trim().split_once(':')?;
        let (h, m): (u32, u32) = (h.parse().ok()?, m.parse().ok()?);
        (h < 24 && m < 60 && t.trim().len() == 5).then_some(h * 60 + m)
    };
    let (a, b) = (m(a)?, m(b)?);
    (a != b).then_some((a, b))
}

pub fn in_window(window: (u32, u32), minute: u32) -> bool {
    let (a, b) = window;
    if a < b {
        (a..b).contains(&minute)
    } else {
        minute >= a || minute < b
    }
}

fn minute_now_utc() -> u32 {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    ((secs % 86_400) / 60) as u32
}

/// The policy and window saved in `.env`.
pub fn saved(env: &str) -> (Policy, Option<(u32, u32)>) {
    let p = envfile::get(env, "UPDATE_POLICY")
        .and_then(|p| Policy::parse(&p))
        .unwrap_or(Policy::Off);
    let w = envfile::get(env, "UPDATE_WINDOW").and_then(|w| parse_window(&w));
    (p, w)
}

/// The image this installer runs as, pinned by digest when Docker knows one.
fn own_image() -> Option<String> {
    let id = std::fs::read_to_string("/etc/hostname").ok()?;
    let image_id = docker::capture(Command::new("docker").args([
        "inspect",
        "--format",
        "{{.Image}}",
        id.trim(),
    ]))
    .ok()?;
    let digests = docker::capture(Command::new("docker").args([
        "image",
        "inspect",
        "--format",
        "{{join .RepoDigests \" \"}}",
        image_id.trim(),
    ]))
    .ok()?;
    digests
        .split_whitespace()
        .find(|d| d.starts_with(&format!("{}@", installer_repo())))
        .map(str::to_string)
}

fn installer_repo() -> String {
    #[cfg(feature = "test-signing")]
    if let Ok(i) = std::env::var("SOVREL_TEST_INSTALLER")
        && !i.is_empty()
    {
        return i;
    }
    INSTALLER.to_string()
}

/// The `docker run` line the schedule runs, on the host.
fn run_line(host_dir: &str, image: &str) -> String {
    format!(
        "docker run --rm -v \"{host_dir}:/work\" -v /var/run/docker.sock:/var/run/docker.sock -e \"SOVREL_DIR={host_dir}\" {image} update auto"
    )
}

/// `update policy`: saves the policy and writes the schedule.
pub fn set_policy(ctx: &Ctx, policy: Policy, window: Option<&str>, r: &dyn Report) -> Res<()> {
    if !ctx.installed() {
        return Err("there's no install in this folder".into());
    }
    if ctx.is_git() && policy != Policy::Off {
        return Err("this folder is a git checkout; automatic updates are for installs made by the installer".into());
    }
    let window = match window.map(str::trim).filter(|w| !w.is_empty()) {
        Some(w) => Some(
            parse_window(w)
                .map(|_| w.to_string())
                .ok_or("the window must look like 03:00-05:00 (24-hour clock, UTC)")?,
        ),
        None => None,
    };
    let mut env = ctx.read(&ctx.env_file())?;
    env = envfile::set(&env, "UPDATE_POLICY", policy.name());
    env = envfile::set(&env, "UPDATE_WINDOW", window.as_deref().unwrap_or(""));
    docker::write_file(ctx, &ctx.env_file(), &env, true)?;
    let _ = history::put_status(
        ctx,
        &serde_json::json!({ "policy": policy.name(), "window": window }),
    );
    let host_dir = ctx.host_dir()?;
    let windows = host_dir.contains('\\') || host_dir.as_bytes().get(1) == Some(&b':');

    if policy == Policy::Off {
        r.ok("Automatic updates are off. Run update by hand when a release is out; the IT page says when.");
        r.info("If a schedule was set up before, it now stops at once each hour. To remove it:");
        if windows {
            r.info("  schtasks /Delete /TN \"Sovrel automatic update\" /F");
        } else {
            r.info("  sudo systemctl disable --now sovrel-update.timer");
        }
        return Ok(());
    }

    let image = match own_image() {
        Some(i) => i,
        None => {
            r.warn("couldn't tell this installer's image digest; the schedule will run :latest, still checked before it updates anything");
            format!("{}:latest", installer_repo())
        }
    };
    let line = run_line(&host_dir, &image);
    let when = window
        .as_deref()
        .map(|w| format!(", between {w} UTC"))
        .unwrap_or_default();
    let what = match policy {
        Policy::Patch => "patch releases (such as 0.6.8 to 0.6.9)",
        _ => "every release",
    };
    r.ok(&format!("Automatic updates: {what}{when}."));

    if windows {
        let cmd = format!(
            "@echo off\r\nrem Sovrel automatic updates (update policy). Runs hourly from Task Scheduler.\r\n{line}\r\n"
        );
        docker::write_file(ctx, &ctx.work.join("sovrel-update.cmd"), &cmd, false)?;
        let script = format!("{}\\sovrel-update.cmd", host_dir.trim_end_matches('\\'));
        r.step("One more step, in PowerShell on this computer");
        r.info("Register the hourly check with Task Scheduler (it runs while you are signed in, like Docker Desktop):");
        r.info(&format!(
            "  schtasks /Create /TN \"Sovrel automatic update\" /SC HOURLY /TR \"\\\"{script}\\\"\" /F"
        ));
    } else {
        let service = format!(
            "# Sovrel automatic updates (update policy). Started hourly by sovrel-update.timer.\n\
             [Unit]\n\
             Description=Sovrel automatic update check\n\
             Wants=network-online.target\n\
             After=network-online.target docker.service\n\
             \n\
             [Service]\n\
             Type=oneshot\n\
             ExecStart=/usr/bin/env {line}\n"
        );
        let timer = "# Sovrel automatic updates: runs sovrel-update.service hourly. The window is checked inside.\n\
             [Unit]\n\
             Description=Hourly Sovrel update check\n\
             \n\
             [Timer]\n\
             OnCalendar=hourly\n\
             RandomizedDelaySec=10m\n\
             Persistent=true\n\
             \n\
             [Install]\n\
             WantedBy=timers.target\n";
        docker::write_file(
            ctx,
            &ctx.work.join("sovrel-update.service"),
            &service,
            false,
        )?;
        docker::write_file(ctx, &ctx.work.join("sovrel-update.timer"), timer, false)?;
        let dir = host_dir.trim_end_matches('/');
        r.step("One more step, on this server");
        r.info("Install the hourly check (the two files are in the install folder):");
        r.info(&format!(
            "  sudo cp \"{dir}/sovrel-update.service\" \"{dir}/sovrel-update.timer\" /etc/systemd/system/ && sudo systemctl daemon-reload && sudo systemctl enable --now sovrel-update.timer"
        ));
        r.info("Without systemd, a cron line does the same:");
        r.info(&format!("  0 * * * * {line}"));
    }
    if !hand_update_done(ctx) {
        r.warn("Automatic updates start after one update has finished by hand on this install.");
    }
    Ok(())
}

/// Whether an update has finished on this install before, which automatic updates wait for.
fn hand_update_done(ctx: &Ctx) -> bool {
    std::fs::read_to_string(ctx.work.join("updates.log"))
        .map(|t| t.lines().any(|l| l.contains(": updated")))
        .unwrap_or(false)
}

/// `update auto`, run by the schedule: decide whether to look, then hand over to the newest
/// installer once its signature checks out.
pub fn launch(ctx: &Ctx, r: &dyn Report) -> Res<()> {
    if !ctx.installed() {
        return Err("there's no install in this folder".into());
    }
    let env = ctx.read(&ctx.env_file())?;
    let (policy, window) = saved(&env);
    if policy == Policy::Off {
        r.info("Automatic updates are off (UPDATE_POLICY).");
        return Ok(());
    }
    if let Some(w) = window
        && !in_window(w, minute_now_utc())
    {
        r.info("Outside the update window.");
        return Ok(());
    }
    if !hand_update_done(ctx) {
        r.info("Waiting for one update by hand before updating automatically.");
        return Ok(());
    }
    let latest = format!("{}:latest", installer_repo());
    r.step("Looking for a newer release");
    docker::capture(Command::new("docker").args(["pull", "--quiet", &latest]))?;
    let digest = docker::capture(Command::new("docker").args([
        "image",
        "inspect",
        "--format",
        "{{join .RepoDigests \" \"}}",
        &latest,
    ]))?;
    let pinned = digest
        .split_whitespace()
        .find(|d| d.starts_with(&format!("{}@", installer_repo())))
        .ok_or("the newest installer image has no digest")?
        .to_string();
    update::verify(&pinned, r)?;
    let host_dir = ctx.host_dir()?;
    r.step("Handing over to the newest installer");
    let mut c = Command::new("docker");
    c.args(["run", "--rm", "-v"])
        .arg(format!("{host_dir}:/work"))
        .args(["-v", "/var/run/docker.sock:/var/run/docker.sock", "-e"])
        .arg(format!("SOVREL_DIR={host_dir}"))
        .arg(&pinned)
        .args(["update", "--auto"]);
    docker::run(&mut c, r)
}

/// `update --auto`, in the newest installer: the policy, then the update.
pub fn apply(ctx: &Ctx, r: &dyn Report) -> Res<()> {
    let env = ctx.read(&ctx.env_file())?;
    let (policy, _) = saved(&env);
    let plan = update::plan(ctx)?;
    if plan.up_to_date {
        r.info(&format!("Already on {}.", plan.current));
        return Ok(());
    }
    let (Some(cur), Some(tgt)) = (
        envfile::parse_version(&plan.current),
        envfile::parse_version(&plan.target),
    ) else {
        return Err("can't read the versions".into());
    };
    let needs_person = if let Some(why) = &plan.blocked {
        Some(why.clone())
    } else if !policy.allows(&cur, &tgt) {
        Some(format!(
            "{} is more than a patch release, and the update policy is patch releases only",
            plan.target
        ))
    } else if plan.sovrel_image.is_some() {
        Some(".env sets SOVREL_IMAGE, so whether to keep it needs a person".into())
    } else {
        plan.new_settings
            .iter()
            .find(|s| s.required)
            .map(|s| format!("it has a new required setting, {}", s.key))
    };
    if let Some(why) = needs_person {
        r.info(&format!(
            "Not updating to {} automatically: {why}.",
            plan.target
        ));
        tell_once(
            ctx,
            &plan.target,
            &format!(
                "Sovrel {} is out, but it can't be installed automatically: {why}. Run the installer's update by hand.",
                plan.target
            ),
            r,
        );
        return Ok(());
    }
    let answers = update::Answers {
        auto: true,
        ..Default::default()
    };
    let outcome = update::run(ctx, &plan, &answers, r)?;
    if outcome.rolled_back {
        return Err(outcome.message);
    }
    Ok(())
}

/// Sends `message` to Discord once per release, so an hourly check doesn't repeat it.
fn tell_once(ctx: &Ctx, version: &str, message: &str, r: &dyn Report) {
    let file = ctx.work.join(".sovrel").join("auto-notice");
    if std::fs::read_to_string(&file).is_ok_and(|v| v.trim() == version) {
        return;
    }
    ops::notify(ctx, message, r);
    let _ = std::fs::create_dir_all(ctx.work.join(".sovrel"));
    let _ = docker::write_file(ctx, &file, version, false);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &str) -> semver::Version {
        semver::Version::parse(s).unwrap()
    }

    #[test]
    fn policies() {
        assert!(Policy::Patch.allows(&v("0.6.8"), &v("0.6.9")));
        assert!(!Policy::Patch.allows(&v("0.6.8"), &v("0.7.0")));
        assert!(!Policy::Patch.allows(&v("0.6.8"), &v("1.6.9")));
        assert!(Policy::All.allows(&v("0.6.8"), &v("1.0.0")));
        assert!(!Policy::Off.allows(&v("0.6.8"), &v("0.6.9")));
        assert_eq!(Policy::parse("patch"), Some(Policy::Patch));
        assert_eq!(Policy::parse(""), Some(Policy::Off));
        assert_eq!(Policy::parse("weekly"), None);
    }

    #[test]
    fn windows() {
        assert_eq!(parse_window("03:00-05:00"), Some((180, 300)));
        assert_eq!(parse_window("23:30-01:00"), Some((1410, 60)));
        assert_eq!(parse_window("3:00-05:00"), None);
        assert_eq!(parse_window("03:00-03:00"), None);
        assert_eq!(parse_window("25:00-05:00"), None);
        assert_eq!(parse_window("03:00"), None);
        assert!(in_window((180, 300), 200));
        assert!(!in_window((180, 300), 300));
        assert!(in_window((1410, 60), 1430));
        assert!(in_window((1410, 60), 30));
        assert!(!in_window((1410, 60), 600));
    }

    #[test]
    fn run_line_quotes_paths() {
        let l = run_line("/srv/my sovrel", "img@sha256:x");
        assert!(l.contains("-v \"/srv/my sovrel:/work\""));
        assert!(l.ends_with("img@sha256:x update auto"));
    }
}
