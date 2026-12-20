// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! The host side of `sovrel setup`: commands, files with an owner and a mode, users, apt and
//! systemd. Every helper is safe to repeat: it changes only what differs.

use std::io::Write as _;
use std::os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _};
use std::path::Path;
use std::process::{Command, Stdio};

pub type Res<T> = Result<T, String>;

/// Runs a command; its output on success, or its last lines of output on failure.
pub fn run(cmd: &mut Command) -> Res<String> {
    let shown = show(cmd);
    let out = cmd
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("{shown}: {e}"))?;
    if out.status.success() {
        return Ok(String::from_utf8_lossy(&out.stdout).into_owned());
    }
    let mut text = String::from_utf8_lossy(&out.stderr).into_owned();
    if text.trim().is_empty() {
        text = String::from_utf8_lossy(&out.stdout).into_owned();
    }
    let tail: Vec<&str> = text.lines().rev().take(12).collect();
    let tail: Vec<&str> = tail.into_iter().rev().collect();
    Err(format!(
        "{shown} failed ({}):\n{}",
        out.status,
        tail.join("\n")
    ))
}

/// Runs a command with text on its standard input.
pub fn run_with_input(cmd: &mut Command, input: &str) -> Res<String> {
    let shown = show(cmd);
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("{shown}: {e}"))?;
    child
        .stdin
        .take()
        .expect("piped stdin")
        .write_all(input.as_bytes())
        .map_err(|e| format!("{shown}: {e}"))?;
    let out = child
        .wait_with_output()
        .map_err(|e| format!("{shown}: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(format!(
            "{shown} failed ({}): {}",
            out.status,
            String::from_utf8_lossy(&out.stderr).trim()
        ))
    }
}

/// True when the command runs and succeeds. For questions, not for changes.
pub fn ok(cmd: &mut Command) -> bool {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

fn show(cmd: &Command) -> String {
    let mut s = cmd.get_program().to_string_lossy().into_owned();
    for a in cmd.get_args() {
        s.push(' ');
        s.push_str(&a.to_string_lossy());
    }
    s
}

pub fn is_root() -> bool {
    // SAFETY: geteuid has no preconditions and can't fail.
    unsafe { libc::geteuid() == 0 }
}

/// `/etc/os-release` as key and value pairs, quotes removed.
pub fn os_release() -> Vec<(String, String)> {
    let text = std::fs::read_to_string("/etc/os-release")
        .or_else(|_| std::fs::read_to_string("/usr/lib/os-release"))
        .unwrap_or_default();
    text.lines()
        .filter_map(|l| l.split_once('='))
        .map(|(k, v)| {
            (
                k.trim().to_string(),
                v.trim().trim_matches('"').trim_matches('\'').to_string(),
            )
        })
        .collect()
}

pub fn os_value(rel: &[(String, String)], key: &str) -> String {
    rel.iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.clone())
        .unwrap_or_default()
}

pub fn exists(path: &str) -> bool {
    Path::new(path).exists()
}

pub fn user_exists(name: &str) -> bool {
    ok(Command::new("id").arg("-u").arg(name))
}

/// A system user with its own group, no login and no home folder.
pub fn ensure_user(name: &str, home: &str) -> Res<bool> {
    if user_exists(name) {
        return Ok(false);
    }
    run(Command::new("useradd").args([
        "--system",
        "--user-group",
        "--no-create-home",
        "--home-dir",
        home,
        "--shell",
        "/usr/sbin/nologin",
        name,
    ]))?;
    Ok(true)
}

/// A folder with this owner, group and mode.
pub fn ensure_dir(path: &str, owner: &str, group: &str, mode: u32) -> Res<()> {
    std::fs::create_dir_all(path).map_err(|e| format!("can't create {path}: {e}"))?;
    set_owner(path, owner, group)?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
        .map_err(|e| format!("can't set the mode of {path}: {e}"))
}

pub fn set_owner(path: &str, owner: &str, group: &str) -> Res<()> {
    run(Command::new("chown")
        .arg(format!("{owner}:{group}"))
        .arg(path))
    .map(|_| ())
}

/// What happened to a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wrote {
    Created,
    Replaced,
    Same,
    /// It exists and isn't replaced (settings and secrets are written once).
    Kept,
}

/// Writes `content` to `path` with this owner, group and mode, through a temporary file in the
/// same folder, so a reader never sees half a file. `replace: false` leaves an existing file's
/// content alone but still puts its owner and mode right.
pub fn write_file(
    path: &str,
    content: &[u8],
    owner: &str,
    group: &str,
    mode: u32,
    replace: bool,
) -> Res<Wrote> {
    let old = std::fs::read(path).ok();
    let what = match &old {
        Some(_) if !replace => Wrote::Kept,
        Some(o) if o.as_slice() == content => Wrote::Same,
        Some(_) => Wrote::Replaced,
        None => Wrote::Created,
    };
    if matches!(what, Wrote::Created | Wrote::Replaced) {
        let dir = Path::new(path)
            .parent()
            .ok_or_else(|| format!("{path} has no folder"))?;
        std::fs::create_dir_all(dir).map_err(|e| format!("can't create {}: {e}", dir.display()))?;
        let tmp = format!("{path}.sovrel-new");
        {
            let mut f = std::fs::OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .mode(0o600)
                .open(&tmp)
                .map_err(|e| format!("can't write {tmp}: {e}"))?;
            f.write_all(content)
                .and_then(|_| f.sync_all())
                .map_err(|e| format!("can't write {tmp}: {e}"))?;
        }
        set_owner(&tmp, owner, group)?;
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(mode))
            .map_err(|e| format!("can't set the mode of {tmp}: {e}"))?;
        std::fs::rename(&tmp, path).map_err(|e| format!("can't put {path} in place: {e}"))?;
    } else {
        set_owner(path, owner, group)?;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
            .map_err(|e| format!("can't set the mode of {path}: {e}"))?;
    }
    Ok(what)
}

/// The mode bits, owner and group of a path, as `stat` reports them (`600 root root`).
pub fn stat(path: &str) -> Option<(u32, String, String)> {
    let out = run(Command::new("stat").args(["-c", "%a %U %G", path])).ok()?;
    let mut it = out.split_whitespace();
    let mode = u32::from_str_radix(it.next()?, 8).ok()?;
    Some((mode, it.next()?.to_string(), it.next()?.to_string()))
}

pub fn apt(args: &[&str]) -> Res<String> {
    run(Command::new("apt-get")
        .env("DEBIAN_FRONTEND", "noninteractive")
        .args([
            "-q",
            "-y",
            "-o",
            "Dpkg::Options::=--force-confdef",
            "-o",
            "Dpkg::Options::=--force-confold",
        ])
        .args(args))
}

/// An apt source other than `ours` that already uses the repository at `url`.
pub fn apt_source_elsewhere(url: &str, ours: &str) -> Option<String> {
    let site = url.split_once("://").map_or(url, |(_, rest)| rest);
    let site = site.trim_end_matches('/');
    let mut files = vec!["/etc/apt/sources.list".to_string()];
    if let Ok(dir) = std::fs::read_dir("/etc/apt/sources.list.d") {
        let mut more: Vec<String> = dir
            .flatten()
            .map(|e| e.path().to_string_lossy().into_owned())
            .filter(|p| p.ends_with(".list") || p.ends_with(".sources"))
            .collect();
        more.sort();
        files.extend(more);
    }
    files.into_iter().filter(|f| f != ours).find(|f| {
        std::fs::read_to_string(f).is_ok_and(|text| {
            text.lines()
                .map(str::trim)
                .filter(|l| !l.starts_with('#'))
                .any(|l| l.contains(site))
        })
    })
}

pub fn package_installed(name: &str) -> bool {
    run(Command::new("dpkg-query").args(["-W", "-f=${Status}", name]))
        .is_ok_and(|s| s.contains("install ok installed"))
}

pub fn systemctl(args: &[&str]) -> Res<String> {
    run(Command::new("systemctl").args(args))
}

/// Waits until systemd answers again. A libc6 upgrade makes it re-execute itself, and a
/// `systemctl` call during that fails.
pub fn wait_for_systemd(limit: std::time::Duration) -> Res<()> {
    let until = std::time::Instant::now() + limit;
    loop {
        if ok(Command::new("systemctl").args(["show", "-p", "Version"])) {
            return Ok(());
        }
        if std::time::Instant::now() > until {
            return Err(format!(
                "systemd stopped answering after the package install (it re-executes itself when libc is upgraded) and didn't come back in {} seconds",
                limit.as_secs()
            ));
        }
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
}

/// systemd hands a service its credentials (`LoadCredential=`). It can't in some containers,
/// where the service would then start without its secrets.
pub fn credentials_work() -> bool {
    ok(Command::new("systemd-run").args([
        "--wait",
        "--pipe",
        "--quiet",
        "--collect",
        "-p",
        "LoadCredential=sovrel-probe:/etc/os-release",
        "/bin/sh",
        "-c",
        "test -s \"$CREDENTIALS_DIRECTORY/sovrel-probe\"",
    ]))
}

pub fn unit_active(unit: &str) -> bool {
    ok(Command::new("systemctl").args(["is-active", "--quiet", unit]))
}

pub fn unit_enabled(unit: &str) -> bool {
    ok(Command::new("systemctl").args(["is-enabled", "--quiet", unit]))
}

/// Free space on the file system holding `path`, in bytes.
pub fn free_bytes(path: &str) -> Option<u64> {
    let c = std::ffi::CString::new(path).ok()?;
    let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
    // SAFETY: `c` is a valid C string and `s` a writable statvfs.
    if unsafe { libc::statvfs(c.as_ptr(), &mut s) } != 0 {
        return None;
    }
    Some(s.f_bavail as u64 * s.f_frsize as u64)
}

/// GET /api/v1/health on the local port; true on 200.
pub fn healthy(port: u16) -> bool {
    use std::io::Read as _;
    use std::net::{SocketAddr, TcpStream};
    use std::time::Duration;
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let Ok(mut s) = TcpStream::connect_timeout(&addr, Duration::from_secs(3)) else {
        return false;
    };
    let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
    let req = "GET /api/v1/health HTTP/1.0\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n";
    if s.write_all(req.as_bytes()).is_err() {
        return false;
    }
    let mut buf = String::new();
    let _ = s.read_to_string(&mut buf);
    buf.lines().next().is_some_and(|l| l.contains(" 200 "))
}

/// True when nothing listens on this TCP port of this address.
pub fn port_free(addr: &str, port: u16) -> bool {
    std::net::TcpListener::bind((addr, port)).is_ok()
}

/// `pg_lsclusters`: the port of the cluster `major/main`, if it exists.
pub fn cluster_port(major: u32) -> Option<u16> {
    let out = run(Command::new("pg_lsclusters").arg("--no-header")).ok()?;
    out.lines().find_map(|l| {
        let f: Vec<&str> = l.split_whitespace().collect();
        (f.first() == Some(&major.to_string().as_str()) && f.get(1) == Some(&"main"))
            .then(|| f.get(2)?.parse().ok())
            .flatten()
    })
}

/// Runs SQL as the `postgres` superuser over the socket.
pub fn psql_postgres(pg_port: u16, sql: &str) -> Res<String> {
    run_with_input(
        Command::new("runuser").args([
            "-u",
            "postgres",
            "--",
            "psql",
            "-X",
            "-q",
            "-v",
            "ON_ERROR_STOP=1",
            "-p",
            &pg_port.to_string(),
            "-d",
            "postgres",
        ]),
        sql,
    )
}
