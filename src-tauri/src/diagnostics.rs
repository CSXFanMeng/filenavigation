use std::{
    collections::VecDeque,
    fs::{self, OpenOptions},
    io::Write,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
    sync::{Arc, Mutex, OnceLock, mpsc},
};

use chrono::{SecondsFormat, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tauri::Manager;

const MAX_BYTES: u64 = 2 * 1024 * 1024;
const MAX_ARCHIVES: usize = 4;
const RECENT_ENTRIES: usize = 500;
static LOGGER: OnceLock<Logger> = OnceLock::new();
static NEXT_ENTRY: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Info,
    Warn,
    Error,
}

#[derive(Clone, Deserialize, Serialize)]
struct Entry {
    id: String,
    timestamp: String,
    level: Level,
    event: String,
    context: Value,
    source: String,
    code: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    backtrace: Option<String>,
}

#[derive(Clone, Default, Serialize)]
struct Snapshot {
    directory: PathBuf,
    entries: VecDeque<Entry>,
    dropped_entries: u64,
    storage_error: Option<String>,
}

enum Message {
    Entry(Entry),
    Flush(mpsc::Sender<()>),
}

struct Logger {
    sender: mpsc::SyncSender<Message>,
    snapshot: Arc<Mutex<Snapshot>>,
}

impl Logger {
    fn new(directory: PathBuf, max_bytes: u64) -> std::io::Result<Self> {
        let snapshot = Arc::new(Mutex::new(Snapshot {
            directory: directory.clone(),
            ..Snapshot::default()
        }));
        let writer_snapshot = snapshot.clone();
        let (sender, receiver) = mpsc::sync_channel(1024);
        std::thread::Builder::new()
            .name("diagnostic-writer".into())
            .spawn(move || {
                let mut writer = RollingWriter {
                    directory,
                    max_bytes,
                };
                while let Ok(message) = receiver.recv() {
                    match message {
                        Message::Entry(entry) => {
                            let result = writer.write(&entry);
                            if let Ok(mut state) = writer_snapshot.lock() {
                                let error = result
                                    .err()
                                    .map(|error| format!("FN-LOG-STORAGE-WRITE: {error:?}"));
                                if error != state.storage_error {
                                    if let Some(message) = &error {
                                        push_recent(
                                            &mut state,
                                            new_entry(
                                                Level::Error,
                                                "diagnostics.storage_failed",
                                                json!({"error":message}),
                                            ),
                                        );
                                    } else if state.storage_error.is_some() {
                                        push_recent(
                                            &mut state,
                                            new_entry(
                                                Level::Info,
                                                "diagnostics.storage_recovered",
                                                json!({}),
                                            ),
                                        );
                                    }
                                }
                                state.storage_error = error;
                            }
                        }
                        Message::Flush(done) => {
                            let _ = done.send(());
                        }
                    }
                }
            })?;
        Ok(Self { sender, snapshot })
    }

    fn record(&self, entry: Entry) {
        if let Ok(mut state) = self.snapshot.lock() {
            push_recent(&mut state, entry.clone());
        }
        // Never block a scan on disk IO, even when storage is slow or unavailable.
        if self.sender.try_send(Message::Entry(entry)).is_err()
            && let Ok(mut state) = self.snapshot.lock()
        {
            state.dropped_entries += 1;
        }
    }

    fn flush(&self) {
        let (sender, receiver) = mpsc::channel();
        if self.sender.try_send(Message::Flush(sender)).is_ok() {
            let _ = receiver.recv_timeout(std::time::Duration::from_secs(2));
        }
    }
}

fn push_recent(state: &mut Snapshot, entry: Entry) {
    if state.entries.len() == RECENT_ENTRIES {
        state.entries.pop_front();
    }
    state.entries.push_back(entry);
}

struct RollingWriter {
    directory: PathBuf,
    max_bytes: u64,
}

impl RollingWriter {
    fn write(&mut self, entry: &Entry) -> std::io::Result<()> {
        fs::create_dir_all(&self.directory)?;
        let mut bytes = serde_json::to_vec(entry)?;
        bytes.push(b'\n');
        let current = self.directory.join("filenavigation.jsonl");
        let size = fs::metadata(&current).map(|meta| meta.len()).unwrap_or(0);
        if size > 0 && size + bytes.len() as u64 > self.max_bytes {
            let oldest = self
                .directory
                .join(format!("filenavigation.{MAX_ARCHIVES}.jsonl"));
            if oldest.exists() {
                fs::remove_file(oldest)?;
            }
            for index in (1..MAX_ARCHIVES).rev() {
                let from = self.directory.join(format!("filenavigation.{index}.jsonl"));
                if from.exists() {
                    fs::rename(
                        from,
                        self.directory
                            .join(format!("filenavigation.{}.jsonl", index + 1)),
                    )?;
                }
            }
            fs::rename(&current, self.directory.join("filenavigation.1.jsonl"))?;
        }
        let mut options = OpenOptions::new();
        options.create(true).append(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        options.open(current)?.write_all(&bytes)
    }
}

pub fn init(app: &tauri::AppHandle) -> Result<(), Box<dyn std::error::Error>> {
    let directory = app.path().app_log_dir()?;
    let logger = Logger::new(directory, MAX_BYTES)?;
    let _ = LOGGER.set(logger);
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic| {
        record(
            Level::Error,
            "app.panic",
            json!({"message": panic.to_string()}),
        );
        flush();
        previous(panic);
    }));
    record(
        Level::Info,
        "app.started",
        json!({
            "version": env!("CARGO_PKG_VERSION"), "os": std::env::consts::OS,
            "arch": std::env::consts::ARCH
        }),
    );
    Ok(())
}

#[track_caller]
pub fn record(level: Level, event: &str, context: Value) {
    if let Some(logger) = LOGGER.get() {
        logger.record(new_entry(level, event, context));
    }
}

#[track_caller]
fn new_entry(level: Level, event: &str, context: Value) -> Entry {
    let location = std::panic::Location::caller();
    let source = format!(
        "{}:{}:{}",
        location.file(),
        location.line(),
        location.column()
    );
    let encoded = context.to_string();
    let context = if encoded.len() > 32768 {
        json!({"truncated":true,"original_bytes":encoded.len(),"preview":encoded.chars().take(8000).collect::<String>()})
    } else {
        context
    };
    Entry {
        id: format!(
            "{}-{}-{}",
            std::process::id(),
            Utc::now().timestamp_micros(),
            NEXT_ENTRY.fetch_add(1, Ordering::Relaxed)
        ),
        timestamp: Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true),
        level,
        event: event.into(),
        context,
        code: format!("FN-{}-{source}", env!("CARGO_PKG_VERSION")),
        source,
        backtrace: matches!(level, Level::Error).then(|| {
            std::backtrace::Backtrace::force_capture()
                .to_string()
                .chars()
                .take(16000)
                .collect()
        }),
    }
}

#[track_caller]
pub fn failure(key: &str, error: impl std::fmt::Debug) -> String {
    record(
        Level::Error,
        key,
        json!({"error_debug":format!("{error:?}")}),
    );
    key.into()
}

#[track_caller]
pub fn failure_at(key: &str, error: impl std::fmt::Debug, path: &std::path::Path) -> String {
    record(
        Level::Error,
        key,
        json!({"path":path,"error_debug":format!("{error:?}")}),
    );
    key.into()
}

pub fn flush() {
    if let Some(logger) = LOGGER.get() {
        logger.flush();
    }
}

pub struct Operation {
    event: &'static str,
    context: Value,
    finished: bool,
    started: std::time::Instant,
}

impl Operation {
    pub fn start(event: &'static str, mut context: Value) -> Self {
        if context.get("operation_id").is_none() {
            context["operation_id"] = json!(format!(
                "op-{}-{}-{}",
                std::process::id(),
                Utc::now().timestamp_micros(),
                NEXT_ENTRY.fetch_add(1, Ordering::Relaxed)
            ));
        }
        record(Level::Info, &format!("{event}.started"), context.clone());
        Self {
            event,
            context,
            finished: false,
            started: std::time::Instant::now(),
        }
    }

    pub fn finish<T>(&mut self, result: &Result<T, String>) {
        self.finished = true;
        let mut context = self.context.clone();
        context["elapsed_ms"] = json!(self.started.elapsed().as_millis());
        let (level, suffix) = match result {
            Ok(_) => (Level::Info, "completed"),
            Err(error) => {
                context["error"] = json!(error);
                (Level::Error, "failed")
            }
        };
        record(level, &format!("{}.{}", self.event, suffix), context);
    }
}

impl Drop for Operation {
    fn drop(&mut self) {
        if !self.finished {
            record(
                Level::Error,
                &format!("{}.interrupted", self.event),
                self.context.clone(),
            );
        }
    }
}

#[tauri::command]
pub async fn get_diagnostics() -> Result<Value, String> {
    tokio::task::spawn_blocking(|| {
        let logger = LOGGER.get().ok_or("diagnosticsUnavailable")?;
        let state = logger
            .snapshot
            .lock()
            .map_err(|_| "diagnosticsUnavailable")?
            .clone();
        serde_json::to_value(state).map_err(|_| "diagnosticsUnavailable".into())
    })
    .await
    .map_err(|error| failure("diagnosticsUnavailable", error))?
}

#[tauri::command]
pub fn record_frontend_log(level: Level, event: String, context: Value) -> Result<(), String> {
    // The UI reports diagnostics only, never file contents or full result payloads.
    if event.len() > 128
        || serde_json::to_vec(&context)
            .map_err(|_| "diagnosticsUnavailable")?
            .len()
            > 8192
    {
        return Err("diagnosticsUnavailable".into());
    }
    record(level, &format!("ui.{event}"), context);
    Ok(())
}

#[tauri::command]
pub async fn open_log_directory() -> Result<(), String> {
    let path = LOGGER
        .get()
        .ok_or("diagnosticsUnavailable")?
        .snapshot
        .lock()
        .map_err(|_| "diagnosticsUnavailable")?
        .directory
        .clone();
    super::open_path(path.to_string_lossy().into_owned()).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(level: Level, context: Value) -> Entry {
        Entry {
            id: "test".into(),
            timestamp: "now".into(),
            level,
            event: "test".into(),
            context,
            source: "test:1:1".into(),
            code: "FN-test:1:1".into(),
            backtrace: None,
        }
    }

    #[test]
    fn rotates_json_lines_and_bounds_archives() {
        let root = std::env::temp_dir().join(format!(
            "fn-log-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&root).unwrap();
        let mut writer = RollingWriter {
            directory: root.clone(),
            max_bytes: 180,
        };
        for index in 0..30 {
            writer
                .write(&entry(
                    Level::Warn,
                    json!({"index":index,"path":"中文\npath"}),
                ))
                .unwrap();
        }
        let files = fs::read_dir(&root).unwrap().collect::<Vec<_>>();
        assert!(files.len() <= MAX_ARCHIVES + 1);
        for file in files {
            for line in fs::read_to_string(file.unwrap().path()).unwrap().lines() {
                let parsed: Entry = serde_json::from_str(line).unwrap();
                assert!(matches!(parsed.level, Level::Warn));
            }
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn recent_entries_survive_and_report_storage_errors() {
        let root = std::env::temp_dir().join(format!(
            "fn-log-error-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let logger = Logger::new(root.clone(), MAX_BYTES).unwrap();
        fs::create_dir_all(root.join("filenavigation.jsonl")).unwrap();
        for _ in 0..(RECENT_ENTRIES + 5) {
            logger.record(entry(Level::Error, json!({})));
        }
        logger.flush();
        let state = logger.snapshot.lock().unwrap();
        assert_eq!(state.entries.len(), RECENT_ENTRIES);
        assert!(state.storage_error.is_some());
        drop(state);
        drop(logger);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn full_queue_is_nonblocking_and_reports_loss() {
        let (sender, _receiver) = mpsc::sync_channel(1);
        let logger = Logger {
            sender,
            snapshot: Arc::new(Mutex::new(Snapshot::default())),
        };
        logger.record(entry(Level::Info, json!({})));
        logger.record(entry(Level::Warn, json!({})));
        assert_eq!(logger.snapshot.lock().unwrap().dropped_entries, 1);
    }

    #[test]
    fn custom_error_origins_and_occurrences_are_unique() {
        let first = new_entry(Level::Error, "same_error_key", json!({}));
        let second = new_entry(Level::Error, "same_error_key", json!({}));
        assert_ne!(first.code, second.code);
        assert_ne!(first.id, second.id);
        assert!(first.source.contains("diagnostics.rs:"));
        assert!(!first.backtrace.unwrap().is_empty());
    }
}
