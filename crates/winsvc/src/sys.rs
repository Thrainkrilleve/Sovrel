// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! The parts that talk to Windows: the service manager, ACLs, the Event Log, the registry and
//! the standard handles.

use std::ffi::OsString;
use std::fs::{File, OpenOptions};
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use windows_service::service::{
    ServiceAccess, ServiceAction, ServiceActionType, ServiceControl, ServiceControlAccept,
    ServiceErrorControl, ServiceExitCode, ServiceFailureActions, ServiceFailureResetPeriod,
    ServiceInfo, ServiceSidType, ServiceStartType, ServiceState, ServiceStatus, ServiceType,
};
use windows_service::service_control_handler::{self, ServiceControlHandlerResult};
use windows_service::service_manager::{ServiceManager, ServiceManagerAccess};
use windows_service::{define_windows_service, service_dispatcher};
use windows_sys::Win32::Foundation::{GetLastError, LocalFree};
use windows_sys::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, ConvertStringSidToSidW,
    EXPLICIT_ACCESS_W, GetNamedSecurityInfoW, SDDL_REVISION_1, SE_FILE_OBJECT, SET_ACCESS,
    SetEntriesInAclW, SetNamedSecurityInfoW, TRUSTEE_IS_SID, TRUSTEE_IS_USER, TRUSTEE_W,
};
use windows_sys::Win32::Security::{
    ACL, DACL_SECURITY_INFORMATION, GetSecurityDescriptorDacl, PROTECTED_DACL_SECURITY_INFORMATION,
    PSECURITY_DESCRIPTOR, PSID, SUB_CONTAINERS_AND_OBJECTS_INHERIT,
};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_GENERIC_EXECUTE, FILE_GENERIC_READ, GetFileAttributesW,
    INVALID_FILE_ATTRIBUTES,
};
use windows_sys::Win32::System::Console::{STD_ERROR_HANDLE, STD_OUTPUT_HANDLE, SetStdHandle};
use windows_sys::Win32::System::EventLog::{
    DeregisterEventSource, EVENTLOG_ERROR_TYPE, EVENTLOG_INFORMATION_TYPE, RegisterEventSourceW,
    ReportEventW,
};
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_LOCAL_MACHINE, KEY_SET_VALUE, REG_DWORD, REG_EXPAND_SZ, REG_OPTION_NON_VOLATILE,
    RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegSetValueExW,
};

use crate::{
    BACKUP, SERVICES, Service, data_root, file_sddl, layout, log_file_sddl, log_name, parse_env,
    release_root, service_path, service_sid, settings_set_pgpassword, stale_logs,
};

/// The Event Log's generic message file (every event id is "%1"), the one .NET's own
/// `EventLog.CreateEventSource` registers. Without it events still log, with a note that the
/// description is missing.
const MESSAGE_FILE: &str =
    r"%SystemRoot%\Microsoft.NET\Framework64\v4.0.30319\EventLogMessages.dll";
const EVENT_SOURCES: &str = r"SYSTEM\CurrentControlSet\Services\EventLog\Application";

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn last_error() -> String {
    std::io::Error::from_raw_os_error(unsafe { GetLastError() } as i32).to_string()
}

// --- Running as a service ---------------------------------------------------------------------

/// Set when the service manager asks the service to stop (or Windows shuts down).
pub struct Stop(tokio::sync::oneshot::Receiver<()>);

impl Stop {
    pub async fn wait(self) {
        let _ = self.0.await;
    }
}

type Body = Box<dyn FnOnce(Stop) -> Result<(), String> + Send>;
static START: Mutex<Option<(&'static Service, String, Body)>> = Mutex::new(None);
/// How the service itself ended. `StartServiceCtrlDispatcher` returns success whenever the
/// service has stopped, including after a failure, so [`run`] reports this instead.
static OUTCOME: Mutex<Result<(), String>> = Mutex::new(Ok(()));

fn set_outcome(result: Result<(), String>) {
    *OUTCOME.lock().unwrap_or_else(|e| e.into_inner()) = result;
}

/// Runs `body` as the service `svc`: connects to the service manager, reads the service's
/// settings ([`prepare`]), reports running, and stops when `body` returns. An error (or a panic)
/// stops the service with a failure, so the service manager restarts it; both go to the Event
/// Log. Returns once the service has stopped. Fails at once when not started by the service
/// manager.
pub fn run(
    svc: &'static Service,
    version: &str,
    body: impl FnOnce(Stop) -> Result<(), String> + Send + 'static,
) -> Result<(), String> {
    set_outcome(Ok(()));
    *START.lock().unwrap_or_else(|e| e.into_inner()) =
        Some((svc, version.to_string(), Box::new(body)));
    // The only way this fails in practice: not started by the service manager.
    // A failure inside the service still makes the dispatcher return success, so the
    // outcome recorded by `service_main` is what the process exits with.
    service_dispatcher::start(svc.name, ffi_service_main).map_err(|_| {
        format!(
            "{} is started by the Windows service manager, not by hand. `sovrel service install` registers it.",
            svc.args.join(" ")
        )
    })?;
    OUTCOME.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

define_windows_service!(ffi_service_main, service_main);

fn status(state: ServiceState, exit: ServiceExitCode, wait: Duration) -> ServiceStatus {
    ServiceStatus {
        service_type: ServiceType::OWN_PROCESS,
        current_state: state,
        controls_accepted: if state == ServiceState::Running {
            ServiceControlAccept::STOP | ServiceControlAccept::SHUTDOWN
        } else {
            ServiceControlAccept::empty()
        },
        exit_code: exit,
        checkpoint: 0,
        wait_hint: wait,
        process_id: None,
    }
}

fn service_main(_args: Vec<OsString>) {
    let Some((svc, version, body)) = START.lock().unwrap_or_else(|e| e.into_inner()).take() else {
        return;
    };
    let (tx, rx) = tokio::sync::oneshot::channel();
    let tx = Mutex::new(Some(tx));
    let handle = Arc::new(OnceLock::<service_control_handler::ServiceStatusHandle>::new());
    let in_handler = Arc::clone(&handle);
    let handler = move |control| match control {
        ServiceControl::Stop | ServiceControl::Shutdown => {
            if let Some(h) = in_handler.get() {
                let _ = h.set_service_status(status(
                    ServiceState::StopPending,
                    ServiceExitCode::NO_ERROR,
                    Duration::from_secs(30),
                ));
            }
            if let Some(tx) = tx.lock().unwrap_or_else(|e| e.into_inner()).take() {
                let _ = tx.send(());
            }
            ServiceControlHandlerResult::NoError
        }
        ServiceControl::Interrogate => ServiceControlHandlerResult::NoError,
        _ => ServiceControlHandlerResult::NotImplemented,
    };
    let h = match service_control_handler::register(svc.name, handler) {
        Ok(h) => h,
        Err(e) => {
            // No status handle yet, so the service manager keeps its default stopped status:
            // exit code 0 and a 2000 ms wait hint. The process must not exit 0.
            let msg = format!("{} couldn't start: {e}", svc.display);
            report_event(svc.name, true, &msg);
            set_outcome(Err(msg));
            return;
        }
    };
    let _ = handle.set(h);
    let _ = h.set_service_status(status(
        ServiceState::StartPending,
        ServiceExitCode::NO_ERROR,
        Duration::from_secs(10),
    ));

    let result = prepare(svc).and_then(|()| {
        let _ = h.set_service_status(status(
            ServiceState::Running,
            ServiceExitCode::NO_ERROR,
            Duration::ZERO,
        ));
        let started = format!("{} {version} started", svc.display);
        println!("{started}");
        report_event(svc.name, false, &started);
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| body(Stop(rx)))).unwrap_or_else(
            |p| {
                let what = p
                    .downcast_ref::<&str>()
                    .map(|s| s.to_string())
                    .or_else(|| p.downcast_ref::<String>().cloned())
                    .unwrap_or_else(|| "a panic".into());
                Err(format!("crashed: {what}"))
            },
        )
    });
    let exit = match &result {
        Ok(()) => {
            let stopped = format!("{} stopped", svc.display);
            println!("{stopped}");
            report_event(svc.name, false, &stopped);
            ServiceExitCode::NO_ERROR
        }
        Err(e) => {
            let failed = format!("{} stopped with an error: {e}", svc.display);
            eprintln!("{failed}");
            report_event(svc.name, true, &failed);
            set_outcome(Err(e.clone()));
            ServiceExitCode::ServiceSpecific(1)
        }
    };
    let _ = h.set_service_status(status(ServiceState::Stopped, exit, Duration::ZERO));
}

/// What systemd does for a unit, done by the service itself: output to the day's log file,
/// the settings file into the environment, `CREDENTIALS_DIRECTORY` at its own credentials
/// folder, the service's defaults, and `PATH` ([`service_path`]).
pub fn prepare(svc: &Service) -> Result<(), String> {
    let root = data_root();
    if let Err(e) = start_logs(svc.key, &root.join("logs")) {
        report_event(
            svc.name,
            true,
            &format!("{}: no log file ({e}); output is lost", svc.display),
        );
    }
    let file = root.join(svc.env_file);
    let text = std::fs::read_to_string(&file)
        .map_err(|e| format!("can't read {}: {e}", file.display()))?;
    let pairs = parse_env(&text).map_err(|e| format!("{}: {e}", file.display()))?;
    let keep_pgpassword = settings_set_pgpassword(pairs.iter().map(|(k, _)| k.as_str()));
    // SAFETY: on Windows the process environment is guarded by a lock inside Windows and Rust's
    // own, so setting it while the service manager's threads exist is sound; none of them read
    // it. The service's own runtime starts after this.
    unsafe {
        for (k, v) in pairs {
            std::env::set_var(k, v);
        }
        for (k, rel) in svc.defaults {
            if std::env::var_os(k).is_none() {
                std::env::set_var(k, root.join(rel));
            }
        }
        let creds = root.join("credentials").join(svc.key);
        std::env::set_var("CREDENTIALS_DIRECTORY", &creds);
        // libpq prefers PGPASSWORD over PGPASSFILE. Drop a machine-wide leftover unless the
        // settings file asked for it, so pg_dump reads credentials\backup\pgpass.
        if !keep_pgpassword {
            std::env::remove_var("PGPASSWORD");
        }
        if svc.key == BACKUP.key && std::env::var_os("PGPASSFILE").is_none() {
            std::env::set_var("PGPASSFILE", creds.join("pgpass"));
        }
        let own = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(Path::to_path_buf))
            .unwrap_or_default();
        let path = service_path(
            std::env::var("SOVREL_PATH").ok().as_deref(),
            &own,
            std::env::var("PATH").ok().as_deref(),
        );
        std::env::set_var("PATH", path);
    }
    Ok(())
}

// --- Log files ----------------------------------------------------------------------------------

/// The open log files: today's, and yesterday's until tomorrow, so a write that fetched the
/// handle just before midnight never meets a closed one.
static LOGS: Mutex<Vec<File>> = Mutex::new(Vec::new());

/// Points standard output and error (so `println!`, tracing and panic messages) at
/// `logs\<key>-<day>.log`, a new file at each UTC midnight, the oldest past
/// [`crate::LOG_DAYS`] deleted.
fn start_logs(key: &'static str, dir: &Path) -> Result<(), String> {
    roll(key, dir)?;
    let dir = dir.to_path_buf();
    std::thread::Builder::new()
        .name("log-roll".into())
        .spawn(move || {
            loop {
                let now = chrono::Utc::now();
                let next = (now.date_naive() + chrono::Duration::days(1))
                    .and_hms_opt(0, 0, 1)
                    .expect("valid time")
                    .and_utc();
                std::thread::sleep((next - now).to_std().unwrap_or(Duration::from_secs(60)));
                if let Err(e) = roll(key, &dir) {
                    eprintln!("log files: {e}");
                }
            }
        })
        .map_err(|e| e.to_string())?;
    Ok(())
}

fn roll(key: &str, dir: &Path) -> Result<(), String> {
    let today = chrono::Utc::now().date_naive();
    let path = dir.join(log_name(key, today));
    let file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .map_err(|e| format!("can't open {}: {e}", path.display()))?;
    set_acl(&path, &log_file_sddl(key))?;
    let raw = file.as_raw_handle();
    // SAFETY: the handle stays open in LOGS for at least a day after it stops being current.
    unsafe {
        SetStdHandle(STD_OUTPUT_HANDLE, raw);
        SetStdHandle(STD_ERROR_HANDLE, raw);
    }
    let mut logs = LOGS.lock().unwrap_or_else(|e| e.into_inner());
    logs.push(file);
    while logs.len() > 2 {
        logs.remove(0);
    }
    drop(logs);
    if let Ok(entries) = std::fs::read_dir(dir) {
        let names: Vec<String> = entries
            .filter_map(|e| e.ok()?.file_name().into_string().ok())
            .collect();
        for name in stale_logs(&names, key, today) {
            let _ = std::fs::remove_file(dir.join(name));
        }
    }
    Ok(())
}

// --- Event Log ----------------------------------------------------------------------------------

/// One entry in the Application log under `source`; best effort.
pub fn report_event(source: &str, error: bool, msg: &str) {
    let src = wide(source);
    let text = wide(msg);
    let strings = [text.as_ptr()];
    // SAFETY: both strings are NUL-terminated and outlive the calls; the handle is closed here.
    unsafe {
        let h = RegisterEventSourceW(std::ptr::null(), src.as_ptr());
        if h.is_null() {
            return;
        }
        ReportEventW(
            h,
            if error {
                EVENTLOG_ERROR_TYPE
            } else {
                EVENTLOG_INFORMATION_TYPE
            },
            0,
            if error { 2 } else { 1 },
            std::ptr::null_mut(),
            1,
            0,
            strings.as_ptr(),
            std::ptr::null(),
        );
        DeregisterEventSource(h);
    }
}

fn register_event_source(name: &str) -> Result<(), String> {
    let key = wide(&format!(r"{EVENT_SOURCES}\{name}"));
    let mut h: HKEY = std::ptr::null_mut();
    // SAFETY: NUL-terminated strings, a valid out pointer, and the key is closed below.
    unsafe {
        let rc = RegCreateKeyExW(
            HKEY_LOCAL_MACHINE,
            key.as_ptr(),
            0,
            std::ptr::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            std::ptr::null(),
            &mut h,
            std::ptr::null_mut(),
        );
        if rc != 0 {
            return Err(format!(
                "the Event Log source {name}: {}",
                std::io::Error::from_raw_os_error(rc as i32)
            ));
        }
        let file = wide(MESSAGE_FILE);
        let types: u32 = 7;
        let a = RegSetValueExW(
            h,
            wide("EventMessageFile").as_ptr(),
            0,
            REG_EXPAND_SZ,
            file.as_ptr().cast(),
            (file.len() * 2) as u32,
        );
        let b = RegSetValueExW(
            h,
            wide("TypesSupported").as_ptr(),
            0,
            REG_DWORD,
            (&types as *const u32).cast(),
            4,
        );
        RegCloseKey(h);
        if a != 0 || b != 0 {
            return Err(format!(
                "the Event Log source {name}: can't write its settings"
            ));
        }
    }
    Ok(())
}

fn remove_event_source(name: &str) {
    let key = wide(&format!(r"{EVENT_SOURCES}\{name}"));
    // SAFETY: a NUL-terminated string. A missing key (ERROR_FILE_NOT_FOUND) is fine.
    unsafe { RegDeleteTreeW(HKEY_LOCAL_MACHINE, key.as_ptr()) };
}

// --- Folders and ACLs ---------------------------------------------------------------------------

/// Replaces the permissions on `path` with exactly `sddl`'s, nothing inherited.
fn set_acl(path: &Path, sddl: &str) -> Result<(), String> {
    let s = wide(sddl);
    let p = wide(&path.display().to_string());
    let mut sd: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
    // SAFETY: NUL-terminated strings and valid out pointers; the descriptor is freed below.
    unsafe {
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(
            s.as_ptr(),
            SDDL_REVISION_1,
            &mut sd,
            std::ptr::null_mut(),
        ) == 0
        {
            return Err(format!("{sddl}: {}", last_error()));
        }
        let mut present = 0;
        let mut defaulted = 0;
        let mut dacl: *mut ACL = std::ptr::null_mut();
        let ok = GetSecurityDescriptorDacl(sd, &mut present, &mut dacl, &mut defaulted) != 0;
        let rc = if ok {
            SetNamedSecurityInfoW(
                p.as_ptr(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                dacl,
                std::ptr::null(),
            )
        } else {
            GetLastError()
        };
        LocalFree(sd);
        if rc != 0 {
            return Err(format!(
                "can't set the permissions on {}: {}",
                path.display(),
                std::io::Error::from_raw_os_error(rc as i32)
            ));
        }
    }
    Ok(())
}

fn service_account_sids() -> [String; 2] {
    [
        service_sid(crate::APP.name),
        service_sid(crate::BACKUP.name),
    ]
}

/// A path the file APIs won't stop at 260 characters, and won't rewrite.
fn win_path(path: &Path) -> String {
    let s = path.display().to_string();
    if s.starts_with(r"\\?\") {
        return s;
    }
    if let Some(unc) = s.strip_prefix(r"\\") {
        return format!(r"\\?\UNC\{unc}");
    }
    format!(r"\\?\{s}")
}

fn is_reparse_point(path: &Path) -> bool {
    let wide = wide(&win_path(path));
    // SAFETY: a NUL-terminated path. The call only reads attributes.
    let attrs = unsafe { GetFileAttributesW(wide.as_ptr()) };
    attrs != INVALID_FILE_ATTRIBUTES && (attrs & FILE_ATTRIBUTE_REPARSE_POINT) != 0
}

/// Adds `rights` for `sids` on `path` and everything under it. A reparse point (the `current`
/// junction) is granted and not walked, so a link back to a parent can't loop; the files it
/// names are reached through their own path. `depth` stops a loop if a junction is not reported
/// as a reparse point.
fn grant_tree(path: &Path, sids: &[String], rights: u32) -> Result<(), String> {
    grant_tree_at(path, sids, rights, 0)
}

fn grant_tree_at(path: &Path, sids: &[String], rights: u32, depth: u32) -> Result<(), String> {
    if depth > 64 {
        return Err(format!(
            "{} is too deep to set permissions on; a link may loop",
            path.display()
        ));
    }
    let directory = path.is_dir() && !is_reparse_point(path);
    grant_access(
        path,
        sids,
        rights,
        if directory {
            SUB_CONTAINERS_AND_OBJECTS_INHERIT
        } else {
            0
        },
    )?;
    if !directory {
        return Ok(());
    }
    let entries =
        std::fs::read_dir(path).map_err(|e| format!("can't list {}: {e}", path.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("can't list {}: {e}", path.display()))?;
        grant_tree_at(&entry.path(), sids, rights, depth + 1)?;
    }
    Ok(())
}

/// BUILTIN\Users. Program Files grants this group read and execute; a same-drive move from
/// the installer's temp folder can leave that ACE off.
const USERS: &str = "S-1-5-32-545";

/// Read and execute for Users and both service SIDs on the whole install tree, keeping the
/// rights already there. An inheritable ACE on the prefix alone does not reach `sovrel.exe`:
/// the zip is unpacked before install. Users get read and execute so a normal user can run
/// the release from PATH, including an install whose files still have the temp folder's
/// private ACL. Users do not get write.
fn grant_release_rx(prefix: &Path) -> Result<(), String> {
    let mut sids = service_account_sids().to_vec();
    sids.push(USERS.into());
    grant_tree(prefix, &sids, FILE_GENERIC_READ | FILE_GENERIC_EXECUTE)
}

fn grant_access(path: &Path, sids: &[String], rights: u32, inherit: u32) -> Result<(), String> {
    let p = wide(&win_path(path));
    // SAFETY: NUL-terminated path; descriptors, SIDs and the new ACL are freed below.
    unsafe {
        let mut sd: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
        let mut dacl: *mut ACL = std::ptr::null_mut();
        let rc = GetNamedSecurityInfoW(
            p.as_ptr(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut dacl,
            std::ptr::null_mut(),
            &mut sd,
        );
        if rc != 0 {
            return Err(format!(
                "can't read the permissions on {}: {}",
                path.display(),
                std::io::Error::from_raw_os_error(rc as i32)
            ));
        }
        let mut sid_wide: Vec<Vec<u16>> = Vec::new();
        let mut sid_ptrs: Vec<PSID> = Vec::new();
        for sid in sids {
            sid_wide.push(wide(sid));
            let mut psid: PSID = std::ptr::null_mut();
            if ConvertStringSidToSidW(sid_wide.last().unwrap().as_ptr(), &mut psid) == 0 {
                LocalFree(sd);
                for p in sid_ptrs {
                    LocalFree(p);
                }
                return Err(format!("{sid}: {}", last_error()));
            }
            sid_ptrs.push(psid);
        }
        let entries: Vec<EXPLICIT_ACCESS_W> = sid_ptrs
            .iter()
            .map(|&psid| EXPLICIT_ACCESS_W {
                grfAccessPermissions: rights,
                grfAccessMode: SET_ACCESS,
                grfInheritance: inherit,
                Trustee: TRUSTEE_W {
                    pMultipleTrustee: std::ptr::null_mut(),
                    MultipleTrusteeOperation: 0,
                    TrusteeForm: TRUSTEE_IS_SID,
                    TrusteeType: TRUSTEE_IS_USER,
                    ptstrName: psid as _,
                },
            })
            .collect();
        let mut new_dacl: *mut ACL = std::ptr::null_mut();
        let built = SetEntriesInAclW(entries.len() as u32, entries.as_ptr(), dacl, &mut new_dacl);
        let rc = if built == 0 {
            SetNamedSecurityInfoW(
                p.as_ptr(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                new_dacl,
                std::ptr::null(),
            )
        } else {
            built
        };
        LocalFree(sd);
        if !new_dacl.is_null() {
            LocalFree(new_dacl.cast());
        }
        for p in sid_ptrs {
            LocalFree(p);
        }
        if rc != 0 {
            return Err(format!(
                "can't grant the services access to {}: {}",
                path.display(),
                std::io::Error::from_raw_os_error(rc as i32)
            ));
        }
    }
    Ok(())
}

/// Re-applies this folder's rights to files (and nested folders that aren't their own layout
/// entries) already inside it, so a second install tightens anything left looser.
fn tighten_existing(dir: &Path, rel: &str, dir_acl: &str) -> Result<(), String> {
    let layout_children: Vec<&str> = layout()
        .iter()
        .filter_map(|e| {
            if rel.is_empty() {
                (!e.path.is_empty() && !e.path.contains('\\')).then_some(e.path)
            } else {
                e.path
                    .strip_prefix(rel)
                    .and_then(|rest| rest.strip_prefix('\\'))
                    .filter(|rest| !rest.is_empty() && !rest.contains('\\'))
            }
        })
        .collect();
    let entries =
        std::fs::read_dir(dir).map_err(|e| format!("can't list {}: {e}", dir.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("can't list {}: {e}", dir.display()))?;
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if layout_children
            .iter()
            .any(|c| c.eq_ignore_ascii_case(&name_str))
        {
            continue;
        }
        let path = entry.path();
        let is_dir = entry
            .file_type()
            .map_err(|e| format!("can't read {}: {e}", path.display()))?
            .is_dir();
        if is_dir {
            set_acl(&path, dir_acl)?;
            tighten_existing(&path, rel, dir_acl)?;
        } else if rel == "logs" {
            let acl = if name_str.starts_with("sovrel-") {
                log_file_sddl("sovrel")
            } else if name_str.starts_with("backup-") {
                log_file_sddl("backup")
            } else {
                "D:P(A;;FA;;;SY)(A;;FA;;;BA)".into()
            };
            set_acl(&path, &acl)?;
        } else {
            set_acl(&path, &file_sddl(dir_acl))?;
        }
    }
    Ok(())
}

fn template(svc: &Service) -> String {
    format!(
        "# Settings for the {} service, KEY=value per line. Only Administrators, SYSTEM and that\n\
         # service can read this file. Secrets go in {} instead, one file each.\n",
        svc.name,
        data_root().join("credentials").join(svc.key).display()
    )
}

// --- Install and remove -------------------------------------------------------------------------

const ACCESS: ServiceAccess = ServiceAccess::QUERY_CONFIG
    .union(ServiceAccess::CHANGE_CONFIG)
    .union(ServiceAccess::QUERY_STATUS)
    .union(ServiceAccess::START)
    .union(ServiceAccess::STOP)
    .union(ServiceAccess::DELETE);

/// Both services log on as this built-in account. It has no password, and its profile already
/// exists, so the first start does not copy `C:\Users\Default`.
const LOCAL_SERVICE: &str = r"NT AUTHORITY\LocalService";

/// Creates the data folder with its ACLs (keeping what's in it), and registers or updates both
/// services to run the programs in `bin` (`current\` when that junction exists). Doesn't start
/// them. As Administrator. Returns what it did, one line each.
pub fn install(bin: &Path) -> Result<Vec<String>, String> {
    let mut done = Vec::new();
    for svc in SERVICES {
        let exe = bin.join(svc.exe);
        if !exe.is_file() {
            return Err(format!("{} is missing", exe.display()));
        }
    }
    let root = data_root();
    for e in layout() {
        let path: PathBuf = if e.path.is_empty() {
            root.clone()
        } else {
            root.join(e.path)
        };
        if e.dir {
            std::fs::create_dir_all(&path)
                .map_err(|err| format!("can't create {}: {err}", path.display()))?;
        } else if !path.exists() {
            let svc = SERVICES
                .iter()
                .find(|s| s.env_file == e.path)
                .expect("a service's file");
            std::fs::write(&path, template(svc))
                .map_err(|err| format!("can't write {}: {err}", path.display()))?;
        }
        set_acl(&path, &e.sddl)?;
        if e.dir {
            tighten_existing(&path, e.path, &e.sddl)?;
        }
    }
    grant_release_rx(&release_root(bin))?;
    done.push(format!("{}: folders and permissions set", root.display()));

    let mgr = ServiceManager::local_computer(
        None::<&str>,
        ServiceManagerAccess::CONNECT | ServiceManagerAccess::CREATE_SERVICE,
    )
    .map_err(|e| format!("the service manager: {e} (run as Administrator)"))?;
    for svc in SERVICES {
        let info = ServiceInfo {
            name: svc.name.into(),
            display_name: svc.display.into(),
            service_type: ServiceType::OWN_PROCESS,
            start_type: ServiceStartType::AutoStart,
            error_control: ServiceErrorControl::Normal,
            executable_path: bin.join(svc.exe),
            launch_arguments: svc.args.iter().map(OsString::from).collect(),
            dependencies: vec![],
            account_name: Some(LOCAL_SERVICE.into()),
            // LocalService has no password. CreateServiceW accepts NULL or an empty string.
            // ChangeServiceConfigW treats NULL as "leave the password unchanged", so an empty
            // string is what actually clears a previous account's password on re-install.
            account_password: Some("".into()),
        };
        let (s, verb) = match mgr.open_service(svc.name, ACCESS) {
            Ok(s) => {
                s.change_config(&info)
                    .map_err(|e| format!("{}: {e}", svc.name))?;
                (s, "updated")
            }
            Err(_) => (
                mgr.create_service(&info, ACCESS)
                    .map_err(|e| format!("can't create the {} service: {e}", svc.name))?,
                "registered",
            ),
        };
        let restart = |secs| ServiceAction {
            action_type: ServiceActionType::Restart,
            delay: Duration::from_secs(secs),
        };
        s.set_description(svc.description)
            .and_then(|()| s.set_delayed_auto_start(true))
            .and_then(|()| s.set_config_service_sid_info(ServiceSidType::Unrestricted))
            .and_then(|()| {
                s.update_failure_actions(ServiceFailureActions {
                    reset_period: ServiceFailureResetPeriod::After(Duration::from_secs(86_400)),
                    reboot_msg: None,
                    command: None,
                    actions: Some(vec![restart(5), restart(5), restart(60)]),
                })
            })
            .and_then(|()| s.set_failure_actions_on_non_crash_failures(true))
            .map_err(|e| format!("{}: {e}", svc.name))?;
        register_event_source(svc.name)?;
        done.push(format!(
            "{}: {verb}, runs {} {} as {LOCAL_SERVICE} (SID NT SERVICE\\{}), restarts after a failure",
            svc.name,
            bin.join(svc.exe).display(),
            svc.args.join(" "),
            svc.name
        ));
    }
    Ok(done)
}

/// Stops and removes both services and their Event Log sources. The data folder stays.
pub fn remove() -> Result<Vec<String>, String> {
    let mut done = Vec::new();
    let mgr = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT)
        .map_err(|e| format!("the service manager: {e} (run as Administrator)"))?;
    for svc in SERVICES {
        if let Ok(s) = mgr.open_service(svc.name, ACCESS) {
            if s.query_status()
                .is_ok_and(|st| st.current_state != ServiceState::Stopped)
            {
                let _ = s.stop();
                for _ in 0..60 {
                    if s.query_status()
                        .is_ok_and(|st| st.current_state == ServiceState::Stopped)
                    {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(500));
                }
            }
            s.delete()
                .map_err(|e| format!("can't remove {}: {e}", svc.name))?;
            done.push(format!("{}: removed", svc.name));
        }
        remove_event_source(svc.name);
    }
    done.push(format!("{} was kept", data_root().display()));
    Ok(done)
}
