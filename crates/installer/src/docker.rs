// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! The install folder and the `docker` commands that act on it.
//!
//! The installer runs in a container with the install folder at `/work` and the host's Docker
//! socket mounted. Compose inside the container resolves relative paths against `/work`, but
//! the host's Docker mounts host paths. So every relative path a service mounts (only
//! `BACKUP_DIR` in the release compose file) is turned into the folder's path on the host.
//! On Docker Desktop for Windows that is a Windows path such as `C:\Sovrel\backups`, which
//! Docker Desktop accepts as it is.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;

use crate::envfile;
use crate::report::Report;

pub type Res<T> = Result<T, String>;

pub struct Ctx {
    /// The install folder, mounted from the host.
    pub work: PathBuf,
    /// What this installer image carries: the release's compose file and `.env.example`.
    pub share: PathBuf,
    host_dir: OnceLock<Res<String>>,
}

impl Default for Ctx {
    fn default() -> Self {
        Self::new()
    }
}

impl Ctx {
    pub fn new() -> Self {
        let var = |k: &str, d: &str| {
            std::env::var(k)
                .ok()
                .filter(|v| !v.is_empty())
                .unwrap_or_else(|| d.to_string())
        };
        Ctx {
            work: PathBuf::from(var("SOVREL_WORK", "/work")),
            share: PathBuf::from(var("SOVREL_SHARE", "/opt/sovrel")),
            host_dir: OnceLock::new(),
        }
    }

    pub fn env_file(&self) -> PathBuf {
        self.work.join(".env")
    }
    pub fn compose_file(&self) -> PathBuf {
        self.work.join("docker-compose.yml")
    }
    /// This release's compose file, pinned by digest.
    pub fn new_compose(&self) -> PathBuf {
        self.share.join("docker-compose.yml")
    }
    pub fn example(&self) -> PathBuf {
        self.share.join(".env.example")
    }
    /// Text that stops an update and says what to do by hand, when a release needs it.
    pub fn manual_step(&self) -> Option<String> {
        std::fs::read_to_string(self.share.join("manual-step.txt"))
            .ok()
            .map(|s| {
                s.lines()
                    .filter(|l| !l.starts_with('#'))
                    .collect::<Vec<_>>()
                    .join("\n")
                    .trim()
                    .to_string()
            })
            .filter(|s| !s.is_empty())
    }
    /// The shell installer that writes `.env` (`init`) and moves the compose file (`upgrade`).
    pub fn script(&self) -> PathBuf {
        std::env::var("SOVREL_INSTALL_SCRIPT")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("/usr/local/bin/sovrel-install"))
    }

    pub fn read(&self, p: &Path) -> Res<String> {
        std::fs::read_to_string(p).map_err(|e| format!("can't read {}: {e}", p.display()))
    }

    pub fn mounted(&self) -> bool {
        self.work.is_dir()
    }
    pub fn installed(&self) -> bool {
        self.env_file().is_file() && self.compose_file().is_file()
    }
    pub fn is_git(&self) -> bool {
        self.work.join(".git").exists()
    }

    /// The release this installer moves an install to.
    pub fn own_version(&self) -> Option<String> {
        envfile::sovrel_version(&self.read(&self.new_compose()).ok()?)
    }
    /// The release the install in the folder runs.
    pub fn current_version(&self) -> Option<String> {
        envfile::sovrel_version(&self.read(&self.compose_file()).ok()?)
    }

    /// The install folder's path on the host: `SOVREL_DIR` when set, otherwise read from this
    /// container's own mount of `/work`.
    pub fn host_dir(&self) -> Res<String> {
        self.host_dir
            .get_or_init(|| {
                if let Ok(d) = std::env::var("SOVREL_DIR")
                    && !d.trim().is_empty()
                {
                    return Ok(d.trim().to_string());
                }
                let id = std::fs::read_to_string("/etc/hostname").unwrap_or_default();
                let id = id.trim();
                if id.is_empty() {
                    return Err(no_host_dir());
                }
                let out = capture(Command::new("docker").args([
                    "inspect",
                    "--format",
                    "{{range .Mounts}}{{if eq .Destination \"/work\"}}{{.Source}}{{end}}{{end}}",
                    id,
                ]))
                .map_err(|_| no_host_dir())?;
                let dir = out.trim().to_string();
                if dir.is_empty() {
                    Err(no_host_dir())
                } else {
                    Ok(dir)
                }
            })
            .clone()
    }

    /// The backup folder's path on the host.
    pub fn backup_dir(&self) -> Res<String> {
        let env = self.read(&self.env_file())?;
        let dir = envfile::get(&env, "BACKUP_DIR")
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "./backups".to_string());
        if envfile::is_absolute_host_path(&dir) {
            Ok(dir)
        } else {
            Ok(envfile::host_join(&self.host_dir()?, &dir))
        }
    }

    /// `docker compose` for the install in the folder, with relative mounts turned into host
    /// paths.
    pub fn compose(&self) -> Res<Command> {
        let env = self.read(&self.env_file())?;
        let backup_dir = self.backup_dir()?;
        self.check_project(&env, &backup_dir)?;
        let mut c = Command::new("docker");
        c.arg("compose").current_dir(&self.work);
        c.env("BACKUP_DIR", &backup_dir);
        Ok(c)
    }

    /// The Compose project name: `COMPOSE_PROJECT_NAME` in `.env`, else the compose file's
    /// top-level `name:`.
    pub fn project_name(&self, env: &str) -> String {
        if let Some(n) = envfile::get(env, "COMPOSE_PROJECT_NAME").filter(|n| !n.trim().is_empty())
        {
            return n.trim().to_string();
        }
        let compose = std::fs::read_to_string(self.compose_file()).unwrap_or_default();
        compose
            .lines()
            .find_map(|l| l.strip_prefix("name:"))
            .map(|n| n.trim().trim_matches(['"', '\'']).to_string())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| "sovrel".to_string())
    }

    /// Refuses to drive a project whose containers belong to another install. Compose finds
    /// containers by project name alone, so a second folder with the same name would recreate
    /// the first install's containers on its own settings, with its own passwords, on the
    /// first install's database volume.
    fn check_project(&self, env: &str, backup_dir: &str) -> Res<()> {
        let project = self.project_name(env);
        let filter = format!("label=com.docker.compose.project={project}");
        let ids = capture(Command::new("docker").args(["ps", "-aq", "--filter", &filter]))?;
        let ids: Vec<&str> = ids.split_whitespace().collect();
        if ids.is_empty() {
            return Ok(());
        }
        let host = self.host_dir().ok();
        let mut args = vec![
            "inspect",
            "--format",
            "{{index .Config.Labels \"com.docker.compose.project.working_dir\"}}|{{range .Mounts}}{{if eq .Destination \"/backups\"}}{{.Source}}{{end}}{{end}}",
        ];
        args.extend(ids.iter().copied());
        let out = capture(Command::new("docker").args(&args))?;
        for line in out.lines() {
            let (dir, backups) = line.split_once('|').unwrap_or((line, ""));
            let ours = if dir == "/work" {
                // Started by an installer; it is this install if it writes to our backups.
                backups.is_empty() || same_host_path(backups, backup_dir)
            } else {
                host.as_deref().is_some_and(|h| same_host_path(dir, h))
            };
            if !ours {
                let place = if dir == "/work" { backups } else { dir };
                return Err(format!(
                    "another install already runs as the Compose project \"{project}\" on this Docker (from {place}). \
                     Using it from here would take over that install's containers and database. \
                     Install this one with a test install name, or set COMPOSE_PROJECT_NAME in this folder's .env to a name of its own."
                ));
            }
        }
        Ok(())
    }

    /// `docker compose` reading another compose file with this install's settings. Used to
    /// compare this release's images with the running ones; it never starts anything.
    pub fn compose_file_cmd(&self, file: &Path) -> Command {
        let mut c = Command::new("docker");
        c.arg("compose")
            .arg("--project-directory")
            .arg(&self.work)
            .arg("-f")
            .arg(file)
            .current_dir(&self.work);
        if self.env_file().is_file() {
            c.arg("--env-file").arg(self.env_file());
        }
        c
    }
}

/// Compares two host paths the way Docker may write them: Windows or POSIX separators, any
/// letter case, and Docker Desktop's `/run/desktop/mnt/host/c/...` form of `C:\\...`.
fn same_host_path(a: &str, b: &str) -> bool {
    fn norm(p: &str) -> String {
        let mut p = p.trim().replace('\\', "/").to_lowercase();
        if let Some(rest) = p.strip_prefix("/run/desktop/mnt/host/") {
            let mut parts = rest.splitn(2, '/');
            let drive = parts.next().unwrap_or_default().to_string();
            p = format!("{drive}:/{}", parts.next().unwrap_or_default());
        }
        while p.len() > 1 && p.ends_with('/') {
            p.pop();
        }
        p
    }
    norm(a) == norm(b)
}

fn no_host_dir() -> String {
    "can't tell where the install folder is on this computer. Add -e SOVREL_DIR=\"${PWD}\" to the docker run line.".to_string()
}

/// Docker answers through the mounted socket.
pub fn docker_ready() -> Res<()> {
    capture(Command::new("docker").args(["version", "--format", "{{.Server.Version}}"]))
        .map(|_| ())
        .map_err(|_| {
            "can't reach Docker. Is it running? The docker run line needs -v /var/run/docker.sock:/var/run/docker.sock".to_string()
        })
}

fn describe(cmd: &Command) -> String {
    let mut s = cmd.get_program().to_string_lossy().into_owned();
    for a in cmd.get_args().take(3) {
        s.push(' ');
        s.push_str(&a.to_string_lossy());
    }
    s
}

/// Runs a command and passes each line it prints to the report.
pub fn run(cmd: &mut Command, r: &dyn Report) -> Res<()> {
    run_input(cmd, None, r)
}

/// Like [`run`], with `input` written to the command's standard input. Used to hand a secret to
/// a container without putting it in an argument, an environment variable or a file on the
/// host.
pub fn run_input(cmd: &mut Command, input: Option<&[u8]>, r: &dyn Report) -> Res<()> {
    let label = describe(cmd);
    cmd.stdin(if input.is_some() {
        Stdio::piped()
    } else {
        Stdio::null()
    })
    .stdout(Stdio::piped())
    .stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| format!("{label}: {e}"))?;
    let stdin = child.stdin.take();
    let out = child.stdout.take();
    let err = child.stderr.take();
    std::thread::scope(|s| {
        if let (Some(mut stdin), Some(input)) = (stdin, input) {
            s.spawn(move || {
                use std::io::Write;
                // Dropping stdin when this ends closes it, so the command sees the end.
                let _ = stdin.write_all(input);
            });
        }
        if let Some(err) = err {
            s.spawn(move || {
                for line in BufReader::new(err).lines().map_while(Result::ok) {
                    r.output(&line);
                }
            });
        }
        if let Some(out) = out {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                r.output(&line);
            }
        }
    });
    let status = child.wait().map_err(|e| format!("{label}: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{label} failed ({status})"))
    }
}

/// Runs a command and returns what it printed.
pub fn capture(cmd: &mut Command) -> Res<String> {
    let label = describe(cmd);
    let out = cmd
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("{label}: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        let err = String::from_utf8_lossy(&out.stderr);
        let tail: Vec<&str> = err.lines().rev().take(3).collect();
        let tail: Vec<&str> = tail.into_iter().rev().collect();
        Err(format!("{label} failed: {}", tail.join(" ")))
    }
}

/// Pipes `from`'s output into `to`, as `from | to`, and fails if either fails.
pub fn pipe(from: &mut Command, to: &mut Command) -> Res<()> {
    let a_label = describe(from);
    let b_label = describe(to);
    let mut a = from
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("{a_label}: {e}"))?;
    let a_out = a.stdout.take().ok_or("no output pipe")?;
    let b = to
        .stdin(Stdio::from(a_out))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("{b_label}: {e}"))?;
    let b_out = b
        .wait_with_output()
        .map_err(|e| format!("{b_label}: {e}"))?;
    let a_out = a
        .wait_with_output()
        .map_err(|e| format!("{a_label}: {e}"))?;
    let last = |v: &[u8]| {
        String::from_utf8_lossy(v)
            .lines()
            .last()
            .unwrap_or_default()
            .to_string()
    };
    if !a_out.status.success() {
        return Err(format!("{a_label} failed: {}", last(&a_out.stderr)));
    }
    if !b_out.status.success() {
        return Err(format!("{b_label} failed: {}", last(&b_out.stderr)));
    }
    Ok(())
}

/// Gives a file the install folder's owner, so files the installer writes aren't root's.
pub fn give_to_owner(ctx: &Ctx, path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if let Ok(m) = std::fs::metadata(&ctx.work)
            && m.uid() != 0
        {
            let _ = std::os::unix::fs::chown(path, Some(m.uid()), Some(m.gid()));
        }
    }
    #[cfg(not(unix))]
    {
        let _ = (ctx, path);
    }
}

/// Writes a file and gives it the folder's owner. `private` makes it mode 600.
pub fn write_file(ctx: &Ctx, path: &Path, text: &str, private: bool) -> Res<()> {
    std::fs::write(path, text).map_err(|e| format!("can't write {}: {e}", path.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = if private { 0o600 } else { 0o644 };
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode));
    }
    #[cfg(not(unix))]
    let _ = private;
    give_to_owner(ctx, path);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::same_host_path;

    #[test]
    fn host_paths() {
        assert!(same_host_path("/home/me/sovrel/", "/home/me/sovrel"));
        assert!(same_host_path(
            r"C:\Users\Me\sovrel\backups",
            "c:/users/me/sovrel/backups"
        ));
        assert!(same_host_path(
            "/run/desktop/mnt/host/c/Users/me/s",
            r"C:\Users\me\s"
        ));
        assert!(!same_host_path("/home/me/sovrel", "/home/me/other"));
    }
}
