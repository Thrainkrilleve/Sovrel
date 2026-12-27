// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! The backup job: `pg_dump`, a read-back check, `age` to the recipient, the off-site copy,
//! retention, the status row and the Discord notice. Same files, names, log lines and
//! refusals as `docker/backup/backup.sh` before it.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime};

use chrono::Utc;

use crate::plan::{self, one_line};
use crate::settings::{self, Env, Mode, Offsite, Settings};
use crate::status::{self, Outcome};
use crate::{notify, s3};

/// A run that failed. Why is already in the log, the status row and the Discord notice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Failed;

pub fn log(msg: &str) {
    println!("{} backup: {msg}", Utc::now().format("%Y-%m-%dT%H:%M:%SZ"));
    let _ = std::io::stdout().flush();
}

/// The whole job's context: settings and the environment they came from.
pub struct Job<'a> {
    pub s: Settings,
    pub env: Env<'a>,
}

fn read_file(p: &Path) -> Option<String> {
    std::fs::read_to_string(p).ok()
}

fn mark(s: &Settings, state: &str) {
    let _ = std::fs::write(s.health_file(), format!("{state}\n"));
}

fn age_cmd() -> Command {
    let mut c = Command::new("age");
    // age 1.4 still encrypts to a legacy X25519 recipient unless this is set. Backups are kept
    // for years, so only the post-quantum hybrid recipient (age1pq1...) is accepted.
    c.env("AGE_PQC_REQUIRED", "YES");
    c
}

/// age's error text, one line, with a secret key withheld.
fn age_detail(stderr: &[u8]) -> String {
    let t = String::from_utf8_lossy(stderr);
    if t.contains("AGE-SECRET-KEY-") {
        "details withheld".into()
    } else {
        one_line(&t)
            .chars()
            .take(200)
            .collect::<String>()
            .trim()
            .to_string()
    }
}

/// Rejects a recipient age itself won't encrypt to, before `pg_dump` runs.
fn probe(s: &Settings, recipient: &str) -> Result<(), String> {
    let out = s.state.join("sovrel-age-probe.age");
    let child = age_cmd()
        .arg("-r")
        .arg(recipient)
        .arg("-o")
        .arg(&out)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn();
    let mut child = match child {
        Ok(c) => c,
        Err(_) => {
            return Err("age is not installed in the backup image. Rebuild it: docker compose up -d --build backup. No plaintext dump was written.".into());
        }
    };
    if let Some(mut i) = child.stdin.take() {
        let _ = i.write_all(b"x");
    }
    let res = child.wait_with_output();
    let _ = std::fs::remove_file(&out);
    match res {
        Ok(o) if o.status.success() => Ok(()),
        Ok(o) => {
            let d = age_detail(&o.stderr);
            Err(if d == "details withheld" {
                "the age recipient was rejected (details withheld). No plaintext dump was written."
                    .into()
            } else {
                format!("the age recipient was rejected ({d}). No plaintext dump was written.")
            })
        }
        Err(e) => Err(format!("age failed: {e}. No plaintext dump was written.")),
    }
}

/// A lock in the state folder, so two runs (the daily one and `now`) never overlap.
pub struct Lock(PathBuf);

impl Lock {
    pub fn take(s: &Settings) -> Option<Self> {
        let dir = s.lock_dir();
        for _ in 0..2 {
            if std::fs::create_dir(&dir).is_ok() {
                let _ = std::fs::write(dir.join("pid"), std::process::id().to_string());
                return Some(Lock(dir));
            }
            let pid = std::fs::read_to_string(dir.join("pid")).unwrap_or_default();
            if pid.trim().parse::<u32>().is_ok_and(alive) {
                break;
            }
            let _ = std::fs::remove_dir_all(&dir);
        }
        log("another backup is already running");
        None
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn alive(pid: u32) -> bool {
    #[cfg(unix)]
    {
        let Ok(p) = libc::pid_t::try_from(pid) else {
            return false;
        };
        // SAFETY: signal 0 only checks that the process exists.
        let r = unsafe { libc::kill(p, 0) };
        r == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
    }
    #[cfg(windows)]
    {
        sovrel_winsvc::process_alive(pid)
    }
}

/// Files in the backup folder with their age in seconds.
fn files(dir: &Path) -> Vec<(String, u64)> {
    let now = SystemTime::now();
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    rd.filter_map(Result::ok)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| {
            let age = e
                .metadata()
                .ok()?
                .modified()
                .ok()
                .and_then(|m| now.duration_since(m).ok())
                .map_or(0, |d| d.as_secs());
            Some((e.file_name().to_string_lossy().into_owned(), age))
        })
        .collect()
}

/// Local retention, plus leftovers of a run that was killed mid-dump.
pub fn prune(s: &Settings) {
    let all = files(&s.dir);
    for name in plan::local_prune(&all, s.keep_days) {
        if std::fs::remove_file(s.dir.join(&name)).is_ok() {
            log(&format!("deleted {name} (older than {} days)", s.keep_days));
        }
    }
    for (name, age) in &all {
        if name.starts_with(".sovrel-") && name.ends_with(".partial") && *age > 86_400 {
            let _ = std::fs::remove_file(s.dir.join(name));
        }
    }
}

pub fn health(s: &Settings) -> Result<(), String> {
    let m = std::fs::read_to_string(s.health_file()).ok();
    let ages: Vec<u64> = files(&s.dir)
        .into_iter()
        .filter(|(n, _)| plan::is_daily(n))
        .map(|(_, a)| a)
        .collect();
    plan::health(m.as_deref(), &ages)
}

fn recent_daily(s: &Settings) -> bool {
    files(&s.dir)
        .iter()
        .any(|(n, a)| plan::is_daily(n) && *a < 86_400)
}

/// Waits up to two minutes for the database.
pub fn wait_for_db() -> bool {
    for _ in 0..60 {
        if Command::new("pg_isready")
            .arg("-q")
            .status()
            .is_ok_and(|s| s.success())
        {
            return true;
        }
        std::thread::sleep(Duration::from_secs(2));
    }
    log("database not reachable");
    false
}

/// True once Sovrel's tables are there and no migration has finished in the last 10 seconds.
/// Both containers start together on a new install, and a dump taken before the tables exist
/// is empty but would count as that day's backup.
fn migrated() -> bool {
    Command::new("psql")
        .args([
            "-X",
            "-tAc",
            "SELECT count(*) > 0 AND bool_and(installed_on < now() - interval '10 seconds') \
             FROM _sqlx_migrations",
        ])
        .stderr(Stdio::null())
        .output()
        .is_ok_and(|o| o.status.success() && o.stdout.trim_ascii() == b"t")
}

/// Waits up to five minutes for `migrated`.
fn wait_for_tables() -> bool {
    for i in 0..150 {
        if migrated() {
            return true;
        }
        if i == 0 {
            log("waiting for Sovrel's tables before the first backup");
        }
        std::thread::sleep(Duration::from_secs(2));
    }
    log("the database has no Sovrel tables yet, so there is nothing to back up");
    false
}

impl Job<'_> {
    fn hook(&self) -> Option<String> {
        (self.env)("OPS_DISCORD_WEBHOOK")
    }

    async fn notify(&self, text: &str) {
        notify::send(self.hook().as_deref(), text, &log).await;
    }

    fn record(&self, o: &Outcome) {
        mark(&self.s, if o.ok { "ok" } else { "failed" });
        if !status::record(o, self.s.keep_days, self.s.hour, &self.s.dir) {
            log("could not record the result in the database");
        }
    }

    async fn fail(&self, reason: &str) -> Result<(), Failed> {
        let reason = one_line(reason);
        log(&reason);
        self.record(&Outcome {
            ok: false,
            file: String::new(),
            bytes: 0,
            reason: reason.clone(),
            encrypted: false,
            offsite: "skipped",
            offsite_reason: String::new(),
        });
        self.notify(&format!("Sovrel backup failed: {reason}"))
            .await;
        Err(Failed)
    }

    pub fn mode(&self) -> Mode {
        settings::mode(self.env, &read_file)
    }
    pub fn offsite(&self) -> Offsite {
        settings::offsite(self.env, self.s.keep_days)
    }

    /// One backup, under the lock.
    pub async fn backup(&self) -> Result<(), Failed> {
        let Some(_lock) = Lock::take(&self.s) else {
            return Err(Failed);
        };
        self.backup_inner().await
    }

    async fn backup_inner(&self) -> Result<(), Failed> {
        let mut mode = self.mode();
        if let Mode::Encrypt(r) = &mode
            && let Err(why) = probe(&self.s, r)
        {
            mode = Mode::Refuse(why);
        }
        let off = self.offsite();
        let recipient = match &mode {
            Mode::Refuse(why) => return self.fail(why).await,
            Mode::Plain => {
                log(
                    "WARNING: writing a plaintext backup because BACKUP_ALLOW_PLAINTEXT=1. Do not use this on a production install.",
                );
                None
            }
            Mode::Encrypt(r) => Some(r.clone()),
        };
        let now = Utc::now();
        let stamp = now.format("%Y-%m-%dT%H%M%SZ").to_string();
        let name = plan::daily_name(now, recipient.is_some());
        let dir = &self.s.dir;
        let part = dir.join(format!(".sovrel-{stamp}.partial"));
        let enc = dir.join(format!(".sovrel-{stamp}.age.partial"));
        let gone = |p: &Path| {
            let _ = std::fs::remove_file(p);
        };
        if std::fs::OpenOptions::new()
            .create(true)
            .truncate(true)
            .write(true)
            .open(&part)
            .is_err()
        {
            return self
                .fail(&format!(
                    "can't write to {} (check the folder's owner and BACKUP_DIR)",
                    dir.display()
                ))
                .await;
        }
        log(&format!("starting {name}"));
        let dumped = Command::new("pg_dump")
            .arg("-Fc")
            .arg("-f")
            .arg(&part)
            .status()
            .is_ok_and(|s| s.success());
        if !dumped {
            gone(&part);
            return self.fail("pg_dump failed").await;
        }
        let readable = Command::new("pg_restore")
            .arg("--list")
            .arg(&part)
            .stdout(Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        if !readable {
            gone(&part);
            return self.fail("the dump could not be read back").await;
        }
        let fin = dir.join(&name);
        let encrypted = recipient.is_some();
        if let Some(r) = &recipient {
            let out = age_cmd()
                .arg("-r")
                .arg(r)
                .arg("-o")
                .arg(&enc)
                .arg(&part)
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .output();
            gone(&part);
            match out {
                Ok(o) if o.status.success() => {}
                Ok(o) => {
                    gone(&enc);
                    return self
                        .fail(&format!(
                            "age encryption failed ({})",
                            age_detail(&o.stderr)
                        ))
                        .await;
                }
                Err(e) => {
                    gone(&enc);
                    return self.fail(&format!("age encryption failed ({e})")).await;
                }
            }
            let mut magic = [0u8; 19];
            let is_age = std::fs::File::open(&enc)
                .and_then(|mut f| std::io::Read::read_exact(&mut f, &mut magic))
                .is_ok()
                && &magic == b"age-encryption.org/";
            if !is_age {
                gone(&enc);
                return self.fail("the encrypted file is not an age file").await;
            }
            if std::fs::rename(&enc, &fin).is_err() {
                gone(&enc);
                return self
                    .fail("could not move the encrypted backup into place")
                    .await;
            }
        } else if std::fs::rename(&part, &fin).is_err() {
            gone(&part);
            return self.fail("could not move the backup into place").await;
        }
        let bytes = std::fs::metadata(&fin).map(|m| m.len()).unwrap_or(0);
        log(&format!("local file {name} ({bytes} bytes)"));
        prune(&self.s);

        let (offsite, off_reason) = self.copy_offsite(&off, &fin, &name, encrypted).await;
        self.record(&Outcome {
            ok: true,
            file: name.clone(),
            bytes,
            reason: String::new(),
            encrypted,
            offsite,
            offsite_reason: off_reason.clone(),
        });
        let text = if offsite == "failed" {
            format!(
                "Sovrel backup: local file {name} is saved ({bytes} bytes) but the off-site copy failed: {off_reason}"
            )
        } else if !off_reason.is_empty() {
            format!(
                "Sovrel backup: encrypted {name} was copied off-site ({bytes} bytes), but remote retention failed. Local backups were kept."
            )
        } else if !encrypted {
            format!(
                "Sovrel backup: wrote plaintext {name} ({bytes} bytes). BACKUP_ALLOW_PLAINTEXT=1 is set. This is not for a production install."
            )
        } else if offsite == "ok" {
            format!("Sovrel backup: wrote encrypted {name} ({bytes} bytes) and copied it off-site.")
        } else {
            format!(
                "Sovrel backup: wrote encrypted {name} ({bytes} bytes). Off-site copy is not configured."
            )
        };
        self.notify(&text).await;
        log(&format!("done {name}"));
        Ok(())
    }

    /// The off-site copy and remote retention: (state, reason).
    async fn copy_offsite(
        &self,
        off: &Offsite,
        file: &Path,
        name: &str,
        encrypted: bool,
    ) -> (&'static str, String) {
        let cfg = match off {
            Offsite::Off => return ("off", String::new()),
            Offsite::Invalid(why) => {
                log(&format!("off-site copy not done: {why}"));
                return ("failed", why.clone());
            }
            Offsite::Ready(_) if !encrypted => {
                let why = "refusing to upload a plaintext backup";
                log(&format!("off-site copy not done: {why}"));
                return ("failed", why.into());
            }
            Offsite::Ready(cfg) => cfg.as_ref(),
        };
        let store = match s3::Store::new(cfg) {
            Ok(s) => s,
            Err(e) => return ("failed", format!("upload failed: {e}")),
        };
        if let Err(e) = store.put(file, name).await {
            log("off-site copy failed; the local backup was kept");
            return ("failed", format!("upload failed: {e}"));
        }
        log("off-site copy stored");
        if let Err(e) = self.remote_prune(&store, cfg).await {
            log("off-site retention failed; the local backup was kept");
            return (
                "ok",
                format!("the copy was stored, but remote retention failed: {e}"),
            );
        }
        ("ok", String::new())
    }

    async fn remote_prune(&self, store: &s3::Store, cfg: &settings::S3) -> Result<(), String> {
        let names = store.list().await?;
        for name in plan::remote_prune(&names, Utc::now(), cfg.keep_days, cfg.keep_count) {
            store.delete(&name).await?;
            log(&format!("deleted remote {name}"));
        }
        Ok(())
    }

    /// Downloads one encrypted backup from the object store into the backup folder.
    pub async fn fetch(&self, name: &str) -> Result<(), String> {
        if !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
        {
            return Err("fetch: the name may contain only letters, digits, and . _ -".into());
        }
        if !name.ends_with(".dump.age") {
            return Err(
                "fetch only downloads an encrypted backup (a name ending in .dump.age)".into(),
            );
        }
        let cfg = match self.offsite() {
            Offsite::Ready(c) => *c,
            Offsite::Invalid(why) => {
                return Err(format!("fetch: object store is not configured ({why})"));
            }
            Offsite::Off => return Err("fetch: object store is not configured".into()),
        };
        let fin = self.s.dir.join(name);
        if fin.exists() {
            return Err(format!("fetch: {name} is already in the backup folder"));
        }
        let part = self.s.dir.join(".sovrel-fetch.partial");
        let _ = std::fs::remove_file(&part);
        let store = s3::Store::new(&cfg)?;
        if let Err(e) = store.get(name, &part).await {
            let _ = std::fs::remove_file(&part);
            return Err(format!("fetch failed: {e}"));
        }
        std::fs::rename(&part, &fin).map_err(|e| format!("fetch: {e}"))?;
        log(&format!("downloaded {name}"));
        Ok(())
    }

    /// Runs forever: a backup at the hour every day, once at start when the newest daily
    /// backup is over a day old, and after a failure again: soon the first time, then
    /// every hour until one works.
    pub async fn daemon(&self) -> ! {
        let mode = self.mode();
        let off = self.offsite();
        log(&format!(
            "daily at {:02}:00 UTC into {}, kept {} days; encryption: {}; off-site: {}",
            self.s.hour,
            self.s.dir.display(),
            self.s.keep_days,
            mode.name(),
            off.name()
        ));
        if let Mode::Refuse(why) = &mode {
            log(why);
            mark(&self.s, "refuse");
        } else {
            mark(&self.s, "ok");
        }
        if let Offsite::Invalid(why) = &off {
            log(why);
        }
        let mut failures = 0;
        if !recent_daily(&self.s)
            && !(wait_for_db() && wait_for_tables() && self.backup().await.is_ok())
        {
            failures = 1;
        }
        loop {
            let wait = if failures > 0 {
                plan::retry_after(failures)
            } else {
                let now = SystemTime::now()
                    .duration_since(SystemTime::UNIX_EPOCH)
                    .map_or(0, |d| d.as_secs());
                plan::until_next(now, self.s.hour)
            };
            tokio::time::sleep(Duration::from_secs(wait)).await;
            if wait_for_db() && wait_for_tables() && self.backup().await.is_ok() {
                failures = 0;
            } else {
                failures += 1;
            }
        }
    }
}

/// One backup in the folder, for `list`.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Entry {
    pub name: String,
    pub bytes: u64,
    pub encrypted: bool,
    pub daily: bool,
    pub age_seconds: u64,
}

/// The backups in the folder, newest first: daily ones and any other `.dump` or `.dump.age`.
pub fn list(s: &Settings) -> Vec<Entry> {
    let mut v: Vec<Entry> = files(&s.dir)
        .into_iter()
        .filter(|(n, _)| !n.starts_with('.') && (n.ends_with(".dump") || n.ends_with(".dump.age")))
        .map(|(name, age)| Entry {
            bytes: std::fs::metadata(s.dir.join(&name)).map_or(0, |m| m.len()),
            encrypted: name.ends_with(".age"),
            daily: plan::is_daily(&name),
            age_seconds: age,
            name,
        })
        .collect();
    v.sort_by_key(|e| e.age_seconds);
    v
}

/// Copies one backup, as it is, into `folder`. An existing file is never overwritten, and the
/// copy must match the original byte for byte.
pub fn export(s: &Settings, name: &str, folder: &Path) -> Result<PathBuf, String> {
    if name.contains(['/', '\\']) || name.starts_with('.') || list(s).iter().all(|e| e.name != name)
    {
        return Err(format!(
            "there's no backup named {name} in the backup folder"
        ));
    }
    std::fs::create_dir_all(folder).map_err(|e| format!("can't make {}: {e}", folder.display()))?;
    let to = folder.join(name);
    let from = s.dir.join(name);
    let mut src = std::fs::File::open(&from).map_err(|e| format!("can't read {name}: {e}"))?;
    let mut dst = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&to)
        .map_err(|e| format!("can't write {}: {e}", to.display()))?;
    let copied = std::io::copy(&mut src, &mut dst).and_then(|_| dst.sync_all());
    let same = copied.is_ok() && same_bytes(&from, &to).unwrap_or(false);
    if !same {
        let _ = std::fs::remove_file(&to);
        return Err(format!(
            "the copy of {name} didn't match the original; nothing was kept"
        ));
    }
    Ok(to)
}

fn same_bytes(a: &Path, b: &Path) -> std::io::Result<bool> {
    use std::io::Read;
    let (mut a, mut b) = (std::fs::File::open(a)?, std::fs::File::open(b)?);
    let (mut x, mut y) = (vec![0u8; 1 << 16], vec![0u8; 1 << 16]);
    loop {
        let n = a.read(&mut x)?;
        let mut got = 0;
        while got < n {
            let m = b.read(&mut y[got..n])?;
            if m == 0 {
                return Ok(false);
            }
            got += m;
        }
        if x[..n] != y[..n] {
            return Ok(false);
        }
        if n == 0 {
            return Ok(b.read(&mut y[..1])? == 0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(dir: &Path) -> Settings {
        Settings {
            dir: dir.to_path_buf(),
            state: dir.to_path_buf(),
            hour: 3,
            keep_days: 14,
        }
    }

    fn tmp(name: &str) -> PathBuf {
        let d =
            std::env::temp_dir().join(format!("sovrel-backup-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn list_and_export() {
        let d = tmp("export");
        let s = settings(&d);
        std::fs::write(
            d.join("sovrel-2026-12-13T030000Z.dump.age"),
            b"age-encryption.org/v1 x",
        )
        .unwrap();
        std::fs::write(d.join("sovrel-kept-copy.dump"), b"plain").unwrap();
        std::fs::write(d.join(".sovrel-x.partial"), b"p").unwrap();
        std::fs::write(d.join("notes.txt"), b"n").unwrap();
        let l = list(&s);
        assert_eq!(l.len(), 2);
        assert!(l.iter().any(|e| e.daily && e.encrypted));
        let out = d.join("out");
        let to = export(&s, "sovrel-2026-12-13T030000Z.dump.age", &out).unwrap();
        assert_eq!(std::fs::read(&to).unwrap(), b"age-encryption.org/v1 x");
        // Never over an existing file, never outside the list.
        assert!(export(&s, "sovrel-2026-12-13T030000Z.dump.age", &out).is_err());
        assert!(export(&s, "notes.txt", &out).is_err());
        assert!(export(&s, "../x.dump", &out).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn lock_is_exclusive() {
        let d = tmp("lock");
        let s = settings(&d);
        let a = Lock::take(&s).unwrap();
        #[cfg(unix)]
        assert!(Lock::take(&s).is_none());
        drop(a);
        assert!(Lock::take(&s).is_some());
        // A lock left by a process that's gone is taken over.
        std::fs::create_dir_all(s.lock_dir()).unwrap();
        std::fs::write(s.lock_dir().join("pid"), "999999999").unwrap();
        assert!(Lock::take(&s).is_some());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn health_from_files() {
        let d = tmp("health");
        let s = settings(&d);
        assert!(health(&s).is_ok());
        mark(&s, "refuse");
        assert!(health(&s).is_err());
        mark(&s, "ok");
        std::fs::write(d.join("sovrel-2026-12-13T030000Z.dump.age"), b"x").unwrap();
        assert!(health(&s).is_ok());
        assert!(recent_daily(&s));
        let _ = std::fs::remove_dir_all(&d);
    }
}
