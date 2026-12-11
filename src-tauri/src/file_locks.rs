//! Inspection tokens are capabilities, not evidence of user consent. The UI must
//! show the method, selected processes and data-loss warning before invoking unlock.
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use serde::Serialize;
use serde_json::json;
use tauri::State;

use crate::diagnostics::{Level, Operation, failure, record};

const TOKEN_SECONDS: u64 = 60;
const MAX_PROCESSES: usize = 128;
const MAX_TOKENS: usize = 512;

#[derive(Clone, Default)]
pub struct FileLockState {
    tokens: Arc<Mutex<HashMap<String, Permit>>>,
    gate: Arc<Mutex<()>>,
}

pub fn start_cleanup(state: FileLockState) {
    tauri::async_runtime::spawn(async move {
        let mut timer = tokio::time::interval(Duration::from_secs(5));
        loop {
            timer.tick().await;
            if let Ok(mut tokens) = state.tokens.lock() {
                tokens.retain(|_, permit| {
                    permit.issued.elapsed() < Duration::from_secs(TOKEN_SECONDS)
                });
            }
        }
    });
}

#[derive(Debug, Serialize)]
pub struct LockInspection {
    pub path: String,
    pub token: Option<String>,
    pub processes: Vec<LockProcess>,
    pub warnings: Vec<String>,
    pub method: &'static str,
    pub confirmation_required: bool,
    pub expires_in_seconds: u64,
    pub inspection_complete: bool,
    pub outcomes: Vec<UnlockOutcome>,
}

#[derive(Debug, Serialize)]
pub struct LockProcess {
    pub pid: u32,
    pub name: Option<String>,
    pub executable: Option<String>,
    pub command_line: Option<String>,
    pub user: Option<String>,
    pub parent_pid: Option<u32>,
    pub started_at: Option<String>,
    pub service_name: Option<String>,
    pub can_unlock: bool,
    pub blocked_reason: Option<String>,
    pub token: Option<String>,
    pub details: ProcessDetails,
    pub warnings: Vec<String>,
    #[cfg(target_os = "macos")]
    #[serde(skip)]
    application: Option<objc2::rc::Retained<objc2_app_kit::NSRunningApplication>>,
}

#[derive(Debug, Default, Serialize)]
pub struct ProcessDetails {
    pub creation_identity: Option<String>,
    pub session_id: Option<u32>,
    pub application_type: Option<String>,
    pub restartable: Option<bool>,
}

#[derive(Debug, Serialize)]
pub struct UnlockOutcome {
    pub pid: u32,
    pub status: &'static str,
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Identity {
    pid: u32,
    created: String,
    executable: String,
    user: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct FileIdentity(u64, u64);

struct Permit {
    path: PathBuf,
    file_id: FileIdentity,
    // Keep the inspected file alive so its inode/file ID cannot be recycled.
    _file: Arc<File>,
    targets: Vec<Identity>,
    issued: Instant,
    group: String,
    #[cfg(target_os = "macos")]
    applications: HashMap<u32, objc2::rc::Retained<objc2_app_kit::NSRunningApplication>>,
}

impl LockProcess {
    fn unknown(pid: u32) -> Self {
        Self {
            pid,
            name: None,
            executable: None,
            command_line: None,
            user: None,
            parent_pid: None,
            started_at: None,
            service_name: None,
            can_unlock: false,
            blocked_reason: Some("fileLockDetailsUnavailable".into()),
            token: None,
            details: ProcessDetails::default(),
            warnings: Vec::new(),
            #[cfg(target_os = "macos")]
            application: None,
        }
    }

    fn identity(&self) -> Option<Identity> {
        Some(Identity {
            pid: self.pid,
            created: self.details.creation_identity.clone()?,
            executable: self.executable.clone()?,
            user: self.user.clone()?,
        })
    }

    fn block(&mut self, reason: &str) {
        self.can_unlock = false;
        self.blocked_reason = Some(reason.into());
    }
}

fn utc_millis(value: i64) -> Option<String> {
    chrono::DateTime::from_timestamp_millis(value)
        .map(|date| date.to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
}

#[track_caller]
fn detail_failure(pid: u32, error: impl std::fmt::Debug) -> String {
    failure("fileLockDetailsUnavailable", (pid, error))
}

fn protected_name(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "system"
            | "registry"
            | "smss.exe"
            | "csrss.exe"
            | "wininit.exe"
            | "winlogon.exe"
            | "services.exe"
            | "lsass.exe"
            | "svchost.exe"
            | "explorer.exe"
            | "dwm.exe"
            | "fontdrvhost.exe"
            | "sihost.exe"
            | "audiodg.exe"
            | "securityhealthservice.exe"
            | "msmpeng.exe"
            | "init"
            | "systemd"
            | "launchd"
            | "kernel_task"
            | "loginwindow"
            | "windowserver"
            | "dbus-daemon"
            | "dbus-broker"
            | "sshd"
            | "gnome-shell"
            | "plasmashell"
            | "kwin_wayland"
            | "xorg"
    )
}

// Missing/cyclic ancestry is unsafe; never end this app, its parents or children.
fn safe_ancestry(pid: u32, own: u32, parents: &HashMap<u32, u32>) -> bool {
    fn chain(start: u32, parents: &HashMap<u32, u32>) -> Option<HashSet<u32>> {
        let mut seen = HashSet::new();
        let mut current = start;
        for _ in 0..1024 {
            if current <= 1 {
                return Some(seen);
            }
            if !seen.insert(current) {
                return None;
            }
            current = *parents.get(&current)?;
        }
        None
    }
    if pid <= 4 || pid == own {
        return false;
    }
    match (chain(pid, parents), chain(own, parents)) {
        (Some(target), Some(ours)) => !target.contains(&own) && !ours.contains(&pid),
        _ => false,
    }
}

fn resolve_file(raw: &str) -> Result<(PathBuf, FileIdentity, Arc<File>), String> {
    if raw.is_empty() || raw.contains('\0') || !Path::new(raw).is_absolute() {
        return Err(failure(
            "fileLockInvalidPath",
            "expected absolute, nonempty file path",
        ));
    }
    let path = std::fs::canonicalize(raw).map_err(|error| failure("fileLockInvalidPath", error))?;
    if !std::fs::metadata(&path)
        .map_err(|error| failure("fileLockInvalidPath", error))?
        .is_file()
    {
        return Err(failure(
            "fileLockNotFile",
            "only regular files are supported",
        ));
    }
    let (file_id, file) = platform::file_identity(&path)?;
    Ok((path, file_id, Arc::new(file)))
}

fn random_token() -> Result<String, String> {
    let mut bytes = [0u8; 32];
    platform::random(&mut bytes)?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

fn take_permit(state: &FileLockState, token: &str) -> Result<Permit, String> {
    let mut tokens = state
        .tokens
        .lock()
        .map_err(|_| failure("fileLockStateUnavailable", "token mutex poisoned"))?;
    let permit = tokens
        .remove(token)
        .ok_or_else(|| failure("fileLockTokenInvalid", "unknown or consumed token"))?;
    // Consuming one selection invalidates all alternative selections from that inspection.
    tokens.retain(|_, other| other.group != permit.group);
    if permit.issued.elapsed() >= Duration::from_secs(TOKEN_SECONDS) {
        return Err(failure("fileLockTokenExpired", "inspection expired"));
    }
    Ok(permit)
}

fn private_fds(state: &FileLockState, extra: &File) -> Result<HashSet<u32>, String> {
    #[cfg(unix)]
    {
        use std::os::fd::AsRawFd;
        let tokens = state
            .tokens
            .lock()
            .map_err(|_| failure("fileLockStateUnavailable", "token mutex poisoned"))?;
        let mut fds: HashSet<_> = tokens
            .values()
            .map(|permit| permit._file.as_raw_fd() as u32)
            .collect();
        fds.insert(extra.as_raw_fd() as u32);
        Ok(fds)
    }
    #[cfg(not(unix))]
    {
        let _ = (state, extra);
        Ok(HashSet::new())
    }
}

fn inspect(state: &FileLockState, raw: &str) -> Result<LockInspection, String> {
    let (path, file_id, file) = resolve_file(raw)?;
    let mut result = platform::inspect(&path, &private_fds(state, &file)?)?;
    result.processes.sort_by_key(|process| process.pid);
    result.processes.dedup_by_key(|process| process.pid);
    for process in &result.processes {
        record(
            Level::Info,
            "file_locks.process",
            json!({
                "pid":process.pid,"name":process.name,"executable":process.executable,
                "user":process.user,"parent_pid":process.parent_pid,"started_at":process.started_at,
                "service":process.service_name,"details":process.details,"can_unlock":process.can_unlock,
                "blocked_reason":process.blocked_reason,"warnings":process.warnings
            }),
        );
    }
    if result.processes.len() > MAX_PROCESSES {
        result.processes.truncate(MAX_PROCESSES);
        result.inspection_complete = false;
        result.warnings.push("fileLockTooManyProcesses".into());
    }
    let mut tokens = state
        .tokens
        .lock()
        .map_err(|_| failure("fileLockStateUnavailable", "token mutex poisoned"))?;
    tokens.retain(|_, permit| {
        permit.issued.elapsed() < Duration::from_secs(TOKEN_SECONDS) && permit.path != path
    });
    let targets: Vec<_> = result
        .processes
        .iter()
        .filter(|process| process.can_unlock)
        .filter_map(LockProcess::identity)
        .collect();
    if result.inspection_complete && !targets.is_empty() {
        let group = random_token()?;
        if tokens.len() + targets.len() + 1 > MAX_TOKENS {
            tokens.clear();
        }
        let issued = Instant::now();
        #[cfg(target_os = "macos")]
        let applications: HashMap<_, _> = result
            .processes
            .iter()
            .filter_map(|process| {
                process
                    .application
                    .as_ref()
                    .map(|application| (process.pid, application.clone()))
            })
            .collect();
        let make_permit = |targets| Permit {
            path: path.clone(),
            file_id: file_id.clone(),
            _file: file.clone(),
            targets,
            issued,
            group: group.clone(),
            #[cfg(target_os = "macos")]
            applications: applications.clone(),
        };
        let all = random_token()?;
        tokens.insert(all.clone(), make_permit(targets));
        result.token = Some(all);
        for process in &mut result.processes {
            if process.can_unlock {
                if let Some(identity) = process.identity() {
                    let token = random_token()?;
                    tokens.insert(token.clone(), make_permit(vec![identity]));
                    process.token = Some(token);
                } else {
                    process.block("fileLockDetailsUnavailable");
                }
            }
        }
    } else if !result.inspection_complete {
        for process in &mut result.processes {
            process.block("fileLockIncompleteInspection");
        }
    }
    record(
        Level::Info,
        "file_locks.inspection.result",
        json!({
            "process_count": result.processes.len(), "permitted_count": result.processes.iter()
                .filter(|process| process.can_unlock).count(),
            "complete": result.inspection_complete, "warnings": result.warnings,
        }),
    );
    Ok(result)
}

fn empty_inspection(path: &Path, method: &'static str) -> LockInspection {
    LockInspection {
        path: path.to_string_lossy().into_owned(),
        token: None,
        processes: Vec::new(),
        warnings: vec![
            "fileLockDataLossWarning".into(),
            "fileLockSnapshotWarning".into(),
        ],
        method,
        confirmation_required: true,
        expires_in_seconds: TOKEN_SECONDS,
        inspection_complete: true,
        outcomes: Vec::new(),
    }
}

fn verify_path(permit: &Permit) -> Result<(), String> {
    let raw = permit
        .path
        .to_str()
        .ok_or_else(|| failure("fileLockPathChanged", "path encoding changed"))?;
    let (path, identity, _) =
        resolve_file(raw).map_err(|error| failure("fileLockPathChanged", error))?;
    if path != permit.path || identity != permit.file_id {
        return Err(failure(
            "fileLockPathChanged",
            "canonical path or file identity differs",
        ));
    }
    Ok(())
}

fn verify_target<'a>(
    target: &Identity,
    current: &'a LockInspection,
) -> Result<&'a LockProcess, String> {
    let process = current
        .processes
        .iter()
        .find(|process| process.pid == target.pid)
        .ok_or_else(|| {
            failure(
                "fileLockProcessChanged",
                (target.pid, "no longer occupying file"),
            )
        })?;
    if process.identity().as_ref() != Some(target) {
        return Err(failure(
            "fileLockProcessChanged",
            (target.pid, "creation/owner/executable differs"),
        ));
    }
    if !current.inspection_complete || !process.can_unlock {
        return Err(failure(
            "fileLockUnsafeProcess",
            (target.pid, &process.blocked_reason),
        ));
    }
    Ok(process)
}

fn unlock(state: &FileLockState, token: &str) -> Result<LockInspection, String> {
    let permit = take_permit(state, token)?;
    record(
        Level::Info,
        "file_locks.unlock.authorized",
        json!({
            "pids": permit.targets.iter().map(|target| target.pid).collect::<Vec<_>>(),
            "method": platform::METHOD,
        }),
    );
    verify_path(&permit)?;
    let current = platform::inspect(&permit.path, &private_fds(state, &permit._file)?)?;
    // Validate the whole selection before making any process changes.
    for target in &permit.targets {
        verify_target(target, &current)?;
    }
    let mut outcomes = Vec::new();
    for target in &permit.targets {
        let result = (|| {
            verify_path(&permit)?;
            let current = platform::inspect(&permit.path, &private_fds(state, &permit._file)?)?;
            verify_target(target, &current)?;
            platform::end_process(target, &permit)
        })();
        record(
            if result.is_ok() {
                Level::Info
            } else {
                Level::Warn
            },
            "file_locks.unlock.process_result",
            json!({"pid": target.pid, "error": result.as_ref().err()}),
        );
        outcomes.push(UnlockOutcome {
            pid: target.pid,
            status: if result.is_ok() {
                "requested"
            } else {
                "failed"
            },
            error: result.err(),
        });
    }
    std::thread::sleep(Duration::from_millis(250));
    let path = permit.path.clone();
    drop(permit);
    let mut inspection = inspect(
        state,
        path.to_str()
            .ok_or_else(|| failure("fileLockPathChanged", "non-Unicode canonical path"))?,
    )?;
    if !inspection.processes.is_empty() {
        inspection.warnings.push("fileLockStillOccupied".into());
    }
    inspection.outcomes = outcomes;
    Ok(inspection)
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
mod platform {
    use super::*;
    use std::{
        io::{self, Read},
        os::unix::fs::{MetadataExt, OpenOptionsExt},
        process::{Command, Stdio},
    };

    #[cfg(target_os = "linux")]
    pub const METHOD: &str = "sigterm";
    #[cfg(target_os = "macos")]
    pub const METHOD: &str = "terminate_application";

    pub fn random(bytes: &mut [u8]) -> Result<(), String> {
        File::open("/dev/urandom")
            .and_then(|mut file| file.read_exact(bytes))
            .map_err(|error| failure("fileLockStateUnavailable", error))
    }

    pub fn file_identity(path: &Path) -> Result<(FileIdentity, File), String> {
        let file = std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW | libc::O_CLOEXEC)
            .open(path)
            .map_err(|error| failure("fileLockInvalidPath", error))?;
        let metadata = file
            .metadata()
            .map_err(|error| failure("fileLockInvalidPath", error))?;
        if !metadata.is_file() || metadata.ino() == 0 {
            return Err(failure(
                "fileLockNotFile",
                "unverifiable regular file identity",
            ));
        }
        Ok((FileIdentity(metadata.dev(), metadata.ino()), file))
    }

    fn bounded_read(reader: impl Read, limit: u64) -> io::Result<Vec<u8>> {
        let mut bytes = Vec::new();
        reader.take(limit + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > limit {
            return Err(io::Error::other("subprocess output limit exceeded"));
        }
        Ok(bytes)
    }

    fn lsof(path: &Path) -> Result<(Vec<u8>, bool), String> {
        let executable = ["/usr/sbin/lsof", "/usr/bin/lsof", "/sbin/lsof", "/bin/lsof"]
            .into_iter()
            .find(|candidate| Path::new(candidate).is_file())
            .ok_or_else(|| {
                failure(
                    "fileLockLsofRequired",
                    "lsof not installed at a system path",
                )
            })?;
        let mut child = Command::new(executable)
            .args(["-nP", "-F0pcuRfn", "--"])
            .arg(path)
            .env("LC_ALL", "C")
            .env_remove("LSOFDEVCACHE")
            .env_remove("LSOFPERSDCPATH")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| failure("fileLockInspectFailed", error))?;
        let stdout = child.stdout.take().expect("piped lsof stdout");
        let stderr = child.stderr.take().expect("piped lsof stderr");
        let out = std::thread::spawn(move || bounded_read(stdout, 2 * 1024 * 1024));
        let err = std::thread::spawn(move || bounded_read(stderr, 64 * 1024));
        let started = Instant::now();
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break Ok(status),
                Ok(None) if started.elapsed() < Duration::from_secs(10) => {
                    std::thread::sleep(Duration::from_millis(25))
                }
                result => {
                    // Only this backend-spawned helper is stopped on timeout; never a holder.
                    let _ = child.kill();
                    let _ = child.wait();
                    break Err(failure(
                        "fileLockInspectFailed",
                        ("lsof timeout/wait failure", result.err()),
                    ));
                }
            }
        };
        let output = out
            .join()
            .map_err(|_| failure("fileLockInspectFailed", "lsof output reader panicked"))?
            .map_err(|error| failure("fileLockInspectFailed", error));
        let errors = err
            .join()
            .map_err(|_| failure("fileLockInspectFailed", "lsof error reader panicked"))?
            .map_err(|error| failure("fileLockInspectFailed", error));
        let status = status?;
        let output = output?;
        let errors = errors?;
        if !status.success() && status.code() != Some(1) {
            return Err(failure(
                "fileLockInspectFailed",
                ("lsof exit", status.code(), String::from_utf8_lossy(&errors)),
            ));
        }
        if !errors.is_empty() {
            record(
                Level::Warn,
                "file_locks.lsof.partial",
                json!({
                    "exit_code":status.code(),"stderr_bytes":errors.len(),"stderr":String::from_utf8_lossy(&errors),
                }),
            );
        }
        Ok((output, errors.is_empty()))
    }

    #[derive(Default)]
    struct LsofProcess {
        pid: u32,
        name: Option<String>,
        user: Option<String>,
        parent: Option<u32>,
        visible_file: bool,
    }

    fn parse_lsof(
        bytes: &[u8],
        own_pid: u32,
        private_fds: &HashSet<u32>,
    ) -> Result<Vec<LsofProcess>, String> {
        let mut processes = Vec::new();
        let mut current: Option<LsofProcess> = None;
        for field in bytes.split(|byte| *byte == 0) {
            // lsof terminates process/file field sets with one extra newline.
            let field = field.strip_prefix(b"\n").unwrap_or(field);
            if field.is_empty() {
                continue;
            }
            let value = &field[1..];
            match field[0] {
                b'p' => {
                    if let Some(process) = current.take().filter(|process| process.visible_file) {
                        processes.push(process);
                    }
                    let pid = std::str::from_utf8(value)
                        .ok()
                        .and_then(|value| value.parse::<u32>().ok())
                        .filter(|pid| *pid != 0)
                        .ok_or_else(|| {
                            failure("fileLockInspectFailed", "invalid lsof PID field")
                        })?;
                    current = Some(LsofProcess {
                        pid,
                        ..Default::default()
                    });
                }
                b'c' | b'u' | b'R' | b'f' => {
                    let process = current.as_mut().ok_or_else(|| {
                        failure("fileLockInspectFailed", "lsof field without process")
                    })?;
                    let text = String::from_utf8_lossy(value).into_owned();
                    match field[0] {
                        b'c' => process.name = Some(text),
                        b'u' => process.user = Some(text),
                        b'R' => process.parent = text.parse().ok(),
                        b'f' => {
                            let private = process.pid == own_pid
                                && text
                                    .parse::<u32>()
                                    .ok()
                                    .is_some_and(|fd| private_fds.contains(&fd));
                            process.visible_file |= !private;
                        }
                        _ => unreachable!(),
                    }
                }
                _ => (),
            }
        }
        if let Some(process) = current.filter(|process| process.visible_file) {
            processes.push(process);
        }
        Ok(processes)
    }

    pub fn inspect(path: &Path, private_fds: &HashSet<u32>) -> Result<LockInspection, String> {
        let (output, complete) = lsof(path)?;
        let holders = parse_lsof(&output, std::process::id(), private_fds)?;
        let mut inspection = empty_inspection(path, METHOD);
        inspection.inspection_complete = complete;
        if holders.len() > MAX_PROCESSES {
            inspection.inspection_complete = false;
            inspection.warnings.push("fileLockTooManyProcesses".into());
        }
        inspection.warnings.push("fileLockVisibilityWarning".into());
        #[cfg(target_os = "linux")]
        inspection.warnings.push("fileLockSigtermWarning".into());
        if !complete {
            inspection.warnings.push("fileLockLsofWarning".into());
        }
        for holder in holders.into_iter().take(MAX_PROCESSES + 1) {
            let mut process = os_details(holder.pid);
            if process.name.is_none() {
                process.name = holder.name;
            }
            if process.user.is_none() {
                process.user = holder.user;
            }
            if process.parent_pid.is_none() {
                process.parent_pid = holder.parent;
            }
            if !process.warnings.is_empty() {
                record(
                    Level::Warn,
                    "file_locks.process.details_partial",
                    json!({
                        "pid":process.pid,"warnings":process.warnings,
                    }),
                );
            }
            inspection.processes.push(process);
        }
        Ok(inspection)
    }

    #[cfg(target_os = "linux")]
    #[derive(Debug)]
    struct ProcStat {
        parent: u32,
        session: u32,
        ticks: u64,
        state: char,
    }

    #[cfg(target_os = "linux")]
    fn parse_stat(text: &str) -> Option<ProcStat> {
        // comm may contain spaces and ')' characters; fields begin after its final ')'.
        let tail = text.get(text.rfind(')')? + 1..)?;
        let fields: Vec<_> = tail.split_ascii_whitespace().collect();
        Some(ProcStat {
            parent: fields.get(1)?.parse().ok()?,
            session: fields.get(3)?.parse().ok()?,
            ticks: fields.get(19)?.parse().ok()?,
            state: fields.first()?.chars().next()?,
        })
    }

    #[cfg(target_os = "linux")]
    fn read_stat(pid: u32) -> Result<ProcStat, String> {
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat"))
            .map_err(|error| detail_failure(pid, error))?;
        parse_stat(&stat).ok_or_else(|| detail_failure(pid, "invalid /proc stat"))
    }

    #[cfg(target_os = "linux")]
    fn ancestry(pid: u32) -> Result<HashMap<u32, u32>, String> {
        let mut parents = HashMap::new();
        for mut current in [pid, std::process::id()] {
            let mut seen = HashSet::new();
            for _ in 0..1024 {
                if current <= 1 {
                    break;
                }
                if !seen.insert(current) {
                    return Err(detail_failure(pid, "cyclic process ancestry"));
                }
                let parent = read_stat(current)?.parent;
                parents.insert(current, parent);
                current = parent;
            }
        }
        Ok(parents)
    }

    #[cfg(target_os = "linux")]
    fn pidfd(pid: u32) -> Result<std::os::fd::OwnedFd, String> {
        use std::os::fd::FromRawFd;
        let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, pid as libc::pid_t, 0u32) };
        if fd < 0 {
            return Err(failure(
                "fileLockPidfdUnavailable",
                (pid, io::Error::last_os_error()),
            ));
        }
        Ok(unsafe { std::os::fd::OwnedFd::from_raw_fd(fd as i32) })
    }

    #[cfg(target_os = "linux")]
    fn linux_details(pid: u32) -> Result<LockProcess, String> {
        let mut process = LockProcess::unknown(pid);
        let before = read_stat(pid)?;
        let status = std::fs::read_to_string(format!("/proc/{pid}/status"))
            .map_err(|error| detail_failure(pid, error))?;
        let field = |name: &str| status.lines().find_map(|line| line.strip_prefix(name));
        let uids = field("Uid:")
            .and_then(|text| {
                text.split_ascii_whitespace()
                    .map(str::parse::<u32>)
                    .collect::<Result<Vec<_>, _>>()
                    .ok()
            })
            .filter(|values| values.len() == 4)
            .ok_or_else(|| detail_failure(pid, "UIDs unavailable"))?;
        let caps_clear = ["CapPrm:", "CapEff:", "CapAmb:"].iter().all(|name| {
            field(name).and_then(|value| u64::from_str_radix(value.trim(), 16).ok()) == Some(0)
        });
        let boot = std::fs::read_to_string("/proc/sys/kernel/random/boot_id")
            .map_err(|error| detail_failure(pid, error))?;
        process.details.creation_identity = Some(format!("linux:{}:{}", boot.trim(), before.ticks));
        process.details.session_id = Some(before.session);
        process.parent_pid = Some(before.parent);
        process.user = Some(uids[1].to_string());
        let executable = std::fs::read_link(format!("/proc/{pid}/exe"))
            .map_err(|error| detail_failure(pid, error))?;
        let executable_text = executable
            .to_str()
            .ok_or_else(|| detail_failure(pid, "non-Unicode process executable"))?;
        process.executable = Some(executable_text.into());
        process.name = executable
            .file_name()
            .and_then(|value| value.to_str())
            .map(str::to_owned);
        match File::open(format!("/proc/{pid}/cmdline"))
            .and_then(|file| bounded_read(file, 64 * 1024))
        {
            Ok(bytes) => {
                process.command_line = Some(
                    bytes
                        .split(|byte| *byte == 0)
                        .filter(|part| !part.is_empty())
                        .map(|part| String::from_utf8_lossy(part).into_owned())
                        .collect::<Vec<_>>()
                        .join(" "),
                );
            }
            Err(error) => {
                process.warnings.push(detail_failure(pid, error));
            }
        }
        let clock = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
        let boot_seconds = std::fs::read_to_string("/proc/stat").ok().and_then(|stat| {
            stat.lines().find_map(|line| {
                line.strip_prefix("btime ")
                    .and_then(|text| text.parse::<u64>().ok())
            })
        });
        process.started_at = boot_seconds.and_then(|boot| {
            if clock <= 0 {
                return None;
            }
            boot.checked_mul(1000)?
                .checked_add(before.ticks.checked_mul(1000)? / clock as u64)
                .and_then(|millis| i64::try_from(millis).ok())
                .and_then(utc_millis)
        });
        if process.started_at.is_none() {
            process
                .warnings
                .push(detail_failure(pid, "wall-clock start time unavailable"));
        }
        let own_uid = unsafe { libc::geteuid() };
        let own_session = read_stat(std::process::id())?.session;
        let parents = ancestry(pid)?;
        let after = read_stat(pid)?;
        if before.ticks != after.ticks
            || before.parent != after.parent
            || before.session != after.session
        {
            process.block("fileLockProcessChanged");
        } else if own_uid == 0
            || unsafe { libc::getuid() } != own_uid
            || uids.iter().any(|uid| *uid != own_uid)
            || !caps_clear
            || matches!(after.state, 'Z' | 'X' | 'x')
            || before.parent <= 1
            || before.session == 0
            || before.session != own_session
            || executable_text.ends_with(" (deleted)")
            || process.name.as_deref().is_none_or(protected_name)
            || !safe_ancestry(pid, std::process::id(), &parents)
        {
            process.block("fileLockUnsafeProcess");
        } else {
            process.can_unlock = true;
            process.blocked_reason = None;
        }
        Ok(process)
    }

    #[cfg(target_os = "linux")]
    fn os_details(pid: u32) -> LockProcess {
        // Open before reading identity, and retain the descriptor until all details are collected.
        let pinned = pidfd(pid);
        let mut process = match linux_details(pid) {
            Ok(process) => process,
            Err(error) => {
                let mut process = LockProcess::unknown(pid);
                process.warnings.push(error);
                process
            }
        };
        if let Err(error) = pinned {
            process.block("fileLockPidfdUnavailable");
            process.warnings.push(error);
        }
        process
    }

    #[cfg(target_os = "linux")]
    pub fn end_process(target: &Identity, _permit: &Permit) -> Result<(), String> {
        use std::os::fd::AsRawFd;
        let fd = pidfd(target.pid)?;
        let current = linux_details(target.pid)?;
        if current.identity().as_ref() != Some(target) {
            return Err(failure(
                "fileLockProcessChanged",
                (target.pid, "pidfd identity differs"),
            ));
        }
        if !current.can_unlock {
            return Err(failure("fileLockUnsafeProcess", target.pid));
        }
        let mut poll = libc::pollfd {
            fd: fd.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        if unsafe { libc::poll(&mut poll, 1, 0) } != 0 {
            return Err(failure(
                "fileLockProcessChanged",
                (target.pid, "pidfd no longer live"),
            ));
        }
        let result = unsafe {
            libc::syscall(
                libc::SYS_pidfd_send_signal,
                fd.as_raw_fd(),
                libc::SIGTERM,
                std::ptr::null::<libc::siginfo_t>(),
                0u32,
            )
        };
        if result != 0 {
            return Err(failure(
                "fileLockUnlockFailed",
                (target.pid, io::Error::last_os_error()),
            ));
        }
        Ok(())
    }

    #[cfg(target_os = "macos")]
    fn mac_bsd_info(pid: u32) -> Result<libc::proc_bsdinfo, String> {
        let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
        let size = std::mem::size_of::<libc::proc_bsdinfo>();
        let result = unsafe {
            libc::proc_pidinfo(
                pid as i32,
                libc::PROC_PIDTBSDINFO,
                0,
                (&mut info as *mut libc::proc_bsdinfo).cast(),
                size as i32,
            )
        };
        if result != size as i32 || info.pbi_pid != pid {
            return Err(detail_failure(pid, io::Error::last_os_error()));
        }
        Ok(info)
    }

    #[cfg(target_os = "macos")]
    fn mac_ancestry(pid: u32) -> Result<HashMap<u32, u32>, String> {
        let mut parents = HashMap::new();
        for mut current in [pid, std::process::id()] {
            let mut seen = HashSet::new();
            for _ in 0..1024 {
                if current <= 1 {
                    break;
                }
                if !seen.insert(current) {
                    return Err(detail_failure(pid, "cyclic process ancestry"));
                }
                let parent = mac_bsd_info(current)?.pbi_ppid;
                parents.insert(current, parent);
                current = parent;
            }
        }
        Ok(parents)
    }

    #[cfg(target_os = "macos")]
    fn mac_details(pid: u32) -> Result<LockProcess, String> {
        use objc2_app_kit::{NSApplicationActivationPolicy, NSRunningApplication};
        let mut process = LockProcess::unknown(pid);
        let info = mac_bsd_info(pid)?;
        process.parent_pid = Some(info.pbi_ppid);
        process.user = Some(info.pbi_uid.to_string());
        process.name = Some(
            String::from_utf8_lossy(
                &info
                    .pbi_name
                    .iter()
                    .copied()
                    .take_while(|byte| *byte != 0)
                    .map(|byte| byte as u8)
                    .collect::<Vec<_>>(),
            )
            .into_owned(),
        );
        process.details.creation_identity = Some(format!(
            "macos:{}:{}",
            info.pbi_start_tvsec, info.pbi_start_tvusec
        ));
        process.started_at = info
            .pbi_start_tvsec
            .checked_mul(1000)
            .and_then(|millis| millis.checked_add(info.pbi_start_tvusec / 1000))
            .and_then(|millis| i64::try_from(millis).ok())
            .and_then(utc_millis);
        let mut path = vec![0u8; 4096];
        let count =
            unsafe { libc::proc_pidpath(pid as i32, path.as_mut_ptr().cast(), path.len() as u32) };
        if count > 0 {
            let end = path
                .iter()
                .position(|byte| *byte == 0)
                .unwrap_or(path.len());
            process.executable = Some(String::from_utf8_lossy(&path[..end]).into_owned());
        } else {
            return Err(detail_failure(pid, io::Error::last_os_error()));
        }
        process
            .warnings
            .push("fileLockCommandLineUnavailable".into());
        let session = unsafe { libc::getsid(pid as i32) };
        if session <= 0 {
            return Err(detail_failure(pid, io::Error::last_os_error()));
        }
        process.details.session_id = Some(session as u32);
        let Some(application) =
            NSRunningApplication::runningApplicationWithProcessIdentifier(pid as i32)
        else {
            process.block("fileLockAtomicSignalUnavailable");
            return Ok(process);
        };
        let Some(launch_date) = application.launchDate() else {
            process.block("fileLockAtomicSignalUnavailable");
            return Ok(process);
        };
        let launch = launch_date.timeIntervalSince1970();
        let native_launch =
            info.pbi_start_tvsec as f64 + info.pbi_start_tvusec as f64 / 1_000_000.0;
        let app_executable = application
            .executableURL()
            .and_then(|url| url.path())
            .map(|path| PathBuf::from(path.to_string()))
            .and_then(|path| path.canonicalize().ok());
        let native_executable = process
            .executable
            .as_ref()
            .and_then(|path| Path::new(path).canonicalize().ok());
        let bundle = application.bundleIdentifier().map(|name| name.to_string());
        let after = mac_bsd_info(pid)?;
        let user = unsafe { libc::geteuid() };
        let executable = process.executable.as_deref().unwrap_or("");
        let system_executable = ["/System/", "/usr/", "/bin/", "/sbin/", "/Library/Apple/"]
            .iter()
            .any(|root| executable.starts_with(root));
        if !launch.is_finite()
            || (launch - native_launch).abs() > 0.001
            || app_executable.is_none()
            || app_executable != native_executable
            || application.processIdentifier() != pid as i32
            || info.pbi_start_tvsec != after.pbi_start_tvsec
            || info.pbi_start_tvusec != after.pbi_start_tvusec
        {
            process.block("fileLockProcessChanged");
        } else if application.isTerminated()
            || !application.isFinishedLaunching()
            || application.activationPolicy() != NSApplicationActivationPolicy::Regular
            || bundle
                .as_deref()
                .is_none_or(|name| name.is_empty() || name.starts_with("com.apple."))
            || user == 0
            || unsafe { libc::getuid() } != user
            || [
                info.pbi_uid,
                info.pbi_ruid,
                info.pbi_svuid,
                after.pbi_uid,
                after.pbi_ruid,
                after.pbi_svuid,
            ]
            .iter()
            .any(|uid| *uid != user)
            || session != unsafe { libc::getsid(0) }
            || system_executable
            || process.name.as_deref().is_none_or(protected_name)
            || !safe_ancestry(pid, std::process::id(), &mac_ancestry(pid)?)
        {
            process.block("fileLockUnsafeProcess");
        } else {
            process.details.creation_identity = Some(format!(
                "macos:{}:{}:app:{:016x}",
                info.pbi_start_tvsec,
                info.pbi_start_tvusec,
                launch.to_bits()
            ));
            process.details.application_type = Some("gui_application".into());
            process.can_unlock = true;
            process.blocked_reason = None;
            process.application = Some(application);
        }
        Ok(process)
    }

    #[cfg(target_os = "macos")]
    fn os_details(pid: u32) -> LockProcess {
        objc2::rc::autoreleasepool(|_| match mac_details(pid) {
            Ok(process) => process,
            Err(error) => {
                let mut process = LockProcess::unknown(pid);
                process.warnings.push(error);
                process
            }
        })
    }

    #[cfg(target_os = "macos")]
    pub fn end_process(target: &Identity, permit: &Permit) -> Result<(), String> {
        objc2::rc::autoreleasepool(|_| {
            let retained = permit.applications.get(&target.pid).ok_or_else(|| {
                failure(
                    "fileLockAtomicSignalUnavailable",
                    (target.pid, "no retained application"),
                )
            })?;
            let current = mac_details(target.pid)?;
            if current.identity().as_ref() != Some(target)
                || current.application.as_deref() != Some(retained.as_ref())
            {
                return Err(failure(
                    "fileLockProcessChanged",
                    (target.pid, "application instance changed"),
                ));
            }
            if !current.can_unlock
                || retained.isTerminated()
                || retained.processIdentifier() != target.pid as i32
            {
                return Err(failure("fileLockUnsafeProcess", target.pid));
            }
            // isEqual: identifies the retained app instance. Never signal a bare PID.
            if !retained.terminate() {
                return Err(failure(
                    "fileLockUnlockFailed",
                    (target.pid, "normal quit request rejected"),
                ));
            }
            Ok(())
        })
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn parses_nul_fields_and_preserves_spaces_and_newlines() {
            let processes = parse_lsof(
                b"p9000\0cmy app\nname\0u1000\0R8000\0\nf12\0n/tmp/file with spaces\0\n",
                7000,
                &HashSet::new(),
            )
            .unwrap();
            assert_eq!(processes.len(), 1);
            assert_eq!(processes[0].pid, 9000);
            assert_eq!(processes[0].name.as_deref(), Some("my app\nname"));
            assert_eq!(processes[0].parent, Some(8000));
        }

        #[test]
        fn ignores_only_private_fds_not_genuine_self_references() {
            let private = HashSet::from([7, 8]);
            assert!(
                parse_lsof(b"p7000\0cself\0\nf7\0\nf8\0\n", 7000, &private)
                    .unwrap()
                    .is_empty()
            );
            assert_eq!(
                parse_lsof(b"p7000\0cself\0\nf7\0\nf9\0\n", 7000, &private)
                    .unwrap()
                    .len(),
                1
            );
            assert_eq!(
                parse_lsof(b"p9000\0cother\0\nf7\0\n", 7000, &private)
                    .unwrap()
                    .len(),
                1
            );
        }

        #[test]
        fn malformed_lsof_pid_is_rejected() {
            assert!(parse_lsof(b"pnot-a-pid\0f9\0", 7000, &HashSet::new()).is_err());
            assert!(parse_lsof(b"cno-process\0", 7000, &HashSet::new()).is_err());
        }

        #[cfg(target_os = "linux")]
        #[test]
        fn parses_stat_with_parentheses_and_spaces_in_comm() {
            let stat = parse_stat(
                "9000 (name ) with spaces) S 8000 7000 6000 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 123456 0",
            )
            .unwrap();
            assert_eq!(stat.parent, 8000);
            assert_eq!(stat.session, 6000);
            assert_eq!(stat.ticks, 123456);
        }
    }
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
mod platform {
    use super::*;
    pub const METHOD: &str = "unavailable";
    pub fn random(_bytes: &mut [u8]) -> Result<(), String> {
        Err(failure("fileLockUnavailable", "unsupported platform"))
    }
    pub fn file_identity(_path: &Path) -> Result<(FileIdentity, File), String> {
        Err(failure("fileLockUnavailable", "unsupported platform"))
    }
    pub fn inspect(_path: &Path, _private_fds: &HashSet<u32>) -> Result<LockInspection, String> {
        Err(failure("fileLockUnavailable", "unsupported platform"))
    }
    pub fn end_process(_target: &Identity, _permit: &Permit) -> Result<(), String> {
        Err(failure("fileLockUnavailable", "unsupported platform"))
    }
}

#[tauri::command]
pub async fn inspect_file_locks(
    path: String,
    state: State<'_, FileLockState>,
) -> Result<LockInspection, String> {
    let state = state.inner().clone();
    let mut operation = Operation::start("file_locks.inspect", json!({"os": std::env::consts::OS}));
    let result = tauri::async_runtime::spawn_blocking(move || {
        let _gate = state
            .gate
            .lock()
            .map_err(|_| failure("fileLockStateUnavailable", "operation mutex poisoned"))?;
        inspect(&state, &path)
    })
    .await
    .map_err(|error| failure("fileLockInspectFailed", error))
    .and_then(|result| result);
    operation.finish(&result);
    result
}

#[tauri::command]
pub async fn unlock_file(
    state: State<'_, FileLockState>,
    token: String,
) -> Result<LockInspection, String> {
    let state = state.inner().clone();
    let mut operation = Operation::start("file_locks.unlock", json!({"os": std::env::consts::OS}));
    let result = tauri::async_runtime::spawn_blocking(move || {
        let _gate = state
            .gate
            .lock()
            .map_err(|_| failure("fileLockStateUnavailable", "operation mutex poisoned"))?;
        unlock(&state, &token)
    })
    .await
    .map_err(|error| failure("fileLockUnlockFailed", error))
    .and_then(|result| result);
    operation.finish(&result);
    result
}

#[cfg(windows)]
mod platform {
    use super::*;
    use std::{
        io,
        os::windows::{ffi::OsStrExt, fs::OpenOptionsExt, io::AsRawHandle},
        ptr,
    };
    use windows_sys::Win32::{
        Foundation::{
            CloseHandle, ERROR_MORE_DATA, FILETIME, HANDLE, INVALID_HANDLE_VALUE, LocalFree,
            UNICODE_STRING,
        },
        Security::{
            Authorization::ConvertSidToStringSidW,
            Cryptography::{BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom},
            GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TOKEN_USER, TokenElevation,
            TokenUser,
        },
        Storage::FileSystem::{
            BY_HANDLE_FILE_INFORMATION, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
            GetFileInformationByHandle,
        },
        System::{
            Diagnostics::ToolHelp::{
                CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
                TH32CS_SNAPPROCESS,
            },
            LibraryLoader::{GetModuleHandleW, GetProcAddress},
            RemoteDesktop::ProcessIdToSessionId,
            RestartManager::*,
            SystemInformation::GetWindowsDirectoryW,
            Threading::{
                GetCurrentProcess, GetProcessTimes, IsProcessCritical, OpenProcess,
                OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE,
                QueryFullProcessImageNameW, TerminateProcess,
            },
        },
    };

    use windows_sys::Win32::System::RestartManager::{
        RmConsole as RM_CONSOLE, RmCritical as RM_CRITICAL, RmExplorer as RM_EXPLORER,
        RmMainWindow as RM_MAIN_WINDOW, RmOtherWindow as RM_OTHER_WINDOW, RmService as RM_SERVICE,
    };

    pub const METHOD: &str = "terminate_process";

    struct Handle(HANDLE);
    impl Drop for Handle {
        fn drop(&mut self) {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }

    struct Session(u32);
    impl Drop for Session {
        fn drop(&mut self) {
            let code = unsafe { RmEndSession(self.0) };
            if code != 0 {
                failure("fileLockInspectFailed", ("RmEndSession", code));
            }
        }
    }

    fn wide_text(text: &[u16]) -> String {
        String::from_utf16_lossy(
            &text[..text
                .iter()
                .position(|value| *value == 0)
                .unwrap_or(text.len())],
        )
    }

    fn filetime(time: FILETIME) -> u64 {
        (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime)
    }

    pub fn random(bytes: &mut [u8]) -> Result<(), String> {
        let status = unsafe {
            BCryptGenRandom(
                ptr::null_mut(),
                bytes.as_mut_ptr(),
                bytes.len() as u32,
                BCRYPT_USE_SYSTEM_PREFERRED_RNG,
            )
        };
        if status < 0 {
            return Err(failure(
                "fileLockStateUnavailable",
                ("BCryptGenRandom", status),
            ));
        }
        Ok(())
    }

    pub fn file_identity(path: &Path) -> Result<(FileIdentity, File), String> {
        let file = std::fs::OpenOptions::new()
            .read(true)
            .access_mode(0)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
            .open(path)
            .map_err(|error| failure("fileLockInvalidPath", error))?;
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
            return Err(failure("fileLockInvalidPath", io::Error::last_os_error()));
        }
        if info.nFileIndexHigh == 0 && info.nFileIndexLow == 0 {
            return Err(failure(
                "fileLockInvalidPath",
                "filesystem returned no stable file ID",
            ));
        }
        Ok((
            FileIdentity(
                u64::from(info.dwVolumeSerialNumber),
                (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow),
            ),
            file,
        ))
    }

    fn list(path: &Path) -> Result<Vec<RM_PROCESS_INFO>, String> {
        let mut session = 0;
        let mut key = [0u16; 33];
        let code = unsafe { RmStartSession(&mut session, 0, key.as_mut_ptr()) };
        if code != 0 {
            return Err(failure("fileLockInspectFailed", ("RmStartSession", code)));
        }
        let session = Session(session);
        let path: Vec<_> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        let files = [path.as_ptr()];
        let code = unsafe {
            RmRegisterResources(session.0, 1, files.as_ptr(), 0, ptr::null(), 0, ptr::null())
        };
        if code != 0 {
            return Err(failure(
                "fileLockInspectFailed",
                ("RmRegisterResources", code),
            ));
        }
        let mut count = 0;
        let mut needed = 0;
        let mut reasons = 0;
        let mut entries = Vec::<RM_PROCESS_INFO>::new();
        for _ in 0..6 {
            let code = unsafe {
                RmGetList(
                    session.0,
                    &mut needed,
                    &mut count,
                    if entries.is_empty() {
                        ptr::null_mut()
                    } else {
                        entries.as_mut_ptr()
                    },
                    &mut reasons,
                )
            };
            if code == 0 {
                entries.truncate(count as usize);
                return Ok(entries);
            }
            if code != ERROR_MORE_DATA {
                return Err(failure("fileLockInspectFailed", ("RmGetList", code)));
            }
            if needed as usize > MAX_PROCESSES {
                return Err(failure(
                    "fileLockInspectFailed",
                    "Restart Manager process limit exceeded",
                ));
            }
            count = needed;
            entries.resize(count as usize, RM_PROCESS_INFO::default());
        }
        Err(failure(
            "fileLockInspectFailed",
            "Restart Manager list did not stabilize",
        ))
    }

    fn parents() -> Result<HashMap<u32, u32>, String> {
        let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
        if snapshot == INVALID_HANDLE_VALUE {
            return Err(detail_failure(0, io::Error::last_os_error()));
        }
        let snapshot = Handle(snapshot);
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut ok = unsafe { Process32FirstW(snapshot.0, &mut entry) };
        let mut result = HashMap::new();
        while ok != 0 {
            result.insert(entry.th32ProcessID, entry.th32ParentProcessID);
            ok = unsafe { Process32NextW(snapshot.0, &mut entry) };
        }
        if result.is_empty() {
            return Err(detail_failure(0, "empty process snapshot"));
        }
        let end = io::Error::last_os_error();
        if end.raw_os_error() != Some(18) {
            return Err(detail_failure(0, ("incomplete process snapshot", end)));
        }
        // Windows keeps a historical parent PID after that parent exits. A fully
        // enumerated snapshot proves absent historical parents cannot be this app.
        let absent: Vec<_> = result
            .values()
            .copied()
            .filter(|pid| !result.contains_key(pid))
            .collect();
        for pid in absent {
            result.insert(pid, 0);
        }
        Ok(result)
    }

    fn owner(handle: HANDLE, pid: u32) -> Result<(String, bool), String> {
        let mut token = ptr::null_mut();
        if unsafe { OpenProcessToken(handle, TOKEN_QUERY, &mut token) } == 0 {
            return Err(detail_failure(pid, io::Error::last_os_error()));
        }
        let token = Handle(token);
        let mut buffer = [0usize; 256];
        let mut needed = 0;
        if unsafe {
            GetTokenInformation(
                token.0,
                TokenUser,
                buffer.as_mut_ptr().cast(),
                std::mem::size_of_val(&buffer) as u32,
                &mut needed,
            )
        } == 0
        {
            return Err(detail_failure(pid, io::Error::last_os_error()));
        }
        let user = unsafe { &*buffer.as_ptr().cast::<TOKEN_USER>() };
        let mut sid_text = ptr::null_mut();
        if unsafe { ConvertSidToStringSidW(user.User.Sid, &mut sid_text) } == 0 {
            return Err(detail_failure(pid, io::Error::last_os_error()));
        }
        let mut length = 0;
        while length < 256 && unsafe { *sid_text.add(length) } != 0 {
            length += 1;
        }
        let sid = unsafe { String::from_utf16_lossy(std::slice::from_raw_parts(sid_text, length)) };
        unsafe {
            LocalFree(sid_text.cast());
        }
        if length == 256 {
            return Err(detail_failure(pid, "invalid SID string length"));
        }
        let mut elevation = TOKEN_ELEVATION::default();
        if unsafe {
            GetTokenInformation(
                token.0,
                TokenElevation,
                (&mut elevation as *mut TOKEN_ELEVATION).cast(),
                std::mem::size_of::<TOKEN_ELEVATION>() as u32,
                &mut needed,
            )
        } == 0
        {
            return Err(detail_failure(pid, io::Error::last_os_error()));
        }
        Ok((sid, elevation.TokenIsElevated != 0))
    }

    fn command_line(handle: HANDLE, pid: u32) -> Result<String, String> {
        type Query =
            unsafe extern "system" fn(HANDLE, i32, *mut core::ffi::c_void, u32, *mut u32) -> i32;
        const PROCESS_COMMAND_LINE_INFORMATION: i32 = 60;
        let ntdll = [110u16, 116, 100, 108, 108, 46, 100, 108, 108, 0];
        let module = unsafe { GetModuleHandleW(ntdll.as_ptr()) };
        if module.is_null() {
            return Err(failure(
                "fileLockCommandLineUnavailable",
                (pid, "ntdll unavailable"),
            ));
        }
        let address =
            unsafe { GetProcAddress(module, c"NtQueryInformationProcess".as_ptr().cast()) }
                .ok_or_else(|| {
                    failure(
                        "fileLockCommandLineUnavailable",
                        (pid, "query API unavailable"),
                    )
                })?;
        // Resolve the optional native API dynamically; no remote-memory reads or injection.
        let query: Query = unsafe { std::mem::transmute(address) };
        let mut needed = 0;
        let probe = unsafe {
            query(
                handle,
                PROCESS_COMMAND_LINE_INFORMATION,
                ptr::null_mut(),
                0,
                &mut needed,
            )
        };
        for _ in 0..3 {
            if needed < std::mem::size_of::<UNICODE_STRING>() as u32 || needed > 256 * 1024 {
                return Err(failure(
                    "fileLockCommandLineUnavailable",
                    (pid, probe, needed),
                ));
            }
            let mut buffer = vec![0usize; (needed as usize).div_ceil(std::mem::size_of::<usize>())];
            let capacity = std::mem::size_of_val(buffer.as_slice());
            let status = unsafe {
                query(
                    handle,
                    PROCESS_COMMAND_LINE_INFORMATION,
                    buffer.as_mut_ptr().cast(),
                    capacity as u32,
                    &mut needed,
                )
            };
            if status < 0 {
                if needed as usize > capacity {
                    continue;
                }
                return Err(failure("fileLockCommandLineUnavailable", (pid, status)));
            }
            let string = unsafe { &*buffer.as_ptr().cast::<UNICODE_STRING>() };
            if string.Length == 0 {
                return Ok(String::new());
            }
            let base = buffer.as_ptr() as usize;
            let start = string.Buffer as usize;
            let end = start.checked_add(string.Length as usize);
            if string.Length % 2 != 0
                || string.Length > string.MaximumLength
                || start % std::mem::align_of::<u16>() != 0
                || start < base + std::mem::size_of::<UNICODE_STRING>()
                || end.is_none_or(|end| end > base + capacity)
            {
                return Err(failure(
                    "fileLockCommandLineUnavailable",
                    (pid, "invalid native string bounds"),
                ));
            }
            return Ok(unsafe {
                String::from_utf16_lossy(std::slice::from_raw_parts(
                    string.Buffer,
                    string.Length as usize / 2,
                ))
            });
        }
        Err(failure(
            "fileLockCommandLineUnavailable",
            (pid, "command line changed during query"),
        ))
    }

    fn describe(
        handle: HANDLE,
        pid: u32,
        expected: Option<u64>,
        parents: &HashMap<u32, u32>,
    ) -> LockProcess {
        let mut process = LockProcess::unknown(pid);
        process.parent_pid = parents.get(&pid).copied();
        match command_line(handle, pid) {
            Ok(command_line) => process.command_line = Some(command_line),
            Err(error) => process.warnings.push(error),
        }
        let mut created = FILETIME::default();
        let mut exit = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user_time = FILETIME::default();
        if unsafe { GetProcessTimes(handle, &mut created, &mut exit, &mut kernel, &mut user_time) }
            == 0
        {
            process
                .warnings
                .push(detail_failure(pid, io::Error::last_os_error()));
            return process;
        }
        let created = filetime(created);
        process.details.creation_identity = Some(format!("windows_filetime:{created}"));
        process.started_at = i64::try_from(created / 10_000)
            .ok()
            .and_then(|millis| millis.checked_sub(11_644_473_600_000))
            .and_then(utc_millis);
        let mut image = vec![0u16; 32768];
        let mut size = image.len() as u32;
        if unsafe { QueryFullProcessImageNameW(handle, 0, image.as_mut_ptr(), &mut size) } == 0 {
            process
                .warnings
                .push(detail_failure(pid, io::Error::last_os_error()));
            return process;
        }
        let image = String::from_utf16_lossy(&image[..size as usize]);
        process.name = Path::new(&image)
            .file_name()
            .map(|name| name.to_string_lossy().into_owned());
        process.executable = Some(image.clone());
        let (user, elevated) = match owner(handle, pid) {
            Ok(owner) => owner,
            Err(error) => {
                process.warnings.push(error);
                return process;
            }
        };
        process.user = Some(user.clone());
        let own_user = match owner(unsafe { GetCurrentProcess() }, std::process::id()) {
            Ok((user, _)) => user,
            Err(error) => {
                process.warnings.push(error);
                return process;
            }
        };
        let mut critical = 1;
        let mut session = 0;
        let mut own_session = 0;
        let mut windows = vec![0u16; 32768];
        let windows_len =
            unsafe { GetWindowsDirectoryW(windows.as_mut_ptr(), windows.len() as u32) };
        if unsafe { IsProcessCritical(handle, &mut critical) } == 0
            || unsafe { ProcessIdToSessionId(pid, &mut session) } == 0
            || unsafe { ProcessIdToSessionId(std::process::id(), &mut own_session) } == 0
            || windows_len == 0
            || windows_len as usize >= windows.len()
        {
            process.warnings.push(detail_failure(
                pid,
                "critical/session/system-directory query failed",
            ));
            return process;
        }
        process.details.session_id = Some(session);
        let windows_path = wide_text(&windows[..windows_len as usize]).to_ascii_lowercase();
        let image_lower = image.to_ascii_lowercase();
        let system_image =
            image_lower == windows_path || image_lower.starts_with(&(windows_path + "\\"));
        if expected.is_some_and(|value| value != created)
            || exit.dwLowDateTime != 0
            || exit.dwHighDateTime != 0
        {
            process.block("fileLockProcessChanged");
        } else if critical != 0
            || elevated
            || user != own_user
            || matches!(user.as_str(), "S-1-5-18" | "S-1-5-19" | "S-1-5-20")
            || session == 0
            || session != own_session
            || system_image
            || process.name.as_deref().is_none_or(protected_name)
            || !safe_ancestry(pid, std::process::id(), parents)
        {
            process.block("fileLockUnsafeProcess");
        } else {
            process.can_unlock = true;
            process.blocked_reason = None;
        }
        process
    }

    pub fn inspect(path: &Path, _private_fds: &HashSet<u32>) -> Result<LockInspection, String> {
        let entries = list(path)?;
        let parents = parents().unwrap_or_default();
        let mut inspection = empty_inspection(path, METHOD);
        inspection
            .warnings
            .push("fileLockForceTerminateWarning".into());
        inspection.warnings.push("fileLockVisibilityWarning".into());
        for entry in entries {
            let pid = entry.Process.dwProcessId;
            let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
            let mut process = if handle.is_null() {
                let mut process = LockProcess::unknown(pid);
                process
                    .warnings
                    .push(detail_failure(pid, io::Error::last_os_error()));
                process
            } else {
                let handle = Handle(handle);
                describe(
                    handle.0,
                    pid,
                    Some(filetime(entry.Process.ProcessStartTime)),
                    &parents,
                )
            };
            if process.name.is_none() {
                process.name = Some(wide_text(&entry.strAppName));
            }
            let service = wide_text(&entry.strServiceShortName);
            process.service_name = (!service.is_empty()).then_some(service);
            process.details.restartable = Some(entry.bRestartable != 0);
            process.details.application_type = Some(
                match entry.ApplicationType {
                    RM_MAIN_WINDOW => "main_window",
                    RM_OTHER_WINDOW => "other_window",
                    RM_CONSOLE => "console",
                    RM_SERVICE => "service",
                    RM_EXPLORER => "explorer",
                    RM_CRITICAL => "critical",
                    _ => "unknown",
                }
                .into(),
            );
            if !matches!(
                entry.ApplicationType,
                RM_MAIN_WINDOW | RM_OTHER_WINDOW | RM_CONSOLE
            ) || process.service_name.is_some()
                || process.details.session_id != Some(entry.TSSessionId)
            {
                process.block("fileLockUnsafeProcess");
            }
            if !process.warnings.is_empty() {
                record(
                    Level::Warn,
                    "file_locks.process.details_partial",
                    json!({"pid":pid,"warnings":process.warnings}),
                );
            }
            inspection.processes.push(process);
        }
        Ok(inspection)
    }

    pub fn end_process(target: &Identity, _permit: &Permit) -> Result<(), String> {
        let handle = unsafe {
            OpenProcess(
                PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE,
                0,
                target.pid,
            )
        };
        if handle.is_null() {
            return Err(failure("fileLockUnlockFailed", io::Error::last_os_error()));
        }
        let handle = Handle(handle);
        let current = describe(handle.0, target.pid, None, &parents()?);
        if current.identity().as_ref() != Some(target) {
            return Err(failure(
                "fileLockProcessChanged",
                (target.pid, "handle identity changed"),
            ));
        }
        if !current.can_unlock {
            return Err(failure("fileLockUnsafeProcess", target.pid));
        }
        // This exact handle, not a fresh PID lookup, is the termination target.
        if unsafe { TerminateProcess(handle.0, 1) } == 0 {
            return Err(failure(
                "fileLockUnlockFailed",
                (target.pid, io::Error::last_os_error()),
            ));
        }
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        #[ignore = "explicitly starts a disposable exclusive holder; run only with approval"]
        fn exclusive_holder_is_inspected_but_child_unlock_is_denied() {
            use std::{
                io::{BufRead, BufReader, Write},
                os::windows::process::CommandExt,
                process::{Child, Command, Stdio},
            };
            struct Holder {
                child: Child,
                path: PathBuf,
            }
            impl Drop for Holder {
                fn drop(&mut self) {
                    if let Some(mut stdin) = self.child.stdin.take() {
                        let _ = stdin.write_all(b"\n");
                    }
                    let _ = self.child.wait();
                    let _ = std::fs::remove_file(&self.path);
                }
            }
            let path = std::env::temp_dir().join(format!(
                "fn-lock-holder-{}-{}.tmp",
                std::process::id(),
                random_token().unwrap()
            ));
            drop(
                std::fs::OpenOptions::new()
                    .create_new(true)
                    .write(true)
                    .open(&path)
                    .unwrap(),
            );
            let mut windows = vec![0u16; 32768];
            let count = unsafe { GetWindowsDirectoryW(windows.as_mut_ptr(), windows.len() as u32) };
            assert!(count > 0 && (count as usize) < windows.len());
            let powershell = PathBuf::from(wide_text(&windows[..count as usize]))
                .join("System32/WindowsPowerShell/v1.0/powershell.exe");
            let script = "$ErrorActionPreference='Stop'; $f=[IO.File]::Open($env:FN_TEST_HOLDER_FILE,[IO.FileMode]::Open,[IO.FileAccess]::ReadWrite,[IO.FileShare]::None); try { [Console]::WriteLine('ready'); [Console]::ReadLine() | Out-Null } finally { $f.Dispose() }";
            let child = Command::new(powershell)
                .args(["-NoProfile", "-NonInteractive", "-Command", script])
                .env("FN_TEST_HOLDER_FILE", &path)
                .creation_flags(0x08000000)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .unwrap();
            let mut holder = Holder { child, path };
            let mut reader = BufReader::new(holder.child.stdout.take().unwrap());
            let mut ready = String::new();
            reader.read_line(&mut ready).unwrap();
            assert_eq!(ready.trim(), "ready");
            let state = FileLockState::default();
            let inspection = super::super::inspect(&state, holder.path.to_str().unwrap()).unwrap();
            let process = inspection
                .processes
                .iter()
                .find(|process| process.pid == holder.child.id())
                .expect("exclusive disposable holder must be detected");
            assert!(!process.can_unlock);
            assert!(process.token.is_none());
            assert_eq!(
                super::super::unlock(&state, "not-issued").unwrap_err(),
                "fileLockTokenInvalid"
            );
            assert!(holder.child.try_wait().unwrap().is_none());
        }

        fn live_fixture_path() -> PathBuf {
            let root = PathBuf::from(r"H:\DevelopmentTesting\FileNavigation\.tmp\file-lock-live")
                .canonicalize()
                .expect("parent must create the dedicated live fixture directory");
            let requested = PathBuf::from(
                std::env::var_os("FILE_NAVIGATION_TEST_LOCK_FILE")
                    .expect("FILE_NAVIGATION_TEST_LOCK_FILE must explicitly select the fixture"),
            );
            let path = requested
                .canonicalize()
                .expect("parent must create the fixture file");
            assert_eq!(
                path,
                root.join("disposable-holder.lock"),
                "only the exact disposable fixture is accepted"
            );
            path
        }

        #[test]
        #[ignore = "disposable fixture holder; parent must launch the renamed test binary as a sibling"]
        fn live_disposable_holder() {
            use std::io::Write;
            assert_eq!(
                std::env::var("FILE_NAVIGATION_TEST_LOCK_HOLDER").as_deref(),
                Ok("1")
            );
            let path = live_fixture_path();
            let expected_exe = path.parent().unwrap().join("file-lock-live-holder.exe");
            assert_eq!(
                std::env::current_exe().unwrap().canonicalize().unwrap(),
                expected_exe.canonicalize().unwrap()
            );
            let file = std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .share_mode(0)
                .open(path)
                .unwrap();
            println!("FILE_NAVIGATION_HOLDER_READY:{}", std::process::id());
            std::io::stdout().flush().unwrap();
            // Bounded even if the parent abandons the opt-in test. No child processes.
            std::thread::sleep(Duration::from_secs(120));
            drop(file);
        }

        #[test]
        #[ignore = "terminates ONLY the explicitly selected, renamed disposable test holder"]
        fn live_unlock_explicit_disposable_holder_only() {
            use sha2::{Digest, Sha256};
            use std::io::Read;
            fn binary_hash(path: &Path) -> Vec<u8> {
                let mut file = File::open(path).unwrap();
                let mut hash = Sha256::new();
                let mut bytes = [0u8; 65536];
                loop {
                    let count = file.read(&mut bytes).unwrap();
                    if count == 0 {
                        break;
                    }
                    hash.update(&bytes[..count]);
                }
                hash.finalize().to_vec()
            }
            let path = live_fixture_path();
            let pid: u32 = std::env::var("FILE_NAVIGATION_TEST_LOCK_PID")
                .expect("parent must supply the exact disposable holder PID")
                .parse()
                .unwrap();
            assert!(pid > 4 && pid != std::process::id());
            let expected_exe = path
                .parent()
                .unwrap()
                .join("file-lock-live-holder.exe")
                .canonicalize()
                .unwrap();
            // The fixture must be an exact copy of THIS test binary, not an unrelated process renamed to match.
            assert_eq!(
                binary_hash(&expected_exe),
                binary_hash(&std::env::current_exe().unwrap())
            );
            let state = FileLockState::default();
            let before = super::super::inspect(&state, path.to_str().unwrap()).unwrap();
            let holder = before
                .processes
                .iter()
                .find(|process| process.pid == pid)
                .expect("the explicitly selected fixture must occupy the exact file");
            assert_eq!(
                PathBuf::from(holder.executable.as_ref().unwrap())
                    .canonicalize()
                    .unwrap(),
                expected_exe
            );
            assert_eq!(holder.name.as_deref(), Some("file-lock-live-holder.exe"));
            assert!(
                holder.can_unlock,
                "fixture must independently pass every production safety check: {:?}",
                holder.blocked_reason
            );
            let identity = holder.identity().unwrap();
            let token = holder
                .token
                .clone()
                .expect("use only the per-process inspection token");
            {
                let tokens = state.tokens.lock().unwrap();
                let permit = tokens.get(&token).unwrap();
                assert_eq!(permit.targets, vec![identity]);
                assert_eq!(permit.path, path);
            }
            let after = super::super::unlock(&state, &token).unwrap();
            assert_eq!(after.outcomes.len(), 1);
            assert_eq!(after.outcomes[0].pid, pid);
            assert_eq!(after.outcomes[0].status, "requested");
            assert_eq!(
                super::super::unlock(&state, &token).unwrap_err(),
                "fileLockTokenInvalid"
            );
            let started = Instant::now();
            loop {
                let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
                let gone = if handle.is_null() {
                    true
                } else {
                    let handle = Handle(handle);
                    let mut created = FILETIME::default();
                    let mut exit = FILETIME::default();
                    let mut kernel = FILETIME::default();
                    let mut user = FILETIME::default();
                    (unsafe {
                        GetProcessTimes(handle.0, &mut created, &mut exit, &mut kernel, &mut user)
                    }) != 0
                        && filetime(exit) != 0
                };
                if gone {
                    break;
                }
                assert!(
                    started.elapsed() < Duration::from_secs(5),
                    "disposable holder did not exit"
                );
                std::thread::sleep(Duration::from_millis(50));
            }
            assert!(!after.processes.iter().any(|process| process.pid == pid));
            // Inspection handles request zero access and share everything; they must
            // not prevent an exclusive reader/writer after the disposable holder exits.
            let exclusive = std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .share_mode(0)
                .open(path)
                .unwrap();
            drop(exclusive);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target() -> Identity {
        Identity {
            pid: 7777,
            created: "synthetic:123".into(),
            executable: "/apps/editor".into(),
            user: "user".into(),
        }
    }

    fn permit(group: &str) -> Permit {
        Permit {
            path: PathBuf::from("synthetic"),
            file_id: FileIdentity(1, 2),
            _file: Arc::new(File::open(std::env::current_exe().unwrap()).unwrap()),
            targets: vec![target()],
            issued: Instant::now(),
            group: group.into(),
            #[cfg(target_os = "macos")]
            applications: HashMap::new(),
        }
    }

    fn snapshot() -> LockInspection {
        let mut process = LockProcess::unknown(7777);
        process.can_unlock = true;
        process.blocked_reason = None;
        process.details.creation_identity = Some(target().created);
        process.executable = Some(target().executable);
        process.user = Some(target().user);
        let mut inspection = empty_inspection(Path::new("synthetic"), "unavailable");
        inspection.processes.push(process);
        inspection
    }

    #[test]
    fn token_is_one_use_and_invalidates_alternative_selections() {
        let state = FileLockState::default();
        {
            let mut tokens = state.tokens.lock().unwrap();
            tokens.insert("one".into(), permit("first"));
            tokens.insert("all".into(), permit("first"));
            tokens.insert("other".into(), permit("second"));
        }
        assert!(take_permit(&state, "one").is_ok());
        assert_eq!(
            take_permit(&state, "one").err().unwrap(),
            "fileLockTokenInvalid"
        );
        assert_eq!(
            take_permit(&state, "all").err().unwrap(),
            "fileLockTokenInvalid"
        );
        assert!(take_permit(&state, "other").is_ok());
    }

    #[test]
    fn expired_token_is_consumed_without_any_process_action() {
        let state = FileLockState::default();
        let mut expired = permit("expired");
        expired.issued = Instant::now() - Duration::from_secs(TOKEN_SECONDS + 1);
        state
            .tokens
            .lock()
            .unwrap()
            .insert("expired".into(), expired);
        assert_eq!(
            take_permit(&state, "expired").err().unwrap(),
            "fileLockTokenExpired"
        );
        assert_eq!(
            take_permit(&state, "expired").err().unwrap(),
            "fileLockTokenInvalid"
        );
    }

    #[test]
    fn inspection_tokens_are_unpredictable_fixed_length_and_distinct() {
        let mut seen = HashSet::new();
        for _ in 0..64 {
            let token = random_token().unwrap();
            assert_eq!(token.len(), 64);
            assert!(token.bytes().all(|byte| byte.is_ascii_hexdigit()));
            assert!(seen.insert(token));
        }
    }

    #[test]
    fn identity_revalidation_rejects_reuse_exec_owner_change_and_missing_holder() {
        let target = target();
        assert!(verify_target(&target, &snapshot()).is_ok());
        let mut changed = snapshot();
        changed.processes[0].details.creation_identity = Some("synthetic:456".into());
        assert_eq!(
            verify_target(&target, &changed).unwrap_err(),
            "fileLockProcessChanged"
        );
        changed = snapshot();
        changed.processes[0].executable = Some("/different/program".into());
        assert_eq!(
            verify_target(&target, &changed).unwrap_err(),
            "fileLockProcessChanged"
        );
        changed = snapshot();
        changed.processes[0].user = Some("different-user".into());
        assert_eq!(
            verify_target(&target, &changed).unwrap_err(),
            "fileLockProcessChanged"
        );
        changed.processes.clear();
        assert_eq!(
            verify_target(&target, &changed).unwrap_err(),
            "fileLockProcessChanged"
        );
    }

    #[test]
    fn incomplete_details_and_safety_fail_closed() {
        let mut inspection = snapshot();
        inspection.inspection_complete = false;
        assert_eq!(
            verify_target(&target(), &inspection).unwrap_err(),
            "fileLockUnsafeProcess"
        );
        inspection = snapshot();
        inspection.processes[0].block("fileLockUnsafeProcess");
        assert_eq!(
            verify_target(&target(), &inspection).unwrap_err(),
            "fileLockUnsafeProcess"
        );
        inspection.processes[0].user = None;
        assert_eq!(
            verify_target(&target(), &inspection).unwrap_err(),
            "fileLockProcessChanged"
        );
    }

    #[test]
    fn critical_names_self_ancestry_and_unknown_ancestry_are_protected() {
        let parents = HashMap::from([(100, 50), (50, 1), (200, 100), (300, 50)]);
        assert!(!safe_ancestry(100, 100, &parents));
        assert!(!safe_ancestry(50, 100, &parents));
        assert!(!safe_ancestry(200, 100, &parents));
        assert!(safe_ancestry(300, 100, &parents));
        assert!(!safe_ancestry(400, 100, &parents));
        assert!(!safe_ancestry(4, 100, &parents));
        assert!(protected_name("LSASS.EXE"));
        assert!(protected_name("systemd"));
        assert!(!protected_name("my-editor"));
        let cyclic = HashMap::from([(100, 50), (50, 100), (300, 1)]);
        assert!(!safe_ancestry(300, 100, &cyclic));
    }

    #[test]
    fn invalid_paths_are_rejected_before_platform_queries() {
        assert_eq!(resolve_file("").err().unwrap(), "fileLockInvalidPath");
        assert_eq!(
            resolve_file("relative.txt").err().unwrap(),
            "fileLockInvalidPath"
        );
        assert_eq!(
            resolve_file("bad\0path").err().unwrap(),
            "fileLockInvalidPath"
        );
    }

    #[test]
    fn serializable_schema_keeps_unavailable_fields_as_null() {
        let value = serde_json::to_value(snapshot()).unwrap();
        assert!(value["token"].is_null());
        assert!(value["processes"][0]["command_line"].is_null());
        assert!(value["processes"][0]["started_at"].is_null());
        assert!(value["processes"][0]["details"]["session_id"].is_null());
        assert_eq!(value["confirmation_required"], true);
        assert_eq!(value["expires_in_seconds"], TOKEN_SECONDS);
    }
}
