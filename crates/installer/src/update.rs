// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! One update: check, verify signatures, back up, move the compose file, start, check health,
//! and roll back when something fails. See docs/design/installer.md.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::Command;

use serde::{Deserialize, Serialize};

use crate::docker::{self, Ctx, Res};
use crate::envfile::{self, NewSetting};
use crate::history;
use crate::ops;
use crate::report::Report;

/// The release signing identity, the same rule as `release_verify::IDENTITY_REGEXP`. Images, the
/// installer and the compose file are signed by the release workflow, keyless, through GitHub's
/// OIDC issuer. The workflow runs on a pushed `v*` tag (`@refs/tags/v…`) or from the Release
/// button, which only runs on main (`@refs/heads/main`; v0.6.6 to v0.6.8 were released that way).
/// A run on any other branch is refused.
const ISSUER: &str = "https://token.actions.githubusercontent.com";
const IDENTITY: &str = r"^https://github\.com/Thrainkrilleve/Sovrel/\.github/workflows/release\.yml@refs/(heads/main|tags/v[0-9][^/]*)$";
const OUR_IMAGES: &str = "ghcr.io/thrainkrilleve/";

#[derive(Debug, Clone, Serialize)]
pub struct Change {
    pub service: String,
    pub from: String,
    pub to: String,
}

#[derive(Debug, Serialize)]
pub struct Plan {
    pub current: String,
    pub target: String,
    pub up_to_date: bool,
    /// The last update was cut off after it switched to `target`; `run` finishes it.
    pub interrupted: bool,
    /// Why this update can't run here, and what to do instead.
    pub blocked: Option<String>,
    pub changed: Vec<Change>,
    /// `.env` sets SOVREL_IMAGE to this. The operator decides whether to keep it.
    pub sovrel_image: Option<String>,
    pub new_settings: Vec<NewSetting>,
    pub postgres_changes: bool,
}

#[derive(Debug, Default, Deserialize)]
pub struct Answers {
    /// Keep SOVREL_IMAGE. Needed when the plan names one.
    pub keep_sovrel_image: Option<bool>,
    /// Values for new required settings.
    #[serde(default)]
    pub values: BTreeMap<String, String>,
    /// Started by the update schedule rather than by a person. Only recorded.
    #[serde(skip)]
    pub auto: bool,
}

/// Service name to image, as Compose resolves it with this install's settings.
fn images(mut cmd: Command) -> Res<BTreeMap<String, String>> {
    let out = docker::capture(cmd.args(["config", "--format", "json"]))?;
    let v: serde_json::Value =
        serde_json::from_str(&out).map_err(|e| format!("can't read docker compose config: {e}"))?;
    let mut map = BTreeMap::new();
    if let Some(services) = v.get("services").and_then(|s| s.as_object()) {
        for (name, s) in services {
            if let Some(image) = s.get("image").and_then(|i| i.as_str()) {
                map.insert(name.clone(), image.to_string());
            }
        }
    }
    Ok(map)
}

pub fn plan(ctx: &Ctx) -> Res<Plan> {
    if !ctx.installed() {
        return Err("there's no install in this folder. Choose Install instead.".into());
    }
    let current = ctx
        .current_version()
        .ok_or("the docker-compose.yml here doesn't name a Sovrel release, so it can't be updated with the installer")?;
    let target = ctx
        .own_version()
        .ok_or("this installer image has no compose file")?;
    let cur = envfile::parse_version(&current).ok_or("can't read the current version")?;
    let tgt = envfile::parse_version(&target).ok_or("can't read this installer's version")?;
    let env = ctx.read(&ctx.env_file())?;
    let old_compose = ctx.read(&ctx.compose_file())?;
    let new_compose = ctx.read(&ctx.new_compose())?;
    let example = ctx.read(&ctx.example()).unwrap_or_default();

    let mut plan = Plan {
        current: current.clone(),
        target: target.clone(),
        up_to_date: tgt == cur,
        interrupted: false,
        blocked: None,
        changed: Vec::new(),
        sovrel_image: envfile::get(&env, "SOVREL_IMAGE").filter(|s| !s.trim().is_empty()),
        new_settings: Vec::new(),
        postgres_changes: false,
    };
    if ctx.is_git() {
        plan.blocked = Some("This folder is a git checkout. Keep updating it with git (git pull, then docker compose up -d --build), or move to the installer in a new folder (see Upgrading in the docs).".into());
        return Ok(plan);
    }
    if tgt < cur {
        plan.blocked = Some(format!(
            "This installer is {target}, older than the install ({current}). Run the newest one: ghcr.io/thrainkrilleve/sovrel-installer:latest (add --pull always to the docker run line)."
        ));
        return Ok(plan);
    }
    if plan.up_to_date {
        if let Some(last) = history::load(ctx).filter(|l| l.cut_off(&current)) {
            plan.up_to_date = false;
            plan.interrupted = true;
            plan.current = last.from;
            // Its settings are in place: they are written before the compose file.
            plan.sovrel_image = None;
            let old = images(ctx.compose_file_cmd(&history::previous_compose(ctx)));
            plan.changed = changes(&old.unwrap_or_default(), &images(ctx.compose()?)?);
        }
        return Ok(plan);
    }
    if let Some(step) = ctx.manual_step() {
        plan.blocked = Some(format!(
            "{target} needs a step by hand before it can be installed:\n\n{step}"
        ));
        return Ok(plan);
    }
    if let (Some(a), Some(b)) = (
        envfile::postgres_major(&old_compose),
        envfile::postgres_major(&new_compose),
    ) && a != b
    {
        plan.blocked = Some(format!(
            "{target} moves PostgreSQL from {a} to {b}. That needs a dump and restore, not an update. Follow the release notes."
        ));
        return Ok(plan);
    }
    if !ops::has_backup_key(&env) {
        plan.blocked = Some("Backups have no encryption key, and an update starts with a backup. Set up the backup key first.".into());
        return Ok(plan);
    }

    plan.new_settings = envfile::new_settings(&example, &env, &new_compose);
    let old = images(ctx.compose()?)?;
    let mut new_cmd = ctx.compose_file_cmd(&ctx.new_compose());
    for s in plan.new_settings.iter().filter(|s| s.required) {
        // Only so Compose can read the file; the real value is asked for before the update.
        new_cmd.env(&s.key, "x");
    }
    let new = images(new_cmd)?;
    plan.changed = changes(&old, &new);
    plan.postgres_changes = plan.changed.iter().any(|c| c.service == "postgres");
    Ok(plan)
}

/// The services whose image differs between two releases.
fn changes(old: &BTreeMap<String, String>, new: &BTreeMap<String, String>) -> Vec<Change> {
    new.iter()
        .filter(|(service, to)| old.get(*service) != Some(*to))
        .map(|(service, to)| Change {
            service: service.clone(),
            from: old.get(service).cloned().unwrap_or_default(),
            to: to.clone(),
        })
        .collect()
}

/// What to add to "already on this release" when not everything runs. The compose file alone
/// doesn't show that.
pub fn not_running(ctx: &Ctx) -> Option<String> {
    let services = ops::services(ctx).ok()?;
    let mut wrong: Vec<String> = services.iter().filter_map(ops::Service::problem).collect();
    if services.is_empty() {
        wrong.push("nothing is started".into());
    }
    (!wrong.is_empty()).then(|| {
        format!(
            "Not everything runs: {}. Start Sovrel with start.",
            wrong.join(", ")
        )
    })
}

/// `name:tag@sha256:…` → `name@sha256:…`, which is what cosign verifies.
fn by_digest(image: &str) -> Option<String> {
    let (name, digest) = image.split_once('@')?;
    let slash = name.rfind('/').unwrap_or(0);
    let repo = match name[slash..].find(':') {
        Some(i) => &name[..slash + i],
        None => name,
    };
    Some(format!("{repo}@{digest}"))
}

fn is_ours(image: &str) -> bool {
    #[cfg(feature = "test-signing")]
    if let Ok(prefix) = std::env::var("SOVREL_TEST_REGISTRY")
        && !prefix.is_empty()
        && image.starts_with(&prefix)
    {
        return true;
    }
    image.starts_with(OUR_IMAGES)
}

pub(crate) fn verify(image: &str, r: &dyn Report) -> Res<()> {
    let Some(pinned) = by_digest(image) else {
        return Err(format!(
            "{image} is not pinned by digest, so its signature can't be checked"
        ));
    };
    let mut c = Command::new("cosign");
    c.arg("verify");
    #[cfg(feature = "test-signing")]
    if let Ok(key) = std::env::var("SOVREL_TEST_COSIGN_KEY")
        && !key.is_empty()
    {
        c.args([
            "--key",
            &key,
            "--insecure-ignore-tlog=true",
            "--allow-insecure-registry",
        ]);
        c.arg(&pinned);
        docker::capture(&mut c).map_err(|e| format!("signature check failed for {pinned}: {e}"))?;
        r.ok(&format!("Signed: {pinned}"));
        return Ok(());
    }
    c.args([
        "--certificate-oidc-issuer",
        ISSUER,
        "--certificate-identity-regexp",
        IDENTITY,
    ]);
    c.arg(&pinned);
    docker::capture(&mut c).map_err(|e| format!("signature check failed for {pinned}: {e}"))?;
    r.ok(&format!("Signed by the Sovrel release workflow: {pinned}"));
    Ok(())
}

/// Checks the signature of every image of ours that `file` runs with this install's settings.
/// Official images (PostgreSQL) are only listed.
pub(crate) fn verify_compose(ctx: &Ctx, file: &std::path::Path, r: &dyn Report) -> Res<()> {
    for (service, image) in images(ctx.compose_file_cmd(file))? {
        if is_ours(&image) {
            verify(&image, r)?;
        } else {
            r.info(&format!("{service}: {image} (not a Sovrel release image)"));
        }
    }
    Ok(())
}

/// Count and highest version in `_sqlx_migrations`. A change means new migrations ran.
pub(crate) fn migrations(ctx: &Ctx) -> Res<String> {
    let out = docker::capture(ctx.compose()?.args([
        "exec",
        "-T",
        "postgres",
        "sh",
        "-c",
        "psql -X -U \"$POSTGRES_USER\" -d \"$POSTGRES_DB\" -tAc 'SELECT count(*), coalesce(max(version), 0) FROM _sqlx_migrations'",
    ]))?;
    Ok(out.trim().to_string())
}

/// A copy of the database taken just before the update, encrypted to a key made for this run
/// only. The key lives in memory-backed storage inside the installer container, so neither
/// the key nor a plaintext dump reaches the host's disk. Both are gone when the run ends.
struct RollbackCopy {
    key: PathBuf,
    file: PathBuf,
    migrations: String,
}

impl RollbackCopy {
    fn take(ctx: &Ctx, r: &dyn Report) -> Res<Self> {
        r.step("Taking a rollback copy of the database");
        let shm = PathBuf::from("/dev/shm");
        let dir = if shm.is_dir() {
            shm
        } else {
            std::env::temp_dir()
        };
        let key = dir.join(format!("sovrel-rollback-{}.key", std::process::id()));
        let out = docker::capture(&mut Command::new("age-keygen"))?;
        let recipient = out
            .lines()
            .find_map(|l| l.strip_prefix("# public key: "))
            .ok_or("age-keygen made no key")?
            .trim()
            .to_string();
        std::fs::write(&key, &out).map_err(|e| format!("can't keep the rollback key: {e}"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&key, std::fs::Permissions::from_mode(0o600));
        }
        let file =
            std::env::temp_dir().join(format!("sovrel-rollback-{}.dump.age", std::process::id()));
        let copy = RollbackCopy {
            key,
            file,
            migrations: migrations(ctx)?,
        };
        docker::pipe(
            ctx.compose()?.args([
                "exec",
                "-T",
                "postgres",
                "sh",
                "-c",
                "pg_dump -U \"$POSTGRES_USER\" -Fc \"$POSTGRES_DB\"",
            ]),
            Command::new("age")
                .args(["-r", &recipient, "-o"])
                .arg(&copy.file),
        )?;
        let size = std::fs::metadata(&copy.file).map(|m| m.len()).unwrap_or(0);
        if size < 64 {
            return Err("the rollback copy came out empty".into());
        }
        r.ok(&format!(
            "Rollback copy taken ({} MB).",
            size.div_ceil(1_000_000)
        ));
        Ok(copy)
    }

    /// Puts the database back as it was before the update.
    fn restore(&self, ctx: &Ctx, r: &dyn Report) -> Res<()> {
        r.step("Putting the database back");
        docker::run(ctx.compose()?.args(["stop", "sovrel"]), r)?;
        docker::run(
            ctx.compose()?.args([
                "exec",
                "-T",
                "postgres",
                "sh",
                "-c",
                "dropdb -U \"$POSTGRES_USER\" --force --if-exists \"$POSTGRES_DB\"",
            ]),
            r,
        )?;
        docker::pipe(
            Command::new("age")
                .arg("-d")
                .arg("-i")
                .arg(&self.key)
                .arg(&self.file),
            ctx.compose()?.args([
                "exec",
                "-T",
                "postgres",
                "sh",
                "-c",
                "pg_restore -U \"$POSTGRES_USER\" --create -d postgres",
            ]),
        )?;
        r.ok("Database restored from the rollback copy.");
        Ok(())
    }
}

impl Drop for RollbackCopy {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.key);
        let _ = std::fs::remove_file(&self.file);
    }
}

#[derive(Debug, Serialize)]
pub struct Outcome {
    pub from: String,
    pub to: String,
    pub updated: bool,
    pub rolled_back: bool,
    pub recreated: Vec<String>,
    pub message: String,
}

pub fn run(ctx: &Ctx, plan: &Plan, answers: &Answers, r: &dyn Report) -> Res<Outcome> {
    if let Some(why) = &plan.blocked {
        return Err(why.clone());
    }
    let mut outcome = Outcome {
        from: plan.current.clone(),
        to: plan.target.clone(),
        updated: false,
        rolled_back: false,
        recreated: plan.changed.iter().map(|c| c.service.clone()).collect(),
        message: String::new(),
    };
    if plan.up_to_date {
        outcome.message = format!("Already on {}.", plan.target);
        r.ok(&outcome.message);
        return Ok(outcome);
    }
    if plan.interrupted {
        return finish(ctx, plan, outcome, r);
    }
    if plan.sovrel_image.is_some() && answers.keep_sovrel_image.is_none() {
        return Err("decide whether to keep SOVREL_IMAGE first".into());
    }
    for s in plan.new_settings.iter().filter(|s| s.required) {
        if answers
            .values
            .get(&s.key)
            .is_none_or(|v| v.trim().is_empty())
        {
            return Err(format!("{} needs a value before the update", s.key));
        }
    }

    r.step(&format!("Checking {} → {}", plan.current, plan.target));
    for c in &plan.changed {
        if is_ours(&c.to) {
            verify(&c.to, r)?;
        } else {
            r.info(&format!("{}: {} (official image)", c.service, c.to));
        }
    }

    r.step("Downloading the new images");
    let mut pull = ctx.compose_file_cmd(&ctx.new_compose());
    for (k, v) in &answers.values {
        pull.env(k, v);
    }
    if let Ok(dir) = ctx.backup_dir() {
        pull.env("BACKUP_DIR", dir);
    }
    docker::run(pull.args(["pull", "--quiet", "--policy", "missing"]), r)?;

    let backup = ops::backup_now_named(ctx, r)?;
    let copy = RollbackCopy::take(ctx, r)?;
    let old_env = ctx.read(&ctx.env_file())?;
    let old_compose = ctx.read(&ctx.compose_file())?;

    let mut rec = history::LastUpdate {
        from: plan.current.clone(),
        to: plan.target.clone(),
        by: if answers.auto { "auto" } else { "hand" }.into(),
        recreated: outcome.recreated.clone(),
        backup,
        migrations_before: copy.migrations.clone(),
        result: history::STARTED.into(),
        at: history::now_utc(),
        ..Default::default()
    };
    // Kept before anything changes, so a run that is cut off can be finished or undone.
    if let Err(e) = history::keep_previous(ctx, &old_env, &old_compose) {
        r.warn(&format!(
            "couldn't keep {}'s files, so rollback won't be able to undo this update: {e}",
            plan.current
        ));
    }
    history::save(ctx, &rec, r);
    match apply(ctx, plan, answers, r) {
        Ok(()) => {
            outcome.updated = true;
            outcome.message = format!("Sovrel is on {} and healthy.", plan.target);
            r.ok(&outcome.message);
            rec.result = "updated".into();
            rec.migrations_after = migrations(ctx).unwrap_or_default();
        }
        Err(e) => {
            r.error(&format!("The update failed: {e}"));
            r.step("Rolling back");
            docker::write_file(ctx, &ctx.env_file(), &old_env, true)?;
            docker::write_file(ctx, &ctx.compose_file(), &old_compose, false)?;
            r.ok(&format!(
                "docker-compose.yml and .env are back to {}.",
                plan.current
            ));
            let changed_db = migrations(ctx)
                .map(|m| m != copy.migrations)
                .unwrap_or(true);
            if changed_db {
                copy.restore(ctx, r)?;
            } else {
                r.info("No database changes ran, so the database stays as it is.");
            }
            ops::up(ctx, 300, r)
                .map_err(|e2| format!("the rollback could not start {} either: {e2}. The backup taken before the update is in the backup folder.", plan.current))?;
            outcome.rolled_back = true;
            outcome.message = format!(
                "The update to {} failed and Sovrel is back on {}. Nothing was lost: the database is as it was just before the update. ({e})",
                plan.target, plan.current
            );
            r.warn(&outcome.message);
            rec.result = history::ROLLED_BACK.into();
            rec.migrations_after = rec.migrations_before.clone();
            rec.message = e;
        }
    }
    drop(copy);
    rec.at = history::now_utc();
    history::save(ctx, &rec, r);
    record(ctx, &outcome, rec.by == "auto", r);
    Ok(outcome)
}

/// Finishes an update that was cut off after the files moved to the new release: the same start
/// and health check. Its backup and the old release's files are kept from the first run, so
/// `rollback` can still undo it. The rollback copy is gone, so a failure here changes nothing back
/// by itself.
fn finish(ctx: &Ctx, plan: &Plan, mut outcome: Outcome, r: &dyn Report) -> Res<Outcome> {
    let mut rec = history::load(ctx).ok_or("the record of the interrupted update is gone")?;
    r.step(&format!(
        "Finishing the update {} → {}, which was interrupted",
        rec.from, rec.to
    ));
    verify_compose(ctx, &ctx.compose_file(), r)?;
    docker::run(
        ctx.compose()?
            .args(["pull", "--quiet", "--policy", "missing"]),
        r,
    )?;
    start_release(ctx, r).map_err(|e| {
        format!(
            "the update to {} couldn't be finished: {e}. Run update to try again, or rollback to go back to {}.",
            plan.target, rec.from
        )
    })?;
    outcome.updated = true;
    outcome.recreated = rec.recreated.clone();
    outcome.message = format!("Sovrel is on {} and healthy.", plan.target);
    r.ok(&outcome.message);
    rec.result = "updated".into();
    rec.migrations_after = migrations(ctx).unwrap_or_default();
    rec.at = history::now_utc();
    history::save(ctx, &rec, r);
    record(ctx, &outcome, rec.by == "auto", r);
    Ok(outcome)
}

/// Moves the compose file and `.env` to the new release with the shell installer, then
/// starts it. Any error here rolls back.
fn apply(ctx: &Ctx, plan: &Plan, answers: &Answers, r: &dyn Report) -> Res<()> {
    r.step(&format!(
        "Moving docker-compose.yml and .env to {}",
        plan.target
    ));
    let mut c = Command::new("sh");
    c.arg(ctx.script()).arg("upgrade");
    c.env("MAKE_BACKUP_KEY", "no");
    if let Some(keep) = answers.keep_sovrel_image {
        c.env("KEEP_SOVREL_IMAGE", if keep { "yes" } else { "no" });
    }
    for (k, v) in &answers.values {
        c.env(k, v);
    }
    docker::run(&mut c, r)?;

    if plan.postgres_changes {
        r.step("Restarting PostgreSQL on its new image");
        docker::run(
            ctx.compose()?
                .args(["up", "-d", "--wait", "--wait-timeout", "180", "postgres"]),
            r,
        )?;
    }
    start_release(ctx, r)
}

/// Runs the migrations, starts the release the compose file names, and checks its health.
fn start_release(ctx: &Ctx, r: &dyn Report) -> Res<()> {
    r.step(
        "Migrating the database and starting the new release (only changed services are recreated)",
    );
    ops::up(ctx, 300, r)?;
    let unhealthy: Vec<String> = ops::services(ctx)?
        .iter()
        .filter_map(ops::Service::problem)
        .collect();
    if !unhealthy.is_empty() {
        return Err(format!(
            "not healthy after the update: {}",
            unhealthy.join(", ")
        ));
    }
    Ok(())
}

/// Appends the outcome to updates.log in the install folder, and tells the operations Discord
/// webhook when one is set.
fn record(ctx: &Ctx, o: &Outcome, auto: bool, r: &dyn Report) {
    let result = if o.updated {
        "updated"
    } else if o.rolled_back {
        "rolled back"
    } else {
        "unchanged"
    };
    let line = format!(
        "{} -> {}: {result} (services: {})",
        o.from,
        o.to,
        if o.recreated.is_empty() {
            "none".to_string()
        } else {
            o.recreated.join(", ")
        }
    );
    ops::append_log(ctx, "updates.log", &line, r);
    let message = if o.updated {
        format!(
            "Sovrel updated from {} to {}. Recreated: {}.",
            o.from,
            o.to,
            o.recreated.join(", ")
        )
    } else {
        format!(
            "Sovrel update to {} failed and was rolled back to {}. Run the installer's Status to check. {}{}",
            o.to,
            o.from,
            o.message,
            if auto {
                format!(" {}", history::NOT_AGAIN)
            } else {
                String::new()
            }
        )
    };
    ops::notify(ctx, &message, r);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digest_form() {
        assert_eq!(
            by_digest("ghcr.io/thrainkrilleve/sovrel:v0.7.0@sha256:abc").as_deref(),
            Some("ghcr.io/thrainkrilleve/sovrel@sha256:abc")
        );
        assert_eq!(
            by_digest("localhost:5000/sovrel:v1@sha256:abc").as_deref(),
            Some("localhost:5000/sovrel@sha256:abc")
        );
        assert_eq!(
            by_digest("localhost:5000/sovrel@sha256:abc").as_deref(),
            Some("localhost:5000/sovrel@sha256:abc")
        );
        assert_eq!(by_digest("postgres:18.7-alpine"), None);
    }
}

#[cfg(test)]
mod signer_identity {
    use super::IDENTITY;

    const WORKFLOW: &str = "https://github.com/Thrainkrilleve/Sovrel/.github/workflows/release.yml";

    fn accepted(identity: &str) -> bool {
        // cosign matches with Go's RE2; this pattern means the same in the regex crate.
        regex::Regex::new(IDENTITY).unwrap().is_match(identity)
    }

    #[test]
    fn release_button_and_tags() {
        assert!(accepted(&format!("{WORKFLOW}@refs/heads/main")));
        assert!(accepted(&format!("{WORKFLOW}@refs/tags/v0.6.8")));
        assert!(accepted(&format!("{WORKFLOW}@refs/tags/v1.0.0-rc.1")));
    }

    #[test]
    fn other_refs_repos_and_workflows() {
        for refused in [
            format!("{WORKFLOW}@refs/heads/feature"),
            format!("{WORKFLOW}@refs/heads/main-old"),
            format!("{WORKFLOW}@refs/heads/mainx"),
            format!("{WORKFLOW}@refs/tags/latest"),
            format!("{WORKFLOW}@refs/tags/v0.6.8/x"),
            format!("{WORKFLOW}@refs/pull/1/merge"),
            "https://github.com/someone/Sovrel/.github/workflows/release.yml@refs/heads/main"
                .into(),
            "https://github.com/Thrainkrilleve/Sovrel/.github/workflows/ci.yml@refs/heads/main"
                .into(),
            format!("x{WORKFLOW}@refs/heads/main"),
        ] {
            assert!(!accepted(&refused), "{refused}");
        }
    }
}
