// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! The parts that talk to Windows: the service manager, ACLs, the Event Log, the registry and
//! the standard handles.

use std::ffi::OsString;
use std::fs::{File, OpenOptions};
use std::os::windows::fs::OpenOptionsExt as _;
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
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_ACCESS_DENIED, GetLastError, LocalFree, STILL_ACTIVE,
};
use windows_sys::Win32::Security::Authorization::{
    ConvertSecurityDescriptorToStringSecurityDescriptorW,
    ConvertStringSecurityDescriptorToSecurityDescriptorW, ConvertStringSidToSidW,
    EXPLICIT_ACCESS_W, GetNamedSecurityInfoW, SDDL_REVISION_1, SE_FILE_OBJECT, SET_ACCESS,
    SetEntriesInAclW, SetNamedSecurityInfoW, TRUSTEE_IS_SID, TRUSTEE_IS_USER, TRUSTEE_W,
};
use windows_sys::Win32::Security::{
    ACL, CheckTokenMembership, DACL_SECURITY_INFORMATION, GetSecurityDescriptorDacl,
    GetTokenInformation, LookupAccountSidW, PROTECTED_DACL_SECURITY_INFORMATION,
    PSECURITY_DESCRIPTOR, PSID, SUB_CONTAINERS_AND_OBJECTS_INHERIT, TOKEN_QUERY, TOKEN_USER,
    TokenUser,
};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
    FILE_GENERIC_EXECUTE, FILE_GENERIC_READ, GetDiskFreeSpaceExW, GetFileAttributesW,
    INVALID_FILE_ATTRIBUTES,
};
use windows_sys::Win32::System::Console::{STD_ERROR_HANDLE, STD_OUTPUT_HANDLE, SetStdHandle};
use windows_sys::Win32::System::EventLog::{
    DeregisterEventSource, EVENTLOG_ERROR_TYPE, EVENTLOG_INFORMATION_TYPE, RegisterEventSourceW,
    ReportEventW,
};
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_LOCAL_MACHINE, KEY_SET_VALUE, REG_DWORD, REG_EXPAND_SZ, REG_OPTION_NON_VOLATILE,
    RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegGetValueW,
    RegSetValueExW,
};

use windows_sys::Win32::System::IO::DeviceIoControl;
use windows_sys::Win32::System::Ioctl::FSCTL_SET_REPARSE_POINT;
use windows_sys::Win32::System::Services::{
    ChangeServiceConfigW, SERVICE_AUTO_START, SERVICE_DEMAND_START, SERVICE_DISABLED,
    SERVICE_NO_CHANGE,
};
use windows_sys::Win32::System::SystemInformation::GetTickCount64;
use windows_sys::Win32::System::SystemServices::IO_REPARSE_TAG_MOUNT_POINT;
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetExitCodeProcess, OpenProcess, OpenProcessToken,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE, TerminateProcess,
};

use crate::{
    BACKUP, EXTERNALS, External, SERVICES, Service, data_root, file_sddl, layout, log_file_sddl,
    log_name, parse_env, release_root, service_path, service_sid, settings_set_pgpassword,
    stale_logs,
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
    if let Err(e) = start_logs(svc.key, &data_root().join("logs")) {
        report_event(
            svc.name,
            true,
            &format!("{}: no log file ({e}); output is lost", svc.display),
        );
    }
    let own = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_default();
    // SAFETY: on Windows the process environment is guarded by a lock inside Windows and Rust's
    // own, so setting it while the service manager's threads exist is sound; none of them read
    // it. The service's own runtime starts after this.
    unsafe {
        for (k, v) in environment(svc, &own)? {
            match v {
                Some(v) => std::env::set_var(k, v),
                None => std::env::remove_var(k),
            }
        }
    }
    Ok(())
}

/// Gives a command the environment the service `svc` runs in, for an Administrator who runs the
/// service's program (in the folder `own`) by hand.
pub fn dress(svc: &Service, own: &Path, cmd: &mut std::process::Command) -> Result<(), String> {
    for (k, v) in environment(svc, own)? {
        match v {
            Some(v) => cmd.env(k, v),
            None => cmd.env_remove(k),
        };
    }
    Ok(())
}

/// The variables a service gets beside this process's own; `None` takes one away.
fn environment(svc: &Service, own: &Path) -> Result<Vec<(String, Option<OsString>)>, String> {
    let root = data_root();
    let file = root.join(svc.env_file);
    let text = std::fs::read_to_string(&file)
        .map_err(|e| format!("can't read {}: {e}", file.display()))?;
    let pairs = parse_env(&text).map_err(|e| format!("{}: {e}", file.display()))?;
    let get = |k: &str| {
        pairs
            .iter()
            .rev()
            .find(|(n, _)| n.eq_ignore_ascii_case(k))
            .map(|(_, v)| v.clone())
            .or_else(|| std::env::var(k).ok())
    };
    let mut v: Vec<(String, Option<OsString>)> = Vec::new();
    for (k, rel) in svc.defaults {
        if get(k).is_none() {
            v.push((k.to_string(), Some(root.join(rel).into())));
        }
    }
    let creds = root.join("credentials").join(svc.key);
    // libpq prefers PGPASSWORD over PGPASSFILE. Drop a machine-wide leftover unless the
    // settings file asked for it, so pg_dump reads credentials\backup\pgpass.
    if !settings_set_pgpassword(pairs.iter().map(|(k, _)| k.as_str())) {
        v.push(("PGPASSWORD".into(), None));
    }
    if svc.key == BACKUP.key && get("PGPASSFILE").is_none() {
        v.push(("PGPASSFILE".into(), Some(creds.join("pgpass").into())));
    }
    v.push(("CREDENTIALS_DIRECTORY".into(), Some(creds.into())));
    let path = service_path(get("SOVREL_PATH").as_deref(), own, get("PATH").as_deref());
    v.extend(pairs.into_iter().map(|(k, val)| (k, Some(val.into()))));
    v.push(("PATH".into(), Some(path.into())));
    // Which commands Sovrel's hints and the IT page name (core-api's install.rs).
    v.push(("SOVREL_INSTALL".into(), Some("windows".into())));
    Ok(v)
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

/// Sends this process's output to today's `logs\<key>-<day>.log`, for a run without a window
/// (the scheduled update check).
pub fn log_to(key: &str) -> Result<(), String> {
    roll(key, &data_root().join("logs"))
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
        let exe = bin.join(svc.exe);
        let args = svc.args.iter().map(OsString::from).collect();
        let verb = register(
            &mgr,
            svc.name,
            svc.display,
            svc.description,
            exe.clone(),
            args,
        )?;
        register_event_source(svc.name)?;
        done.push(format!(
            "{}: {verb}, runs {} {} as {LOCAL_SERVICE} (SID NT SERVICE\\{}), restarts after a failure",
            svc.name,
            exe.display(),
            svc.args.join(" "),
            svc.name
        ));
    }
    Ok(done)
}

/// Registers or updates a vendor's program as a service with the same account, SID type and
/// restarts as Sovrel's own. Doesn't start it.
pub fn install_external(svc: &External, exe: &Path, args: Vec<OsString>) -> Result<(), String> {
    let mgr = ServiceManager::local_computer(
        None::<&str>,
        ServiceManagerAccess::CONNECT | ServiceManagerAccess::CREATE_SERVICE,
    )
    .map_err(|e| format!("the service manager: {} (run as Administrator)", why(&e)))?;
    register(
        &mgr,
        svc.name,
        svc.display,
        svc.description,
        exe.to_path_buf(),
        args,
    )?;
    Ok(())
}

/// Creates the service, or brings an existing one to this configuration.
fn register(
    mgr: &ServiceManager,
    name: &str,
    display: &str,
    description: &str,
    exe: PathBuf,
    args: Vec<OsString>,
) -> Result<&'static str, String> {
    let info = ServiceInfo {
        name: name.into(),
        display_name: display.into(),
        service_type: ServiceType::OWN_PROCESS,
        start_type: ServiceStartType::AutoStart,
        error_control: ServiceErrorControl::Normal,
        executable_path: exe,
        launch_arguments: args,
        dependencies: vec![],
        account_name: Some(LOCAL_SERVICE.into()),
        // LocalService has no password. CreateServiceW accepts NULL or an empty string.
        // ChangeServiceConfigW treats NULL as "leave the password unchanged", so an empty
        // string is what actually clears a previous account's password on re-install.
        account_password: Some("".into()),
    };
    let (s, verb) = match mgr.open_service(name, ACCESS) {
        Ok(s) => {
            s.change_config(&info)
                .map_err(|e| format!("{name}: {}", why(&e)))?;
            (s, "updated")
        }
        Err(_) => (
            mgr.create_service(&info, ACCESS)
                .map_err(|e| format!("can't create the {name} service: {}", why(&e)))?,
            "registered",
        ),
    };
    let restart = |secs| ServiceAction {
        action_type: ServiceActionType::Restart,
        delay: Duration::from_secs(secs),
    };
    s.set_description(description)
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
        .map_err(|e| format!("{name}: {}", why(&e)))?;
    Ok(verb)
}

/// The crate's own message for a Windows error is only "IO error in winapi call".
fn why(e: &windows_service::Error) -> String {
    match e {
        windows_service::Error::Winapi(io) => io.to_string(),
        other => other.to_string(),
    }
}

// --- Starting, stopping and asking --------------------------------------------------------------

/// How a service stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct State {
    pub running: bool,
    /// Starts with Windows.
    pub auto: bool,
}

fn open(name: &str, access: ServiceAccess) -> Result<windows_service::service::Service, String> {
    ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT)
        .and_then(|m| m.open_service(name, access))
        .map_err(|e| format!("the {name} service: {}", why(&e)))
}

/// `None` when there is no such service (or this user may not ask).
pub fn state(name: &str) -> Option<State> {
    let s = open(
        name,
        ServiceAccess::QUERY_STATUS | ServiceAccess::QUERY_CONFIG,
    )
    .ok()?;
    Some(State {
        running: s.query_status().ok()?.current_state == ServiceState::Running,
        auto: s.query_config().ok()?.start_type == ServiceStartType::AutoStart,
    })
}

/// Starts a service and waits until it runs. One that already runs is left alone.
pub fn start(name: &str, wait: Duration) -> Result<(), String> {
    let s = open(name, ServiceAccess::QUERY_STATUS | ServiceAccess::START)?;
    let ask = || {
        s.query_status()
            .map_err(|e| format!("the {name} service: {}", why(&e)))
    };
    match ask()?.current_state {
        ServiceState::Running => return Ok(()),
        ServiceState::StartPending => {}
        _ => s
            .start::<&str>(&[])
            .map_err(|e| format!("can't start the {name} service: {}", why(&e)))?,
    }
    let deadline = std::time::Instant::now() + wait;
    loop {
        let now = ask()?;
        match now.current_state {
            ServiceState::Running => return Ok(()),
            ServiceState::Stopped => {
                return Err(format!(
                    "the {name} service stopped while starting ({:?})",
                    now.exit_code
                ));
            }
            _ if std::time::Instant::now() > deadline => {
                return Err(format!(
                    "the {name} service didn't start in {} s",
                    wait.as_secs()
                ));
            }
            _ => std::thread::sleep(Duration::from_millis(500)),
        }
    }
}

/// Stops a service and waits until it has. One that is stopped, or isn't there, is fine.
pub fn stop(name: &str, wait: Duration) -> Result<(), String> {
    if state(name).is_none() {
        return Ok(());
    }
    let s = open(name, ServiceAccess::QUERY_STATUS | ServiceAccess::STOP)?;
    let deadline = std::time::Instant::now() + wait;
    let mut asked = false;
    loop {
        let now = s
            .query_status()
            .map_err(|e| format!("the {name} service: {}", why(&e)))?
            .current_state;
        if now == ServiceState::Stopped {
            return Ok(());
        }
        if !asked && now != ServiceState::StopPending {
            // Refused while it is still starting; asked again on the next turn.
            asked = s.stop().is_ok();
        }
        if std::time::Instant::now() > deadline {
            return Err(format!(
                "the {name} service didn't stop in {} s",
                wait.as_secs()
            ));
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

/// Stops Caddy or cloudflared, and ends its program if it hasn't stopped within `wait`. A Caddy in
/// CI once took over a minute. Neither keeps anything that ending it would lose: Caddy's own
/// systemd unit gives it 5 seconds. Returns whether it was ended. Not for Sovrel's own services
/// or PostgreSQL, which must finish what they write.
pub fn stop_or_end(svc: &External, wait: Duration) -> Result<bool, String> {
    let name = svc.name;
    let Err(slow) = stop(name, wait) else {
        return Ok(false);
    };
    let s = open(name, ServiceAccess::QUERY_STATUS)?;
    let ask = || {
        s.query_status()
            .map_err(|e| format!("the {name} service: {}", why(&e)))
    };
    let now = ask()?;
    if now.current_state == ServiceState::Stopped {
        return Ok(false);
    }
    let pid = now.process_id.filter(|p| *p != 0).ok_or(&slow)?;
    // SAFETY: the process id is the service manager's own for this service; the handle is
    // checked, and closed once.
    let ended = unsafe {
        let h = OpenProcess(PROCESS_TERMINATE, 0, pid);
        if h.is_null() {
            false
        } else {
            let ok = TerminateProcess(h, 1) != 0;
            CloseHandle(h);
            ok
        }
    };
    if !ended {
        return Err(format!("{slow}, and its program couldn't be ended"));
    }
    // Until the service manager has noticed: stopped, or already started again as after any crash.
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    loop {
        let now = ask()?;
        if now.current_state == ServiceState::Stopped || now.process_id != Some(pid) {
            return Ok(true);
        }
        if std::time::Instant::now() > deadline {
            return Err(format!("{slow}, and its program is still there"));
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// When a service starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Start {
    /// With Windows.
    Auto,
    /// Only when something starts it.
    Manual,
    /// Not at all: the service manager's own restart after a crash is refused too.
    Disabled,
}

/// Changes when a service starts, and nothing else about it.
pub fn set_start(name: &str, how: Start) -> Result<(), String> {
    let s = open(name, ServiceAccess::CHANGE_CONFIG)?;
    let kind = match how {
        Start::Auto => SERVICE_AUTO_START,
        Start::Manual => SERVICE_DEMAND_START,
        Start::Disabled => SERVICE_DISABLED,
    };
    // SAFETY: a valid handle with the right access; null leaves a setting as it is.
    let ok = unsafe {
        ChangeServiceConfigW(
            s.raw_handle(),
            SERVICE_NO_CHANGE,
            kind,
            SERVICE_NO_CHANGE,
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null_mut(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
        )
    };
    if ok == 0 {
        return Err(format!("the {name} service: {}", last_error()));
    }
    Ok(())
}

/// Whether a process with this id runs.
pub fn process_alive(pid: u32) -> bool {
    // SAFETY: plain calls; the handle is closed.
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            // One this account may not ask about is still there.
            return GetLastError() == ERROR_ACCESS_DENIED;
        }
        let mut code = 0u32;
        let ok = GetExitCodeProcess(h, &mut code);
        CloseHandle(h);
        ok != 0 && code == STILL_ACTIVE as u32
    }
}

/// Points the junction `link` at the folder `target`, making the junction when it isn't there.
/// An existing one is changed in one step, so there is no moment without it.
pub fn point_junction(link: &Path, target: &Path) -> Result<(), String> {
    let fail = |e: String| {
        format!(
            "can't point {} at {}: {e}",
            link.display(),
            target.display()
        )
    };
    if !target.is_dir() {
        return Err(fail("no such folder".into()));
    }
    if std::fs::symlink_metadata(link).is_err() {
        std::fs::create_dir(link).map_err(|e| fail(e.to_string()))?;
    } else if std::fs::read_link(link).is_err() {
        return Err(fail("it is a folder, not a junction".into()));
    }
    let shown = win_path(target);
    let shown = shown.strip_prefix(r"\\?\").unwrap_or(&shown);
    let substitute: Vec<u16> = format!(r"\??\{shown}").encode_utf16().collect();
    let print: Vec<u16> = shown.encode_utf16().collect();
    let bytes = |n: usize| (n * 2) as u16;
    // REPARSE_DATA_BUFFER for a mount point: the tag, the data's length, the offsets and lengths
    // of both names, and the names, each NUL-terminated.
    let mut b: Vec<u8> = Vec::new();
    b.extend(IO_REPARSE_TAG_MOUNT_POINT.to_le_bytes());
    b.extend((8 + bytes(substitute.len() + 1) + bytes(print.len() + 1)).to_le_bytes());
    b.extend(0u16.to_le_bytes());
    b.extend(0u16.to_le_bytes());
    b.extend(bytes(substitute.len()).to_le_bytes());
    b.extend(bytes(substitute.len() + 1).to_le_bytes());
    b.extend(bytes(print.len()).to_le_bytes());
    for name in [&substitute, &print] {
        b.extend(name.iter().chain(&[0]).flat_map(|c| c.to_le_bytes()));
    }
    let f = OpenOptions::new()
        .write(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
        .open(link)
        .map_err(|e| fail(e.to_string()))?;
    let mut returned = 0u32;
    // SAFETY: an open handle, and a buffer with its size.
    let ok = unsafe {
        DeviceIoControl(
            f.as_raw_handle(),
            FSCTL_SET_REPARSE_POINT,
            b.as_ptr().cast(),
            b.len() as u32,
            std::ptr::null_mut(),
            0,
            &mut returned,
            std::ptr::null_mut(),
        )
    };
    if ok == 0 {
        return Err(fail(last_error()));
    }
    Ok(())
}

/// This process has Administrator rights now (elevated, not only a member of the group).
pub fn is_admin() -> bool {
    let sid = wide("S-1-5-32-544");
    let mut psid: PSID = std::ptr::null_mut();
    let mut member = 0;
    // SAFETY: a NUL-terminated string and valid out pointers; the SID is freed.
    unsafe {
        if ConvertStringSidToSidW(sid.as_ptr(), &mut psid) == 0 {
            return false;
        }
        let ok = CheckTokenMembership(std::ptr::null_mut(), psid, &mut member);
        LocalFree(psid);
        ok != 0 && member != 0
    }
}

/// The account this process runs as: its domain (the computer's name for a local account) and
/// its name. From Windows itself: `USERDOMAIN` is `WORKGROUP` over SSH, which is no account.
pub fn account() -> Option<(String, String)> {
    let mut token = std::ptr::null_mut();
    // SAFETY: a valid out pointer; the token is closed below.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
        return None;
    }
    // A TOKEN_USER with its SID behind it (68 bytes at most), in u64s so it is aligned.
    let mut user = [0u64; 32];
    let mut len = 0;
    // SAFETY: the buffer is as long as the size given, and the token is open.
    let ok = unsafe {
        let ok = GetTokenInformation(
            token,
            TokenUser,
            user.as_mut_ptr().cast(),
            std::mem::size_of_val(&user) as u32,
            &mut len,
        );
        CloseHandle(token);
        ok
    };
    if ok == 0 {
        return None;
    }
    let (mut name, mut domain) = ([0u16; 257], [0u16; 257]);
    let (mut name_len, mut domain_len) = (name.len() as u32, domain.len() as u32);
    let mut kind = 0;
    // SAFETY: Windows filled the buffer with a TOKEN_USER whose SID points into it, and the
    // lengths are the buffers' own.
    let ok = unsafe {
        let sid = (*user.as_ptr().cast::<TOKEN_USER>()).User.Sid;
        LookupAccountSidW(
            std::ptr::null(),
            sid,
            name.as_mut_ptr(),
            &mut name_len,
            domain.as_mut_ptr(),
            &mut domain_len,
            &mut kind,
        )
    };
    // On success the lengths don't count the closing NUL.
    (ok != 0).then(|| {
        (
            String::from_utf16_lossy(&domain[..domain_len as usize]),
            String::from_utf16_lossy(&name[..name_len as usize]),
        )
    })
}

/// How long ago Windows started.
pub fn uptime() -> Duration {
    // SAFETY: no arguments; it only reads a counter.
    Duration::from_millis(unsafe { GetTickCount64() })
}

/// Free space for this user on the volume that holds `path`, which must exist.
pub fn free_bytes(path: &Path) -> Option<u64> {
    let p = wide(&path.display().to_string());
    let mut free = 0u64;
    // SAFETY: a NUL-terminated string and a valid out pointer; the other two may be null.
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            p.as_ptr(),
            &mut free,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    (ok != 0).then_some(free)
}

/// A text or number value under `HKEY_LOCAL_MACHINE`, as text.
pub fn registry_value(key: &str, name: &str) -> Option<String> {
    let (key, name) = (wide(key), wide(name));
    let mut kind = 0u32;
    let mut buf = [0u16; 1024];
    let mut size = std::mem::size_of_val(&buf) as u32;
    // SAFETY: NUL-terminated strings, and a buffer with its size in bytes.
    let rc = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_SZ | RRF_RT_REG_DWORD,
            &mut kind,
            buf.as_mut_ptr().cast(),
            &mut size,
        )
    };
    if rc != 0 {
        return None;
    }
    if kind == REG_DWORD {
        return Some((u32::from(buf[0]) | (u32::from(buf[1]) << 16)).to_string());
    }
    let text = &buf[..size as usize / 2];
    let end = text.iter().position(|c| *c == 0).unwrap_or(text.len());
    Some(String::from_utf16_lossy(&text[..end]))
}

/// Read and execute for the backup service on `path` and everything under it (PostgreSQL's
/// programs, for `pg_dump`).
pub fn grant_backup_rx(path: &Path) -> Result<(), String> {
    grant_tree(
        path,
        &[service_sid(BACKUP.name)],
        FILE_GENERIC_READ | FILE_GENERIC_EXECUTE,
    )
}

/// What in the data folder is missing, or has other permissions than [`layout`] gives it.
pub fn layout_problems() -> Vec<String> {
    let root = data_root();
    let mut v = Vec::new();
    for e in layout() {
        let path = if e.path.is_empty() {
            root.clone()
        } else {
            root.join(e.path)
        };
        if !path.exists() {
            v.push(format!("{} is missing", path.display()));
            continue;
        }
        match (current_dacl(&path), canonical_dacl(&e.sddl)) {
            (Ok(now), Ok(want)) if now == want => {}
            (Ok(_), Ok(_)) => v.push(format!(
                "{} has other permissions than setup gives it",
                path.display()
            )),
            (Err(e), _) | (_, Err(e)) => v.push(e),
        }
    }
    v
}

/// Whether a DACL is protected, and its entries, as Windows writes them.
type Dacl = (bool, String);

/// # Safety
/// `sd` must be a valid security descriptor.
unsafe fn dacl_text(sd: PSECURITY_DESCRIPTOR) -> Result<Dacl, String> {
    let mut text: *mut u16 = std::ptr::null_mut();
    // SAFETY: `sd` is valid by contract; the returned string is NUL-terminated and freed here.
    let s = unsafe {
        if ConvertSecurityDescriptorToStringSecurityDescriptorW(
            sd,
            SDDL_REVISION_1,
            DACL_SECURITY_INFORMATION,
            &mut text,
            std::ptr::null_mut(),
        ) == 0
        {
            return Err(last_error());
        }
        let mut len = 0;
        while *text.add(len) != 0 {
            len += 1;
        }
        let s = String::from_utf16_lossy(std::slice::from_raw_parts(text, len));
        LocalFree(text.cast());
        s
    };
    // "D:PAI(A;;FA;;;SY)…": the flags, then the entries. AI only says how it was written.
    let (flags, entries) = s.split_at(s.find('(').unwrap_or(s.len()));
    let flags = flags.strip_prefix("D:").unwrap_or(flags);
    Ok((flags.starts_with('P'), entries.to_string()))
}

fn canonical_dacl(sddl: &str) -> Result<Dacl, String> {
    let s = wide(sddl);
    let mut sd: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
    // SAFETY: a NUL-terminated string and a valid out pointer; the descriptor is freed.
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
        let text = dacl_text(sd);
        LocalFree(sd);
        text
    }
}

fn current_dacl(path: &Path) -> Result<Dacl, String> {
    let p = wide(&win_path(path));
    let mut sd: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
    // SAFETY: a NUL-terminated path and a valid out pointer; the descriptor is freed.
    unsafe {
        let rc = GetNamedSecurityInfoW(
            p.as_ptr(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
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
        let text = dacl_text(sd);
        LocalFree(sd);
        text
    }
}

/// Stops and removes Caddy's or the tunnel's service. False when it isn't there.
pub fn remove_external(svc: &External) -> Result<bool, String> {
    let mgr = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT)
        .map_err(|e| format!("the service manager: {e} (run as Administrator)"))?;
    let Ok(s) = mgr.open_service(svc.name, ACCESS) else {
        return Ok(false);
    };
    let _ = stop(svc.name, Duration::from_secs(30));
    s.delete()
        .map_err(|e| format!("can't remove {}: {}", svc.name, why(&e)))?;
    Ok(true)
}

/// Stops and removes the services (Sovrel's two, and Caddy's and the tunnel's where setup made
/// them) and their Event Log sources. The data folder stays.
pub fn remove() -> Result<Vec<String>, String> {
    let mut done = Vec::new();
    let mgr = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT)
        .map_err(|e| format!("the service manager: {e} (run as Administrator)"))?;
    let names = EXTERNALS
        .iter()
        .map(|e| e.name)
        .chain(SERVICES.iter().map(|s| s.name));
    for name in names {
        if let Ok(s) = mgr.open_service(name, ACCESS) {
            // One that won't stop in time is still deleted, once its process ends.
            let _ = stop(name, Duration::from_secs(30));
            s.delete()
                .map_err(|e| format!("can't remove {name}: {}", why(&e)))?;
            done.push(format!("{name}: removed"));
        }
    }
    for svc in SERVICES {
        remove_event_source(svc.name);
    }
    done.push(format!("{} was kept", data_root().display()));
    Ok(done)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permissions_are_set_and_compared() {
        let dir = std::env::temp_dir().join(format!("sovrel-acl-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // This user keeps control of the folder, so the test can delete it.
        let ours = "D:P(A;OICI;FA;;;WD)(A;OICI;FR;;;BA)";
        assert_ne!(current_dacl(&dir).unwrap(), canonical_dacl(ours).unwrap());
        set_acl(&dir, ours).unwrap();
        assert_eq!(current_dacl(&dir).unwrap(), canonical_dacl(ours).unwrap());
        // Every folder's rights survive the round trip through Windows.
        for e in layout() {
            assert!(canonical_dacl(&e.sddl).unwrap().0, "{} inherits", e.path);
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_junction_moves_in_place() {
        let dir = std::env::temp_dir().join(format!("sovrel-junction-{}", std::process::id()));
        let (a, b, link) = (dir.join("a"), dir.join("b"), dir.join("current"));
        for (d, text) in [(&a, "a"), (&b, "b")] {
            std::fs::create_dir_all(d).unwrap();
            std::fs::write(d.join("x"), text).unwrap();
        }
        point_junction(&link, &a).unwrap();
        assert_eq!(std::fs::read_to_string(link.join("x")).unwrap(), "a");
        // A file open through it doesn't stand in the way: the running service's program.
        let open = File::open(link.join("x")).unwrap();
        point_junction(&link, &b).unwrap();
        drop(open);
        assert_eq!(std::fs::read_to_string(link.join("x")).unwrap(), "b");
        assert_eq!(
            std::fs::read_link(&link).unwrap().file_name(),
            b.file_name()
        );
        // One made by Windows itself (install.ps1 uses New-Item) is moved the same way.
        std::fs::remove_dir(&link).unwrap();
        let made = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .args([&link, &a])
            .output()
            .unwrap();
        assert!(made.status.success());
        point_junction(&link, &b).unwrap();
        assert_eq!(std::fs::read_to_string(link.join("x")).unwrap(), "b");
        // Never a real folder, and never at nothing.
        assert!(point_junction(&a, &b).is_err());
        assert!(point_junction(&link, &dir.join("none")).is_err());
        assert_eq!(std::fs::read_to_string(a.join("x")).unwrap(), "a");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn asking_windows() {
        let (domain, name) = account().unwrap();
        assert!(!domain.is_empty() && !name.is_empty());
        assert!(process_alive(std::process::id()));
        // Process ids are multiples of four.
        assert!(!process_alive(3_999_999_999));
        assert!(free_bytes(Path::new(r"C:\")).unwrap() > 0);
        let root = registry_value(
            r"SOFTWARE\Microsoft\Windows NT\CurrentVersion",
            "SystemRoot",
        );
        assert!(root.unwrap().to_lowercase().contains("windows"));
        let major = registry_value(
            r"SOFTWARE\Microsoft\Windows NT\CurrentVersion",
            "CurrentMajorVersionNumber",
        );
        assert_eq!(major.as_deref(), Some("10"));
        assert!(registry_value(r"SOFTWARE\Sovrel\NoSuchKey", "x").is_none());
        assert!(state("EventLog").unwrap().running);
        assert!(state("SovrelNoSuchService").is_none());
        stop("SovrelNoSuchService", Duration::from_secs(1)).unwrap();
    }
}
