use std::{
    collections::{HashMap, HashSet, VecDeque},
    fs::{self, File},
    io::{BufReader, Read},
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use chrono::{DateTime, Local};
use regex::{Regex, RegexBuilder};
use semver::Version;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256, Sha512};
use tauri::{Emitter, Manager};
mod diagnostics;
mod file_locks;
mod search_metrics;
mod updater;
use diagnostics::{Level, Operation};
use search_metrics::{Phase, SearchMetrics};
use serde_json::json;

const UPDATER_MANIFEST_URLS: [&str; 3] = [
    "https://raw.githubusercontent.com/CSXFanMeng/filenavigation/master/updates/latest.json",
    "https://cdn.jsdelivr.net/gh/CSXFanMeng/filenavigation@master/updates/latest.json",
    "https://github.com/CSXFanMeng/filenavigation/releases/latest/download/latest.json",
];
const RELEASE_TAG_URL: &str = "https://github.com/CSXFanMeng/filenavigation/releases/tag";
const RELEASE_USER_AGENT: &str = "FileNavigation update checker";
const RELEASE_CACHE_TTL: Duration = Duration::from_secs(15 * 60);
const RELEASE_CACHE_FILE: &str = "update-release-cache.json";

#[derive(Debug, Deserialize)]
struct SearchRequest {
    search_id: String,
    root: String,
    query: String,
    case_sensitive: bool,
    #[serde(default)]
    use_regex: bool,
    include_hidden: bool,
}

#[derive(Debug, Serialize)]
struct SearchResponse {
    search_id: String,
    results: Vec<SearchResult>,
    stats: SearchStats,
    cancelled: bool,
}

#[derive(Debug, Serialize)]
struct SearchStats {
    files_scanned: u64,
    directories_scanned: u64,
    files_matched: u64,
    directories_matched: u64,
    skipped_entries: u64,
    elapsed_ms: u128,
}

#[derive(Debug, Serialize)]
struct SearchResult {
    name: String,
    path: String,
    relative_path: String,
    kind: String,
    is_dir: bool,
    size: u64,
    modified: Option<String>,
}

#[derive(Debug, Serialize, Clone)]
struct SearchProgress {
    search_id: String,
    files_scanned: u64,
    directories_scanned: u64,
    files_matched: u64,
    directories_matched: u64,
    skipped_entries: u64,
    current_path: String,
    elapsed_ms: u128,
}

#[derive(Default)]
struct SearchMatchCounts {
    files: u64,
    directories: u64,
}

impl SearchMatchCounts {
    fn record(&mut self, is_dir: bool) {
        if is_dir {
            self.directories += 1;
        } else {
            self.files += 1;
        }
    }
}

#[derive(Default)]
struct SearchSessions {
    cancel_tokens: Mutex<HashMap<String, Arc<AtomicBool>>>,
}

impl SearchSessions {
    fn start(&self, search_id: String, token: Arc<AtomicBool>) -> Result<(), String> {
        let mut sessions = self
            .cancel_tokens
            .lock()
            .map_err(|error| diagnostics::failure("searchTaskFailed", error))?;
        for previous in sessions.values() {
            previous.store(true, Ordering::Relaxed);
        }
        sessions.insert(search_id, token);
        Ok(())
    }
}

#[derive(Default)]
struct IntegritySessions {
    cancel_tokens: Mutex<HashMap<String, Arc<AtomicBool>>>,
}

#[derive(Default)]
struct DuplicateSessions {
    cancel_tokens: Mutex<HashMap<String, Arc<AtomicBool>>>,
}

#[derive(Debug, Deserialize)]
struct IntegrityRequest {
    operation_id: String,
    source: String,
    path: String,
    #[serde(default)]
    paths: Vec<String>,
    root: Option<String>,
    algorithm: String,
    expected_hash: Option<String>,
}

#[derive(Debug, Serialize, Clone)]
struct IntegrityProgress {
    operation_id: String,
    bytes_read: u64,
    total_bytes: u64,
    files_completed: usize,
    total_files: usize,
    current_path: String,
    elapsed_ms: u128,
}

#[derive(Debug, Serialize)]
struct IntegrityFileResult {
    path: String,
    relative_path: String,
    hash: String,
    size: u64,
}

#[derive(Debug, Serialize)]
struct IntegrityResponse {
    operation_id: String,
    path: String,
    algorithm: String,
    aggregate_hash: String,
    expected_hash: Option<String>,
    matches: Option<bool>,
    files: Vec<IntegrityFileResult>,
    total_files: usize,
    bytes_read: u64,
    total_bytes: u64,
    elapsed_ms: u128,
    cancelled: bool,
}

#[derive(Debug, Deserialize)]
struct DuplicateScanRequest {
    operation_id: String,
    source: String,
    path: String,
    #[serde(default)]
    paths: Vec<String>,
    root: Option<String>,
}

#[derive(Debug, Serialize, Clone)]
struct DuplicateProgress {
    operation_id: String,
    stage: String,
    files_processed: usize,
    total_files: usize,
    bytes_read: u64,
    total_bytes: u64,
    current_path: String,
    elapsed_ms: u128,
}

#[derive(Debug, Serialize, Clone)]
struct DuplicateFileResult {
    path: String,
    relative_path: String,
    size: u64,
    modified_ms: u64,
}

#[derive(Debug, Serialize)]
struct DuplicateGroup {
    hash: String,
    size: u64,
    reclaimable_bytes: u64,
    files: Vec<DuplicateFileResult>,
}

#[derive(Debug, Serialize)]
struct DuplicateScanResponse {
    operation_id: String,
    groups: Vec<DuplicateGroup>,
    total_files: usize,
    duplicate_files: usize,
    reclaimable_bytes: u64,
    bytes_read: u64,
    skipped_files: usize,
    elapsed_ms: u128,
    cancelled: bool,
}

#[derive(Debug, Deserialize)]
struct DuplicateDeleteGroup {
    hash: String,
    keep_path: String,
    delete_paths: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct DuplicateDeleteRequest {
    groups: Vec<DuplicateDeleteGroup>,
}

#[derive(Debug, Serialize)]
struct DuplicateDeleteResponse {
    deleted_paths: Vec<String>,
    failed_paths: Vec<String>,
    reclaimed_bytes: u64,
}

enum IntegrityHasher {
    Sha256(Sha256),
    Sha512(Sha512),
}

impl IntegrityHasher {
    fn new(algorithm: &str) -> Result<Self, String> {
        match algorithm {
            "sha256" => Ok(Self::Sha256(Sha256::new())),
            "sha512" => Ok(Self::Sha512(Sha512::new())),
            _ => Err(diagnostics::failure(
                "unsupportedHashAlgorithm",
                "unsupportedHashAlgorithm",
            )),
        }
    }

    fn expected_hex_length(&self) -> usize {
        match self {
            Self::Sha256(_) => 64,
            Self::Sha512(_) => 128,
        }
    }

    fn update(&mut self, bytes: &[u8]) {
        match self {
            Self::Sha256(hasher) => hasher.update(bytes),
            Self::Sha512(hasher) => hasher.update(bytes),
        }
    }

    fn finalize(self) -> String {
        match self {
            Self::Sha256(hasher) => format!("{:x}", hasher.finalize()),
            Self::Sha512(hasher) => format!("{:x}", hasher.finalize()),
        }
    }
}

struct UpdateChecker {
    client: reqwest::Client,
    cached_release: Mutex<Option<CachedRelease>>,
}

impl Default for UpdateChecker {
    fn default() -> Self {
        let client = reqwest::Client::builder()
            .user_agent(RELEASE_USER_AGENT)
            .connect_timeout(Duration::from_secs(4))
            .timeout(Duration::from_secs(10))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());

        Self {
            client,
            cached_release: Mutex::new(None),
        }
    }
}

struct CachedRelease {
    fetched_at: SystemTime,
    release: ReleaseInfo,
}

#[derive(Clone, Serialize, Deserialize)]
struct ReleaseInfo {
    latest_version: String,
    release_name: String,
    raw_notes: String,
    release_url: String,
    published_at: Option<String>,
    assets: Vec<UpdateAsset>,
}

#[derive(Debug, Serialize, Deserialize)]
struct UpdaterManifest {
    version: String,
    #[serde(default)]
    notes: String,
    pub_date: Option<String>,
    #[serde(default)]
    platforms: HashMap<String, UpdaterPlatform>,
}

#[derive(Debug, Serialize, Deserialize)]
struct UpdaterPlatform {
    url: String,
    signature: String,
}

#[derive(Debug, Serialize, Clone)]
struct UpdateResponse {
    current_version: String,
    latest_version: String,
    has_update: bool,
    release_name: String,
    release_notes: String,
    release_language: String,
    release_url: String,
    published_at: Option<String>,
    assets: Vec<UpdateAsset>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
struct UpdateAsset {
    name: String,
    size: u64,
    download_url: String,
    digest: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct PersistedRelease {
    fetched_at_unix: u64,
    release: ReleaseInfo,
}

enum NameMatcher {
    Plain {
        needle: String,
        case_sensitive: bool,
    },
    Regex(Regex),
}

impl NameMatcher {
    fn new(query: &str, case_sensitive: bool, use_regex: bool) -> Result<Self, String> {
        if use_regex {
            return RegexBuilder::new(query)
                .case_insensitive(!case_sensitive)
                .build()
                .map(Self::Regex)
                .map_err(|error| diagnostics::failure("invalidRegex", error));
        }

        Ok(Self::Plain {
            needle: normalize(query, case_sensitive),
            case_sensitive,
        })
    }

    fn is_match(&self, file_name: &str) -> bool {
        match self {
            Self::Plain {
                needle,
                case_sensitive,
            } => {
                if needle.is_empty() {
                    true
                } else if *case_sensitive {
                    file_name.contains(needle)
                } else if needle.is_ascii() && file_name.is_ascii() {
                    file_name
                        .as_bytes()
                        .windows(needle.len())
                        .any(|part| part.eq_ignore_ascii_case(needle.as_bytes()))
                } else {
                    file_name.to_lowercase().contains(needle)
                }
            }
            Self::Regex(regex) => regex.is_match(file_name),
        }
    }
}

#[tauri::command]
async fn resolve_dropped_directory(paths: Vec<String>) -> Result<String, String> {
    tokio::task::spawn_blocking(move || select_dropped_directory(paths))
        .await
        .map_err(|error| diagnostics::failure("searchTaskFailed", error))?
}

fn select_dropped_directory(paths: Vec<String>) -> Result<String, String> {
    paths
        .into_iter()
        .find(|path| Path::new(path).is_dir())
        .ok_or_else(|| diagnostics::failure("invalidDirectory", "invalidDirectory"))
}

#[tauri::command]
async fn search_files(
    app: tauri::AppHandle,
    state: tauri::State<'_, SearchSessions>,
    request: SearchRequest,
) -> Result<SearchResponse, String> {
    let mut operation = Operation::start(
        "search",
        json!({"search_id":request.search_id,"root":request.root,"query":request.query,"regex":request.use_regex,"case_sensitive":request.case_sensitive,"include_hidden":request.include_hidden}),
    );
    let search_id = request.search_id.clone();
    let cancel_token = Arc::new(AtomicBool::new(false));
    state.start(search_id.clone(), cancel_token.clone())?;

    let result = tokio::task::spawn_blocking(move || perform_search(app, request, cancel_token))
        .await
        .map_err(|error| {
            diagnostics::record(
                Level::Error,
                "search.worker_failed",
                json!({"search_id": search_id, "error":error.to_string()}),
            );
            "searchTaskFailed".to_string()
        })
        .and_then(|result| result);

    state
        .cancel_tokens
        .lock()
        .map_err(|error| diagnostics::failure("searchTaskFailed", error))?
        .remove(&search_id);

    operation.finish(&result);
    result
}

#[tauri::command]
async fn verify_file_integrity(
    app: tauri::AppHandle,
    state: tauri::State<'_, IntegritySessions>,
    request: IntegrityRequest,
) -> Result<IntegrityResponse, String> {
    let mut operation = Operation::start(
        "integrity",
        json!({"operation_id":request.operation_id,"source":request.source,"path":request.path,"algorithm":request.algorithm,"selected_files":request.paths.len()}),
    );
    let operation_id = request.operation_id.clone();
    let cancel_token = Arc::new(AtomicBool::new(false));
    state
        .cancel_tokens
        .lock()
        .map_err(|error| diagnostics::failure("integrityTaskFailed", error))?
        .insert(operation_id.clone(), cancel_token.clone());

    let result =
        tokio::task::spawn_blocking(move || perform_integrity_check(app, request, cancel_token))
            .await
            .map_err(|error| diagnostics::failure("integrityTaskFailed", error))
            .and_then(|result| result);

    state
        .cancel_tokens
        .lock()
        .map_err(|error| diagnostics::failure("integrityTaskFailed", error))?
        .remove(&operation_id);

    if let Ok(response) = &result {
        diagnostics::record(
            if response.matches == Some(false) {
                Level::Warn
            } else {
                Level::Info
            },
            "integrity.summary",
            json!({"operation_id":operation_id,"files":response.files.len(),"bytes":response.bytes_read,"cancelled":response.cancelled,"matches":response.matches}),
        );
    }
    operation.finish(&result);
    result
}

#[tauri::command]
fn cancel_integrity_check(
    state: tauri::State<'_, IntegritySessions>,
    operation_id: String,
) -> Result<(), String> {
    diagnostics::record(
        Level::Info,
        "integrity.cancel_requested",
        json!({"operation_id":operation_id}),
    );
    if let Some(cancel_token) = state
        .cancel_tokens
        .lock()
        .map_err(|error| diagnostics::failure("integrityTaskFailed", error))?
        .get(&operation_id)
    {
        cancel_token.store(true, Ordering::Relaxed);
    }

    Ok(())
}

#[tauri::command]
async fn find_duplicate_files(
    app: tauri::AppHandle,
    state: tauri::State<'_, DuplicateSessions>,
    request: DuplicateScanRequest,
) -> Result<DuplicateScanResponse, String> {
    let mut operation = Operation::start(
        "duplicates.scan",
        json!({"operation_id":request.operation_id,"source":request.source,"path":request.path,"selected_files":request.paths.len()}),
    );
    let operation_id = request.operation_id.clone();
    let cancel_token = Arc::new(AtomicBool::new(false));
    state
        .cancel_tokens
        .lock()
        .map_err(|error| diagnostics::failure("duplicateTaskFailed", error))?
        .insert(operation_id.clone(), cancel_token.clone());

    let result =
        tokio::task::spawn_blocking(move || perform_duplicate_scan(app, request, cancel_token))
            .await
            .map_err(|error| diagnostics::failure("duplicateTaskFailed", error))
            .and_then(|result| result);

    state
        .cancel_tokens
        .lock()
        .map_err(|error| diagnostics::failure("duplicateTaskFailed", error))?
        .remove(&operation_id);

    if let Ok(response) = &result {
        diagnostics::record(
            if response.skipped_files > 0 {
                Level::Warn
            } else {
                Level::Info
            },
            "duplicates.summary",
            json!({"operation_id":operation_id,"groups":response.groups.len(),"files":response.total_files,"skipped":response.skipped_files,"cancelled":response.cancelled}),
        );
    }
    operation.finish(&result);
    result
}

#[tauri::command]
fn cancel_duplicate_scan(
    state: tauri::State<'_, DuplicateSessions>,
    operation_id: String,
) -> Result<(), String> {
    diagnostics::record(
        Level::Info,
        "duplicates.cancel_requested",
        json!({"operation_id":operation_id}),
    );
    if let Some(cancel_token) = state
        .cancel_tokens
        .lock()
        .map_err(|error| diagnostics::failure("duplicateTaskFailed", error))?
        .get(&operation_id)
    {
        cancel_token.store(true, Ordering::Relaxed);
    }

    Ok(())
}

#[tauri::command]
async fn move_duplicate_files_to_trash(
    request: DuplicateDeleteRequest,
) -> Result<DuplicateDeleteResponse, String> {
    let mut operation =
        Operation::start("duplicates.delete", json!({"groups":request.groups.len()}));
    let result = tokio::task::spawn_blocking(move || perform_duplicate_delete(request))
        .await
        .map_err(|error| diagnostics::failure("duplicateDeleteFailed", error))
        .and_then(|result| result);
    if let Ok(response) = &result {
        diagnostics::record(
            if response.failed_paths.is_empty() {
                Level::Info
            } else {
                Level::Warn
            },
            "duplicates.delete_summary",
            json!({"deleted":response.deleted_paths,"failed":response.failed_paths,"bytes":response.reclaimed_bytes}),
        );
    }
    operation.finish(&result);
    result
}

#[tauri::command]
fn cancel_search(state: tauri::State<'_, SearchSessions>, search_id: String) -> Result<(), String> {
    diagnostics::record(
        Level::Info,
        "search.cancel_requested",
        json!({"search_id":search_id}),
    );
    if let Some(cancel_token) = state
        .cancel_tokens
        .lock()
        .map_err(|error| diagnostics::failure("searchTaskFailed", error))?
        .get(&search_id)
    {
        cancel_token.store(true, Ordering::Relaxed);
    }

    Ok(())
}

#[tauri::command]
async fn open_path(path: String) -> Result<(), String> {
    let mut operation = Operation::start("path.open", json!({"path":path}));
    let result = tokio::task::spawn_blocking(move || open_path_native(&path))
        .await
        .map_err(|error| diagnostics::failure("openTaskFailed", error))
        .and_then(|result| result);
    operation.finish(&result);
    result
}

#[tauri::command]
async fn check_for_updates(
    app: tauri::AppHandle,
    state: tauri::State<'_, UpdateChecker>,
    language: String,
) -> Result<UpdateResponse, String> {
    let mut operation = Operation::start("update.check", json!({"language":language}));
    let result = check_for_updates_inner(app, state, language).await;
    if let Ok(response) = &result {
        diagnostics::record(
            Level::Info,
            "update.check_result",
            json!({"current_version":response.current_version,"latest_version":response.latest_version,"has_update":response.has_update,"release_language":response.release_language}),
        );
    }
    operation.finish(&result);
    result
}

async fn check_for_updates_inner(
    app: tauri::AppHandle,
    state: tauri::State<'_, UpdateChecker>,
    language: String,
) -> Result<UpdateResponse, String> {
    hydrate_update_cache(&app, &state).await;

    if let Some(release) = cached_release(&state, Some(RELEASE_CACHE_TTL))? {
        diagnostics::record(
            Level::Info,
            "update.cache_hit",
            json!({"version":release.latest_version}),
        );
        return build_update_response(&release, &language);
    }

    let stale_release = cached_release(&state, None)?;
    match fetch_release_info(&state.client).await {
        Ok(release) => {
            let response = build_update_response(&release, &language)?;
            *state
                .cached_release
                .lock()
                .map_err(|error| diagnostics::failure("updateCheckFailed", error))? =
                Some(CachedRelease {
                    fetched_at: SystemTime::now(),
                    release: release.clone(),
                });
            persist_update_cache(&app, &release).await;
            Ok(response)
        }
        Err(error) => {
            diagnostics::record(
                Level::Warn,
                "update.network_failed",
                json!({"error":error,"using_stale_cache":stale_release.is_some()}),
            );
            stale_release
                .as_ref()
                .map(|release| build_update_response(release, &language))
                .transpose()?
                .ok_or(error)
        }
    }
}

fn cached_release(
    state: &UpdateChecker,
    max_age: Option<Duration>,
) -> Result<Option<ReleaseInfo>, String> {
    let cache = state
        .cached_release
        .lock()
        .map_err(|error| diagnostics::failure("updateCheckFailed", error))?;

    Ok(cache.as_ref().and_then(|cached| {
        let elapsed = SystemTime::now()
            .duration_since(cached.fetched_at)
            .unwrap_or_default();
        let fresh_enough = max_age.is_none_or(|age| elapsed <= age);
        fresh_enough.then(|| cached.release.clone())
    }))
}

async fn hydrate_update_cache(app: &tauri::AppHandle, state: &UpdateChecker) {
    if cached_release(state, None).ok().flatten().is_some() {
        return;
    }

    let Some(cached) = load_persisted_update_cache(app).await else {
        return;
    };

    if let Ok(mut memory_cache) = state.cached_release.lock()
        && memory_cache.is_none()
    {
        *memory_cache = Some(cached);
    }
}

async fn load_persisted_update_cache(app: &tauri::AppHandle) -> Option<CachedRelease> {
    let path = update_cache_path(app).ok()?;
    let bytes = tokio::fs::read(path).await.ok()?;
    let persisted = serde_json::from_slice::<PersistedRelease>(&bytes).ok()?;

    Some(CachedRelease {
        fetched_at: UNIX_EPOCH + Duration::from_secs(persisted.fetched_at_unix),
        release: persisted.release,
    })
}

async fn persist_update_cache(app: &tauri::AppHandle, release: &ReleaseInfo) {
    let Ok(path) = update_cache_path(app) else {
        return;
    };
    let Some(parent) = path.parent() else {
        return;
    };
    let fetched_at_unix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let persisted = PersistedRelease {
        fetched_at_unix,
        release: release.clone(),
    };
    let Ok(bytes) = serde_json::to_vec(&persisted) else {
        return;
    };

    match tokio::fs::create_dir_all(parent).await {
        Ok(()) => {
            if let Err(error) = tokio::fs::write(&path, bytes).await {
                diagnostics::record(
                    Level::Warn,
                    "update.cache_write_failed",
                    json!({"path":path,"error":format!("{error:?}")}),
                );
            }
        }
        Err(error) => diagnostics::record(
            Level::Warn,
            "update.cache_directory_failed",
            json!({"path":parent,"error":format!("{error:?}")}),
        ),
    }
}

fn update_cache_path(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_cache_dir()
        .map(|directory| directory.join(RELEASE_CACHE_FILE))
        .map_err(|error| diagnostics::failure("updateCheckFailed", error))
}

async fn fetch_release_info(client: &reqwest::Client) -> Result<ReleaseInfo, String> {
    fetch_updater_manifest(client)
        .await
        .map(release_info_from_manifest)
}

async fn fetch_updater_manifest(client: &reqwest::Client) -> Result<UpdaterManifest, String> {
    let mut last_error = "updateCheckFailed".to_string();
    for attempt in 0..2 {
        let mut requests = tokio::task::JoinSet::new();
        for url in UPDATER_MANIFEST_URLS {
            let request_client = client.clone();
            requests.spawn(async move { fetch_updater_manifest_once(&request_client, url).await });
        }

        let mut best_manifest: Option<UpdaterManifest> = None;
        loop {
            let wait = if best_manifest.is_some() {
                Duration::from_secs(2)
            } else {
                Duration::from_secs(11)
            };
            let Ok(next_result) = tokio::time::timeout(wait, requests.join_next()).await else {
                break;
            };
            let Some(result) = next_result else {
                break;
            };

            match result {
                Ok(Ok(manifest)) => {
                    let replace = best_manifest
                        .as_ref()
                        .is_none_or(|best| manifest_version(&manifest) > manifest_version(best));
                    if replace {
                        best_manifest = Some(manifest);
                    }
                }
                Ok(Err(error)) => last_error = error,
                Err(error) => last_error = diagnostics::failure("updateNetworkFailed", error),
            }
        }

        if let Some(manifest) = best_manifest {
            return Ok(manifest);
        }

        if attempt == 0 {
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
    }

    Err(last_error)
}

fn manifest_version(manifest: &UpdaterManifest) -> Version {
    Version::parse(manifest.version.trim_start_matches('v'))
        .unwrap_or_else(|_| Version::new(0, 0, 0))
}

async fn fetch_updater_manifest_once(
    client: &reqwest::Client,
    url: &'static str,
) -> Result<UpdaterManifest, String> {
    diagnostics::record(Level::Info, "update.manifest_request", json!({"url":url}));
    let response = client.get(url).send().await.map_err(|error| {
        diagnostics::record(
            Level::Warn,
            "update.manifest_request_failed",
            json!({"url":url,"error":format!("{error:?}")}),
        );
        diagnostics::failure("updateNetworkFailed", error)
    })?;

    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Err(diagnostics::failure("updateNotFound", "updateNotFound"));
    }

    response
        .error_for_status()
        .map_err(|error| diagnostics::failure("updateCheckFailed", error))?
        .json::<UpdaterManifest>()
        .await
        .map_err(|error| diagnostics::failure("updateCheckFailed", error))
}

fn release_info_from_manifest(manifest: UpdaterManifest) -> ReleaseInfo {
    let latest_version = manifest.version.trim_start_matches('v').to_string();
    let mut assets_by_url = HashMap::new();
    for platform in manifest.platforms.into_values() {
        assets_by_url
            .entry(platform.url)
            .or_insert(platform.signature);
    }

    let mut assets = assets_by_url
        .into_iter()
        .map(|(download_url, signature)| UpdateAsset {
            name: download_url
                .rsplit('/')
                .next()
                .unwrap_or("update-package")
                .to_string(),
            size: 0,
            download_url,
            digest: (!signature.is_empty()).then(|| format!("minisign:{signature}")),
        })
        .collect::<Vec<_>>();
    assets.sort_by(|left, right| left.name.cmp(&right.name));

    ReleaseInfo {
        release_name: format!("FileNavigation v{latest_version}"),
        raw_notes: manifest.notes,
        release_url: format!("{RELEASE_TAG_URL}/v{latest_version}"),
        published_at: manifest.pub_date,
        latest_version,
        assets,
    }
}

fn build_update_response(release: &ReleaseInfo, language: &str) -> Result<UpdateResponse, String> {
    let current_version = env!("CARGO_PKG_VERSION").to_string();
    let current = Version::parse(&current_version)
        .map_err(|error| diagnostics::failure("versionCompareFailed", error))?;
    let latest = Version::parse(&release.latest_version)
        .map_err(|error| diagnostics::failure("versionCompareFailed", error))?;

    let (release_notes, release_language) = localized_release_notes(&release.raw_notes, language);

    Ok(UpdateResponse {
        current_version,
        latest_version: release.latest_version.clone(),
        has_update: latest > current,
        release_name: release.release_name.clone(),
        release_notes,
        release_language,
        release_url: release.release_url.clone(),
        published_at: release.published_at.clone(),
        assets: release.assets.clone(),
    })
}

fn localized_release_notes(body: &str, language: &str) -> (String, String) {
    let candidates = release_language_candidates(language);
    for candidate in candidates {
        if let Some(notes) = extract_lang_block(body, &candidate) {
            return (notes, candidate);
        }
    }

    if let Some(notes) = extract_lang_block(body, "en") {
        return (notes, "en".to_string());
    }

    (body.to_string(), "raw".to_string())
}

fn release_language_candidates(language: &str) -> Vec<String> {
    let mut candidates = vec![language.to_string()];
    if let Some(base) = language.split('-').next()
        && base != language
    {
        candidates.push(base.to_string());
    }

    match language {
        "zh" | "zh-CN" | "zh-Hans" => candidates.push("zh-CN".to_string()),
        "zh-TW" | "zh-Hant" => candidates.push("zh-TW".to_string()),
        "pt" | "pt-BR" | "pt-PT" => candidates.push("pt-BR".to_string()),
        _ => {}
    }

    candidates.dedup();
    candidates
}

fn extract_lang_block(body: &str, language: &str) -> Option<String> {
    let start_marker = format!("<!-- lang:{language} -->");
    let end_marker = "<!-- /lang -->";
    let start = body.find(&start_marker)? + start_marker.len();
    let rest = &body[start..];
    let end = rest.find(end_marker).unwrap_or(rest.len());
    let notes = rest[..end].trim();

    if notes.is_empty() {
        None
    } else {
        Some(notes.to_string())
    }
}

fn perform_integrity_check(
    app: tauri::AppHandle,
    request: IntegrityRequest,
    cancel_token: Arc<AtomicBool>,
) -> Result<IntegrityResponse, String> {
    const BUFFER_SIZE: usize = 1024 * 1024;

    let started = Instant::now();
    let mut last_log = Instant::now();
    let algorithm = request.algorithm.to_ascii_lowercase();
    let expected_hex_length = IntegrityHasher::new(&algorithm)?.expected_hex_length();
    let expected_hash =
        normalize_expected_hash(request.expected_hash.as_deref(), expected_hex_length)?;
    let (root, targets) = match collect_integrity_targets(&request, &cancel_token) {
        Ok(targets) => targets,
        Err(error) if error == "integrityCancelled" => {
            return Ok(cancelled_integrity_response(
                request,
                algorithm,
                expected_hash,
                Vec::new(),
                IntegrityProgress {
                    operation_id: String::new(),
                    bytes_read: 0,
                    total_bytes: 0,
                    files_completed: 0,
                    total_files: 0,
                    current_path: String::new(),
                    elapsed_ms: started.elapsed().as_millis(),
                },
            ));
        }
        Err(error) => return Err(error),
    };
    let total_files = targets.len();
    let total_bytes = targets.iter().try_fold(0_u64, |total, path| {
        if cancel_token.load(Ordering::Relaxed) {
            return Err("integrityCancelled".to_string());
        }
        let size = path
            .metadata()
            .map_err(|error| diagnostics::failure_at("fileReadFailed", error, path))?
            .len();
        Ok::<u64, String>(total.saturating_add(size))
    });
    let total_bytes = match total_bytes {
        Ok(total) => total,
        Err(error) if error == "integrityCancelled" => {
            return Ok(cancelled_integrity_response(
                request,
                algorithm,
                expected_hash,
                Vec::new(),
                IntegrityProgress {
                    operation_id: String::new(),
                    bytes_read: 0,
                    total_bytes: 0,
                    files_completed: 0,
                    total_files,
                    current_path: String::new(),
                    elapsed_ms: started.elapsed().as_millis(),
                },
            ));
        }
        Err(error) => return Err(error),
    };
    let mut buffer = vec![0_u8; BUFFER_SIZE];
    let mut bytes_read = 0_u64;
    let mut last_emit = Instant::now();

    let mut files = Vec::with_capacity(total_files);

    for (index, path) in targets.iter().enumerate() {
        let initial_metadata = path
            .metadata()
            .map_err(|error| diagnostics::failure_at("fileReadFailed", error, path))?;
        let mut reader = BufReader::with_capacity(
            BUFFER_SIZE,
            File::open(path)
                .map_err(|error| diagnostics::failure_at("fileReadFailed", error, path))?,
        );
        let mut file_hasher = IntegrityHasher::new(&algorithm)?;

        loop {
            if cancel_token.load(Ordering::Relaxed) {
                let progress = IntegrityProgress {
                    operation_id: request.operation_id.clone(),
                    bytes_read,
                    total_bytes,
                    files_completed: index,
                    total_files,
                    current_path: path.to_string_lossy().to_string(),
                    elapsed_ms: started.elapsed().as_millis(),
                };
                let _ = app.emit("integrity-progress", progress.clone());
                return Ok(cancelled_integrity_response(
                    request,
                    algorithm,
                    expected_hash,
                    files,
                    progress,
                ));
            }

            let count = reader
                .read(&mut buffer)
                .map_err(|error| diagnostics::failure_at("fileReadFailed", error, path))?;
            if count == 0 {
                break;
            }

            file_hasher.update(&buffer[..count]);
            bytes_read += count as u64;
            if last_log.elapsed().as_secs() >= 10 {
                diagnostics::record(
                    Level::Info,
                    "integrity.progress",
                    json!({"operation_id":request.operation_id,"path":path,"bytes_read":bytes_read,"total_bytes":total_bytes,"completed_files":files.len(),"total_files":total_files,"elapsed_ms":started.elapsed().as_millis()}),
                );
                last_log = Instant::now();
            }
            if last_emit.elapsed().as_millis() >= 100 {
                let _ = app.emit(
                    "integrity-progress",
                    IntegrityProgress {
                        operation_id: request.operation_id.clone(),
                        bytes_read,
                        total_bytes,
                        files_completed: index,
                        total_files,
                        current_path: path.to_string_lossy().to_string(),
                        elapsed_ms: started.elapsed().as_millis(),
                    },
                );
                last_emit = Instant::now();
            }
        }

        let final_metadata = path
            .metadata()
            .map_err(|error| diagnostics::failure_at("fileReadFailed", error, path))?;
        if initial_metadata.len() != final_metadata.len()
            || initial_metadata.modified().ok() != final_metadata.modified().ok()
        {
            return Err(diagnostics::failure(
                "fileChangedDuringCheck",
                "fileChangedDuringCheck",
            ));
        }

        files.push(IntegrityFileResult {
            path: path.to_string_lossy().to_string(),
            relative_path: relative_path(&root, path),
            hash: file_hasher.finalize(),
            size: final_metadata.len(),
        });
    }

    if request.source == "folder" {
        let (_, current_targets) = match collect_integrity_targets(&request, &cancel_token) {
            Ok(targets) => targets,
            Err(error) if error == "integrityCancelled" => {
                return Ok(cancelled_integrity_response(
                    request,
                    algorithm,
                    expected_hash,
                    files,
                    IntegrityProgress {
                        operation_id: String::new(),
                        bytes_read,
                        total_bytes,
                        files_completed: total_files,
                        total_files,
                        current_path: String::new(),
                        elapsed_ms: started.elapsed().as_millis(),
                    },
                ));
            }
            Err(error) => return Err(error),
        };
        if current_targets != targets {
            return Err(diagnostics::failure(
                "fileChangedDuringCheck",
                "fileChangedDuringCheck",
            ));
        }
    }

    let aggregate_hash = aggregate_integrity_hash(&algorithm, &files)?;
    let matches = expected_hash
        .as_ref()
        .map(|expected| expected == &aggregate_hash);
    let _ = app.emit(
        "integrity-progress",
        IntegrityProgress {
            operation_id: request.operation_id.clone(),
            bytes_read,
            total_bytes,
            files_completed: total_files,
            total_files,
            current_path: String::new(),
            elapsed_ms: started.elapsed().as_millis(),
        },
    );

    Ok(IntegrityResponse {
        operation_id: request.operation_id,
        path: request.path,
        algorithm,
        aggregate_hash,
        expected_hash,
        matches,
        files,
        total_files,
        bytes_read,
        total_bytes,
        elapsed_ms: started.elapsed().as_millis(),
        cancelled: false,
    })
}

fn cancelled_integrity_response(
    request: IntegrityRequest,
    algorithm: String,
    expected_hash: Option<String>,
    files: Vec<IntegrityFileResult>,
    progress: IntegrityProgress,
) -> IntegrityResponse {
    IntegrityResponse {
        operation_id: request.operation_id,
        path: request.path,
        algorithm,
        aggregate_hash: String::new(),
        expected_hash,
        matches: None,
        files,
        total_files: progress.total_files,
        bytes_read: progress.bytes_read,
        total_bytes: progress.total_bytes,
        elapsed_ms: progress.elapsed_ms,
        cancelled: true,
    }
}

fn collect_integrity_targets(
    request: &IntegrityRequest,
    cancel_token: &AtomicBool,
) -> Result<(PathBuf, Vec<PathBuf>), String> {
    if cancel_token.load(Ordering::Relaxed) {
        return Err("integrityCancelled".to_string());
    }

    let mut targets = match request.source.as_str() {
        "file" => {
            let path = PathBuf::from(request.path.trim());
            validate_path_kind(&path, false, "invalidFile")?;
            vec![path]
        }
        "folder" => {
            let root = PathBuf::from(request.path.trim());
            validate_path_kind(&root, true, "invalidDirectory")?;
            collect_folder_files(&root, cancel_token)?
        }
        "filtered" => {
            if request.paths.is_empty() {
                return Err(diagnostics::failure("noFilteredFiles", "noFilteredFiles"));
            }
            request
                .paths
                .iter()
                .map(|path| PathBuf::from(path.trim()))
                .collect()
        }
        _ => {
            return Err(diagnostics::failure(
                "invalidIntegritySource",
                "invalidIntegritySource",
            ));
        }
    };

    let mut unique = HashSet::new();
    targets.retain(|path| unique.insert(path.clone()));
    for path in &targets {
        validate_path_kind(path, false, "invalidFile")?;
    }

    let root = match request.source.as_str() {
        "file" => targets[0]
            .parent()
            .unwrap_or_else(|| Path::new(""))
            .to_path_buf(),
        "folder" => PathBuf::from(request.path.trim()),
        "filtered" => request
            .root
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .unwrap_or_default(),
        _ => unreachable!(),
    };

    targets.sort_by(|left, right| {
        relative_path(&root, left)
            .to_lowercase()
            .cmp(&relative_path(&root, right).to_lowercase())
            .then_with(|| relative_path(&root, left).cmp(&relative_path(&root, right)))
    });
    Ok((root, targets))
}

fn collect_folder_files(root: &Path, cancel_token: &AtomicBool) -> Result<Vec<PathBuf>, String> {
    diagnostics::record(Level::Info, "folder.index_started", json!({"root":root}));
    let mut queue = VecDeque::from([root.to_path_buf()]);
    let mut files = Vec::new();
    let mut last_log = Instant::now();

    while let Some(directory) = queue.pop_front() {
        if cancel_token.load(Ordering::Relaxed) {
            return Err("integrityCancelled".to_string());
        }
        let entries = fs::read_dir(&directory)
            .map_err(|error| diagnostics::failure_at("folderReadFailed", error, &directory))?;
        if last_log.elapsed().as_secs() >= 10 {
            diagnostics::record(
                Level::Info,
                "folder.index_progress",
                json!({"root":root,"path":directory,"files":files.len(),"pending_directories":queue.len()}),
            );
            last_log = Instant::now();
        }
        for entry in entries {
            if cancel_token.load(Ordering::Relaxed) {
                return Err("integrityCancelled".to_string());
            }
            let entry = entry
                .map_err(|error| diagnostics::failure_at("folderReadFailed", error, &directory))?;
            let file_type = entry
                .file_type()
                .map_err(|error| diagnostics::failure("folderReadFailed", error))?;
            if file_type.is_dir()
                && !is_directory_link(
                    &entry
                        .metadata()
                        .map_err(|error| diagnostics::failure("folderReadFailed", error))?,
                )
            {
                queue.push_back(entry.path());
            } else if file_type.is_file() {
                files.push(entry.path());
            }
        }
    }

    diagnostics::record(
        Level::Info,
        "folder.index_completed",
        json!({"root":root,"files":files.len()}),
    );
    Ok(files)
}

#[derive(Clone)]
struct DuplicateCandidate {
    path: PathBuf,
    relative_path: String,
    size: u64,
    modified_ms: u64,
}

fn perform_duplicate_scan(
    app: tauri::AppHandle,
    request: DuplicateScanRequest,
    cancel_token: Arc<AtomicBool>,
) -> Result<DuplicateScanResponse, String> {
    let started = Instant::now();
    let mut last_log = Instant::now();
    let (root, targets) = match collect_duplicate_targets(&request, &cancel_token) {
        Ok(targets) => targets,
        Err(error) if error == "duplicateCancelled" => {
            return Ok(cancelled_duplicate_response(
                request.operation_id,
                0,
                0,
                started,
            ));
        }
        Err(error) => return Err(error),
    };
    let total_files = targets.len();
    let mut skipped_files = 0_usize;
    let mut files_by_size: HashMap<u64, Vec<DuplicateCandidate>> = HashMap::new();
    let mut last_emit = Instant::now();

    for (index, path) in targets.into_iter().enumerate() {
        if cancel_token.load(Ordering::Relaxed) {
            return Ok(cancelled_duplicate_response(
                request.operation_id,
                total_files,
                skipped_files,
                started,
            ));
        }

        let metadata = match fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(error) => {
                skipped_files += 1;
                if skipped_files <= 20 {
                    diagnostics::record(
                        Level::Warn,
                        "duplicates.metadata_failed",
                        json!({"operation_id":request.operation_id,"path":path,"error":format!("{error:?}")}),
                    );
                }
                continue;
            }
        };
        if !metadata.file_type().is_file() {
            skipped_files += 1;
            continue;
        }
        if last_log.elapsed().as_secs() >= 10 {
            diagnostics::record(
                Level::Info,
                "duplicates.index_progress",
                json!({"operation_id":request.operation_id,"processed_files":index+1,"total_files":total_files,"skipped":skipped_files,"elapsed_ms":started.elapsed().as_millis()}),
            );
            last_log = Instant::now();
        }
        let modified_ms = metadata
            .modified()
            .ok()
            .and_then(|value| value.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |value| value.as_millis().min(u64::MAX as u128) as u64);
        let current_path = path.to_string_lossy().to_string();
        files_by_size
            .entry(metadata.len())
            .or_default()
            .push(DuplicateCandidate {
                relative_path: relative_path(&root, &path),
                path,
                size: metadata.len(),
                modified_ms,
            });
        if last_emit.elapsed().as_millis() >= 100 {
            let _ = app.emit(
                "duplicate-progress",
                DuplicateProgress {
                    operation_id: request.operation_id.clone(),
                    stage: "indexing".to_string(),
                    files_processed: index + 1,
                    total_files,
                    bytes_read: 0,
                    total_bytes: 0,
                    current_path,
                    elapsed_ms: started.elapsed().as_millis(),
                },
            );
            last_emit = Instant::now();
        }
    }

    let mut candidates = files_by_size
        .into_values()
        .filter(|files| files.len() > 1)
        .flatten()
        .collect::<Vec<_>>();
    candidates.sort_by(|left, right| {
        left.relative_path
            .to_lowercase()
            .cmp(&right.relative_path.to_lowercase())
            .then_with(|| left.relative_path.cmp(&right.relative_path))
    });
    let total_bytes = candidates
        .iter()
        .fold(0_u64, |total, file| total.saturating_add(file.size));
    let candidate_count = candidates.len();
    let mut bytes_read = 0_u64;
    let mut files_by_hash: HashMap<(u64, String), Vec<DuplicateCandidate>> = HashMap::new();
    last_emit = Instant::now();

    for (index, candidate) in candidates.into_iter().enumerate() {
        if cancel_token.load(Ordering::Relaxed) {
            return Ok(cancelled_duplicate_response(
                request.operation_id,
                total_files,
                skipped_files,
                started,
            ));
        }

        let hash_result = hash_duplicate_file(&candidate.path, Some(&cancel_token), |count| {
            bytes_read = bytes_read.saturating_add(count as u64);
            if last_emit.elapsed().as_millis() >= 100 {
                let _ = app.emit(
                    "duplicate-progress",
                    DuplicateProgress {
                        operation_id: request.operation_id.clone(),
                        stage: "hashing".to_string(),
                        files_processed: index,
                        total_files: candidate_count,
                        bytes_read,
                        total_bytes,
                        current_path: candidate.path.to_string_lossy().to_string(),
                        elapsed_ms: started.elapsed().as_millis(),
                    },
                );
                last_emit = Instant::now();
            }
        });

        match hash_result {
            Ok(hash) => files_by_hash
                .entry((candidate.size, hash))
                .or_default()
                .push(candidate),
            Err(error) if error == "duplicateCancelled" => {
                return Ok(cancelled_duplicate_response(
                    request.operation_id,
                    total_files,
                    skipped_files,
                    started,
                ));
            }
            Err(error) => {
                skipped_files += 1;
                if skipped_files <= 20 {
                    diagnostics::record(
                        Level::Warn,
                        "duplicates.hash_failed",
                        json!({"operation_id":request.operation_id,"path":candidate.path,"error":error}),
                    );
                }
            }
        }
    }

    let mut groups = files_by_hash
        .into_iter()
        .filter_map(|((size, hash), mut files)| {
            if files.len() < 2 {
                return None;
            }
            files.sort_by(|left, right| {
                left.relative_path
                    .to_lowercase()
                    .cmp(&right.relative_path.to_lowercase())
                    .then_with(|| left.relative_path.cmp(&right.relative_path))
            });
            let reclaimable_bytes = size.saturating_mul((files.len() - 1) as u64);
            Some(DuplicateGroup {
                hash,
                size,
                reclaimable_bytes,
                files: files
                    .into_iter()
                    .map(|file| DuplicateFileResult {
                        path: file.path.to_string_lossy().to_string(),
                        relative_path: file.relative_path,
                        size: file.size,
                        modified_ms: file.modified_ms,
                    })
                    .collect(),
            })
        })
        .collect::<Vec<_>>();
    groups.sort_by(|left, right| {
        right
            .reclaimable_bytes
            .cmp(&left.reclaimable_bytes)
            .then_with(|| {
                left.files[0]
                    .relative_path
                    .cmp(&right.files[0].relative_path)
            })
    });

    let duplicate_files = groups.iter().map(|group| group.files.len() - 1).sum();
    let reclaimable_bytes = groups.iter().fold(0_u64, |total, group| {
        total.saturating_add(group.reclaimable_bytes)
    });
    let _ = app.emit(
        "duplicate-progress",
        DuplicateProgress {
            operation_id: request.operation_id.clone(),
            stage: "complete".to_string(),
            files_processed: candidate_count,
            total_files: candidate_count,
            bytes_read,
            total_bytes,
            current_path: String::new(),
            elapsed_ms: started.elapsed().as_millis(),
        },
    );

    Ok(DuplicateScanResponse {
        operation_id: request.operation_id,
        groups,
        total_files,
        duplicate_files,
        reclaimable_bytes,
        bytes_read,
        skipped_files,
        elapsed_ms: started.elapsed().as_millis(),
        cancelled: false,
    })
}

fn cancelled_duplicate_response(
    operation_id: String,
    total_files: usize,
    skipped_files: usize,
    started: Instant,
) -> DuplicateScanResponse {
    DuplicateScanResponse {
        operation_id,
        groups: Vec::new(),
        total_files,
        duplicate_files: 0,
        reclaimable_bytes: 0,
        bytes_read: 0,
        skipped_files,
        elapsed_ms: started.elapsed().as_millis(),
        cancelled: true,
    }
}

fn collect_duplicate_targets(
    request: &DuplicateScanRequest,
    cancel_token: &AtomicBool,
) -> Result<(PathBuf, Vec<PathBuf>), String> {
    let (root, mut targets) = match request.source.as_str() {
        "folder" => {
            let root = PathBuf::from(request.path.trim());
            validate_path_kind(&root, true, "invalidDirectory")?;
            let targets = collect_folder_files(&root, cancel_token).map_err(|error| {
                if error == "integrityCancelled" {
                    "duplicateCancelled".to_string()
                } else {
                    error
                }
            })?;
            (root, targets)
        }
        "filtered" => {
            if request.paths.is_empty() {
                return Err(diagnostics::failure("noFilteredFiles", "noFilteredFiles"));
            }
            let root = request
                .root
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(PathBuf::from)
                .unwrap_or_default();
            let targets = request
                .paths
                .iter()
                .map(|path| PathBuf::from(path.trim()))
                .collect();
            (root, targets)
        }
        _ => {
            return Err(diagnostics::failure(
                "invalidDuplicateSource",
                "invalidDuplicateSource",
            ));
        }
    };

    let mut unique = HashSet::new();
    targets.retain(|path| unique.insert(path.clone()));
    Ok((root, targets))
}

fn hash_duplicate_file<F>(
    path: &Path,
    cancel_token: Option<&AtomicBool>,
    mut on_read: F,
) -> Result<String, String>
where
    F: FnMut(usize),
{
    const BUFFER_SIZE: usize = 1024 * 1024;

    let initial_metadata = fs::symlink_metadata(path)
        .map_err(|error| diagnostics::failure_at("fileReadFailed", error, path))?;
    if !initial_metadata.file_type().is_file() {
        return Err(diagnostics::failure("invalidFile", "invalidFile"));
    }
    let mut reader = BufReader::with_capacity(
        BUFFER_SIZE,
        File::open(path).map_err(|error| diagnostics::failure_at("fileReadFailed", error, path))?,
    );
    let mut hasher = Sha256::new();
    let mut buffer = vec![0_u8; BUFFER_SIZE];

    loop {
        if cancel_token.is_some_and(|token| token.load(Ordering::Relaxed)) {
            return Err("duplicateCancelled".to_string());
        }
        let count = reader
            .read(&mut buffer)
            .map_err(|error| diagnostics::failure_at("fileReadFailed", error, path))?;
        if count == 0 {
            break;
        }
        hasher.update(&buffer[..count]);
        on_read(count);
    }

    let final_metadata = fs::symlink_metadata(path)
        .map_err(|error| diagnostics::failure_at("fileReadFailed", error, path))?;
    if initial_metadata.len() != final_metadata.len()
        || initial_metadata.modified().ok() != final_metadata.modified().ok()
    {
        return Err(diagnostics::failure(
            "fileChangedDuringCheck",
            "fileChangedDuringCheck",
        ));
    }

    Ok(format!("{:x}", hasher.finalize()))
}

fn perform_duplicate_delete(
    request: DuplicateDeleteRequest,
) -> Result<DuplicateDeleteResponse, String> {
    if request.groups.is_empty() {
        return Err(diagnostics::failure(
            "noDuplicateSelection",
            "noDuplicateSelection",
        ));
    }

    let mut keep_paths = HashSet::new();
    let mut delete_paths = HashSet::new();
    let mut validated = Vec::new();

    for group in request.groups {
        let expected_hash = group.hash.trim().to_ascii_lowercase();
        if expected_hash.len() != 64
            || !expected_hash
                .chars()
                .all(|character| character.is_ascii_hexdigit())
            || group.delete_paths.is_empty()
        {
            return Err(diagnostics::failure(
                "duplicateSelectionChanged",
                "duplicateSelectionChanged",
            ));
        }

        let keep_path = PathBuf::from(group.keep_path.trim());
        if !keep_paths.insert(keep_path.clone())
            || hash_duplicate_file(&keep_path, None, |_| {})
                .map_err(|error| diagnostics::failure("duplicateSelectionChanged", error))?
                != expected_hash
        {
            return Err(diagnostics::failure(
                "duplicateSelectionChanged",
                "duplicateSelectionChanged",
            ));
        }

        for value in group.delete_paths {
            let path = PathBuf::from(value.trim());
            if path == keep_path || !delete_paths.insert(path.clone()) {
                return Err(diagnostics::failure(
                    "duplicateSelectionChanged",
                    "duplicateSelectionChanged",
                ));
            }
            let metadata = fs::symlink_metadata(&path)
                .map_err(|error| diagnostics::failure("duplicateSelectionChanged", error))?;
            if !metadata.file_type().is_file()
                || hash_duplicate_file(&path, None, |_| {})
                    .map_err(|error| diagnostics::failure("duplicateSelectionChanged", error))?
                    != expected_hash
            {
                return Err(diagnostics::failure(
                    "duplicateSelectionChanged",
                    "duplicateSelectionChanged",
                ));
            }
            validated.push((path, metadata.len()));
        }
    }

    if keep_paths.iter().any(|path| delete_paths.contains(path)) {
        return Err(diagnostics::failure(
            "duplicateSelectionChanged",
            "duplicateSelectionChanged",
        ));
    }

    let mut deleted_paths = Vec::new();
    let mut failed_paths = Vec::new();
    let mut reclaimed_bytes = 0_u64;
    for (path, size) in validated {
        let display_path = path.to_string_lossy().to_string();
        match trash::delete(&path) {
            Ok(()) => {
                reclaimed_bytes = reclaimed_bytes.saturating_add(size);
                diagnostics::record(
                    Level::Info,
                    "duplicates.file_trashed",
                    json!({"path":display_path,"bytes":size}),
                );
                deleted_paths.push(display_path);
            }
            Err(error) => {
                diagnostics::record(
                    Level::Error,
                    "duplicates.trash_failed",
                    json!({"path":display_path,"error":format!("{error:?}")}),
                );
                failed_paths.push(display_path);
            }
        }
    }

    Ok(DuplicateDeleteResponse {
        deleted_paths,
        failed_paths,
        reclaimed_bytes,
    })
}

fn aggregate_integrity_hash(
    algorithm: &str,
    files: &[IntegrityFileResult],
) -> Result<String, String> {
    if files.len() == 1 {
        return Ok(files[0].hash.clone());
    }

    let mut hasher = IntegrityHasher::new(algorithm)?;
    for file in files {
        hasher.update(file.relative_path.as_bytes());
        hasher.update(&[0]);
        hasher.update(file.hash.as_bytes());
        hasher.update(b"\n");
    }
    Ok(hasher.finalize())
}

fn normalize_expected_hash(
    value: Option<&str>,
    expected_length: usize,
) -> Result<Option<String>, String> {
    let Some(value) = value else {
        return Ok(None);
    };
    let normalized = value
        .chars()
        .filter(|character| !character.is_whitespace())
        .collect::<String>()
        .to_ascii_lowercase();

    if normalized.is_empty() {
        return Ok(None);
    }
    if normalized.len() != expected_length
        || !normalized
            .chars()
            .all(|character| character.is_ascii_hexdigit())
    {
        return Err(diagnostics::failure(
            "invalidExpectedHash",
            "invalidExpectedHash",
        ));
    }

    Ok(Some(normalized))
}

fn perform_search(
    app: tauri::AppHandle,
    request: SearchRequest,
    cancel_token: Arc<AtomicBool>,
) -> Result<SearchResponse, String> {
    scan_directory(request, cancel_token, |progress| {
        emit_progress(&app, progress);
    })
}

#[track_caller]
fn validate_path_kind(path: &Path, directory: bool, key: &str) -> Result<(), String> {
    let metadata = fs::metadata(path).map_err(|error| diagnostics::failure_at(key, error, path))?;
    if if directory {
        metadata.is_dir()
    } else {
        metadata.is_file()
    } {
        Ok(())
    } else {
        Err(diagnostics::failure_at(
            key,
            if directory {
                "expected directory"
            } else {
                "expected regular file"
            },
            path,
        ))
    }
}

fn scan_directory<F>(
    request: SearchRequest,
    cancel_token: Arc<AtomicBool>,
    mut report_progress: F,
) -> Result<SearchResponse, String>
where
    F: FnMut(SearchProgress),
{
    let mut metrics = SearchMetrics::new();
    let search_id = request.search_id;
    let setup = metrics
        .measure(Phase::ValidateRoot, || {
            let root = PathBuf::from(request.root.trim());
            validate_path_kind(&root, true, "invalidDirectory").map(|()| root)
        })
        .and_then(|root| {
            metrics
                .measure(Phase::PrepareMatcher, || {
                    NameMatcher::new(
                        request.query.trim(),
                        request.case_sensitive,
                        request.use_regex,
                    )
                })
                .map(|matcher| (root, matcher))
        });
    let (root, matcher) = match setup {
        Ok(setup) => setup,
        Err(error) => {
            let elapsed = metrics.elapsed();
            diagnostics::record(
                Level::Error,
                "search.summary",
                json!({"search_id":search_id,"status":"failed","error":error,"files_scanned":0,
                    "directories_scanned":0,"directories_opened":0,"matched_files":0,"matched_directories":0,
                    "skipped":0,"skipped_entries":0,"skipped_by_reason":metrics.skip_reasons(),
                    "elapsed_ms":elapsed.as_millis(),"elapsed_us":elapsed.as_micros(),
                    "phase_elapsed_us":metrics.timings_us(elapsed)}),
            );
            return Err(error);
        }
    };
    let search_root = root.clone();
    let mut queue = VecDeque::from([root]);
    let mut results = Vec::new();
    let mut files_scanned = 0;
    let mut directories_scanned = 1;
    let mut directories_opened = 0;
    let mut matched = SearchMatchCounts::default();
    let mut cancelled = false;
    let mut last_emit = Instant::now();
    let mut last_log = Instant::now();
    let mut detailed_warnings = 0_u64;

    while let Some(directory) = queue.pop_front() {
        if cancel_token.load(Ordering::Relaxed) {
            cancelled = true;
            break;
        }

        let mut entries = match metrics.measure(Phase::OpenDirectory, || fs::read_dir(&directory)) {
            Ok(entries) => entries,
            Err(error) => {
                metrics.skip_io(&error);
                if detailed_warnings < 20 {
                    metrics.measure(Phase::WriteDiagnostics, || diagnostics::record(
                        Level::Warn,
                        "search.read_directory_failed",
                        json!({"search_id":search_id,"path":directory,"error":error.to_string(),"os_error":error.raw_os_error(),"kind":format!("{:?}",error.kind())}),
                    ));
                    detailed_warnings += 1;
                }
                continue;
            }
        };
        directories_opened += 1;

        while let Some(entry) = metrics.measure(Phase::ReadEntry, || entries.next()) {
            let entry = match entry {
                Ok(entry) => entry,
                Err(error) => {
                    metrics.skip_io(&error);
                    if detailed_warnings < 20 {
                        metrics.measure(Phase::WriteDiagnostics, || diagnostics::record(
                            Level::Warn,
                            "search.read_entry_failed",
                            json!({"search_id":search_id,"path":directory,"error":format!("{error:?}")}),
                        ));
                        detailed_warnings += 1;
                    }
                    continue;
                }
            };
            if cancel_token.load(Ordering::Relaxed) {
                cancelled = true;
                break;
            }

            let (path, file_name, hidden_name) = metrics.measure(Phase::PrepareEntry, || {
                let file_name = entry.file_name().to_string_lossy().into_owned();
                let hidden_name = !request.include_hidden && file_name.starts_with('.');
                (entry.path(), file_name, hidden_name)
            });
            if hidden_name {
                metrics.skip_hidden();
                continue;
            }

            let metadata = match metrics.measure(Phase::ReadMetadata, || entry.metadata()) {
                Ok(metadata) => metadata,
                Err(error) => {
                    metrics.skip_io(&error);
                    if detailed_warnings < 20 {
                        metrics.measure(Phase::WriteDiagnostics, || diagnostics::record(
                            Level::Warn,
                            "search.metadata_failed",
                            json!({"search_id":search_id,"path":path,"error":error.to_string(),"os_error":error.raw_os_error()}),
                        ));
                        detailed_warnings += 1;
                    }
                    continue;
                }
            };

            let classification = metrics.measure(Phase::FilterAndTraverse, || {
                if !request.include_hidden && is_hidden(&metadata, &file_name) {
                    return None;
                }
                let is_dir = entry_is_directory(&metadata);
                let is_link = is_dir && is_directory_link(&metadata);
                if is_dir {
                    directories_scanned += 1;
                    if !is_link {
                        queue.push_back(path.clone());
                    }
                } else {
                    files_scanned += 1;
                }
                Some((is_dir, is_link))
            });
            let Some((is_dir, is_link)) = classification else {
                metrics.skip_hidden();
                continue;
            };
            if is_link {
                metrics.skip("directory_link_not_followed");
                if detailed_warnings < 20 {
                    metrics.measure(Phase::WriteDiagnostics, || {
                        diagnostics::record(
                            Level::Warn,
                            "search.directory_link_not_followed",
                            json!({"search_id":search_id,"path":path}),
                        )
                    });
                    detailed_warnings += 1;
                }
            }

            if metrics.measure(Phase::MatchName, || matcher.is_match(&file_name)) {
                metrics.measure(Phase::BuildResult, || {
                    matched.record(is_dir);
                    results.push(to_result(
                        &search_root,
                        path.clone(),
                        file_name,
                        metadata,
                        is_dir,
                    ));
                });
            }

            if last_emit.elapsed().as_millis() >= 120 {
                let elapsed_ms = metrics.elapsed().as_millis();
                let skipped_entries = metrics.operational_skips();
                metrics.measure(Phase::EmitProgress, || {
                    report_progress(SearchProgress {
                        search_id: search_id.clone(),
                        files_scanned,
                        directories_scanned,
                        files_matched: matched.files,
                        directories_matched: matched.directories,
                        skipped_entries,
                        current_path: path.to_string_lossy().to_string(),
                        elapsed_ms,
                    })
                });
                last_emit = Instant::now();
            }
            if last_log.elapsed().as_secs() >= 10 {
                let elapsed = metrics.elapsed();
                let timing = metrics.timings_us(elapsed);
                let skipped = metrics.total_skips();
                let skipped_by_reason = metrics.skip_reasons();
                metrics.measure(Phase::WriteDiagnostics, || diagnostics::record(
                    Level::Info,
                    "search.progress",
                    json!({"search_id":search_id,"files_scanned":files_scanned,"directories_scanned":directories_scanned,"directories_opened":directories_opened,
                        "matched_files":matched.files,"matched_directories":matched.directories,
                        "skipped":skipped,"skipped_by_reason":skipped_by_reason,"pending_directories":queue.len(),"path":path,
                        "elapsed_ms":elapsed.as_millis(),"elapsed_us":elapsed.as_micros(),"phase_elapsed_us":timing}),
                ));
                last_log = Instant::now();
            }
        }

        if cancelled {
            break;
        }
    }

    let elapsed_ms = metrics.elapsed().as_millis();
    let skipped_entries = metrics.operational_skips();
    metrics.measure(Phase::EmitProgress, || {
        report_progress(SearchProgress {
            search_id: search_id.clone(),
            files_scanned,
            directories_scanned,
            files_matched: matched.files,
            directories_matched: matched.directories,
            skipped_entries,
            current_path: String::new(),
            elapsed_ms,
        })
    });

    let elapsed = metrics.elapsed();
    diagnostics::record(
        if skipped_entries > 0 {
            Level::Warn
        } else {
            Level::Info
        },
        "search.summary",
        json!({"search_id":search_id,"status":if cancelled {"cancelled"} else {"completed"},
            "files_scanned":files_scanned,"directories_scanned":directories_scanned,"directories_opened":directories_opened,
            "matched_files":matched.files,"matched_directories":matched.directories,
            "skipped":metrics.total_skips(),"skipped_entries":skipped_entries,"skipped_by_reason":metrics.skip_reasons(),
            "detailed_warnings":detailed_warnings,"cancelled":cancelled,
            "elapsed_ms":elapsed.as_millis(),"elapsed_us":elapsed.as_micros(),"phase_elapsed_us":metrics.timings_us(elapsed)}),
    );
    Ok(SearchResponse {
        search_id,
        results,
        stats: SearchStats {
            files_scanned,
            directories_scanned,
            files_matched: matched.files,
            directories_matched: matched.directories,
            skipped_entries,
            elapsed_ms: elapsed.as_millis(),
        },
        cancelled,
    })
}

fn emit_progress(app: &tauri::AppHandle, progress: SearchProgress) {
    let _ = app.emit("search-progress", progress);
}

fn entry_is_directory(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        metadata.file_attributes() & 0x10 != 0
    }
    #[cfg(not(windows))]
    {
        metadata.is_dir()
    }
}

fn is_directory_link(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        metadata.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        metadata.file_type().is_symlink()
    }
}

fn normalize(value: &str, case_sensitive: bool) -> String {
    if case_sensitive {
        value.to_string()
    } else {
        value.to_lowercase()
    }
}

fn to_result(
    root: &Path,
    path: PathBuf,
    name: String,
    metadata: fs::Metadata,
    is_dir: bool,
) -> SearchResult {
    SearchResult {
        name,
        path: path.to_string_lossy().to_string(),
        relative_path: relative_path(root, &path),
        kind: if is_dir { "directory" } else { "file" }.to_string(),
        is_dir,
        size: if is_dir { 0 } else { metadata.len() },
        modified: metadata.modified().ok().map(format_system_time),
    }
}

fn relative_path(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .components()
        .map(|component| component.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

fn format_system_time(time: SystemTime) -> String {
    let datetime: DateTime<Local> = DateTime::from(time);
    datetime.format("%Y-%m-%d %H:%M:%S").to_string()
}

#[cfg(target_family = "unix")]
fn is_hidden(_metadata: &fs::Metadata, file_name: &str) -> bool {
    file_name.starts_with('.')
}

#[cfg(target_os = "windows")]
fn is_hidden(metadata: &fs::Metadata, file_name: &str) -> bool {
    use std::os::windows::fs::MetadataExt;

    const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;
    if file_name.starts_with('.') {
        return true;
    }

    metadata.file_attributes() & FILE_ATTRIBUTE_HIDDEN != 0
}

#[cfg(target_os = "windows")]
fn open_path_native(path: &str) -> Result<(), String> {
    Command::new("explorer")
        .arg(path)
        .spawn()
        .map(|_| ())
        .map_err(|error| diagnostics::failure("openPathFailed", error))
}

#[cfg(target_os = "macos")]
fn open_path_native(path: &str) -> Result<(), String> {
    Command::new("open")
        .arg(path)
        .spawn()
        .map(|_| ())
        .map_err(|error| diagnostics::failure("openPathFailed", error))
}

#[cfg(all(target_family = "unix", not(target_os = "macos")))]
fn open_path_native(path: &str) -> Result<(), String> {
    Command::new("xdg-open")
        .arg(path)
        .spawn()
        .map(|_| ())
        .map_err(|error| diagnostics::failure("openPathFailed", error))
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            diagnostics::init(app.handle())?;
            file_locks::start_cleanup(app.state::<file_locks::FileLockState>().inner().clone());
            Ok(())
        })
        .manage(SearchSessions::default())
        .manage(IntegritySessions::default())
        .manage(DuplicateSessions::default())
        .manage(UpdateChecker::default())
        .manage(updater::InstallState::default())
        .manage(file_locks::FileLockState::default())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .invoke_handler(tauri::generate_handler![
            diagnostics::get_diagnostics,
            diagnostics::record_frontend_log,
            diagnostics::open_log_directory,
            file_locks::inspect_file_locks,
            file_locks::unlock_file,
            updater::install_update,
            resolve_dropped_directory,
            search_files,
            cancel_search,
            verify_file_integrity,
            cancel_integrity_check,
            find_duplicate_files,
            cancel_duplicate_scan,
            move_duplicate_files_to_trash,
            open_path,
            check_for_updates
        ])
        .build(tauri::generate_context!())
        .expect("error while building FileNavigation")
        .run(|_, event| {
            if matches!(event, tauri::RunEvent::Exit) {
                diagnostics::record(Level::Info, "app.exiting", json!({}));
                diagnostics::flush();
            }
        });
}

#[cfg(test)]
mod tests {
    use std::{
        collections::HashMap,
        fs,
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        },
    };

    use super::{
        IntegrityFileResult, IntegrityHasher, NameMatcher, SearchMatchCounts, SearchRequest,
        SearchSessions, UPDATER_MANIFEST_URLS, UpdateChecker, UpdaterManifest, UpdaterPlatform,
        aggregate_integrity_hash, build_update_response, fetch_updater_manifest_once,
        hash_duplicate_file, localized_release_notes, manifest_version, normalize_expected_hash,
        relative_path, release_info_from_manifest, scan_directory, select_dropped_directory,
    };

    #[test]
    fn extracts_requested_release_language() {
        let body = r#"
<!-- lang:en -->
English notes.
<!-- /lang -->

<!-- lang:zh-CN -->
中文日志。
<!-- /lang -->
"#;

        let (notes, language) = localized_release_notes(body, "zh-CN");

        assert_eq!(language, "zh-CN");
        assert_eq!(notes, "中文日志。");
    }

    #[test]
    fn falls_back_to_english_release_language() {
        let body = r#"
<!-- lang:en -->
English notes.
<!-- /lang -->
"#;

        let (notes, language) = localized_release_notes(body, "ja");

        assert_eq!(language, "en");
        assert_eq!(notes, "English notes.");
    }

    #[test]
    fn updater_manifest_builds_localized_cached_release() {
        let notes = r#"
<!-- lang:en -->
English notes.
<!-- /lang -->
<!-- lang:zh-CN -->
中文日志。
<!-- /lang -->
"#;
        let platforms = HashMap::from([
            (
                "windows-x86_64".to_string(),
                UpdaterPlatform {
                    url: "https://example.com/FileNavigation.exe".to_string(),
                    signature: "signature".to_string(),
                },
            ),
            (
                "windows-x86_64-nsis".to_string(),
                UpdaterPlatform {
                    url: "https://example.com/FileNavigation.exe".to_string(),
                    signature: "signature".to_string(),
                },
            ),
        ]);
        let release = release_info_from_manifest(UpdaterManifest {
            version: "999.0.0".to_string(),
            notes: notes.to_string(),
            pub_date: Some("2026-07-18T00:00:00Z".to_string()),
            platforms,
        });
        let response = build_update_response(&release, "zh-CN").expect("valid update response");

        assert!(response.has_update);
        assert_eq!(response.release_notes, "中文日志。");
        assert_eq!(response.assets.len(), 1);
        assert_eq!(response.assets[0].name, "FileNavigation.exe");
        assert_eq!(
            response.assets[0].digest.as_deref(),
            Some("minisign:signature")
        );
    }

    #[test]
    fn compares_mirror_versions_semantically() {
        let manifest = |version: &str| UpdaterManifest {
            version: version.to_string(),
            notes: String::new(),
            pub_date: None,
            platforms: HashMap::new(),
        };

        assert!(manifest_version(&manifest("0.1.10")) > manifest_version(&manifest("0.1.9")));
    }

    #[test]
    fn plain_file_name_search_treats_regex_tokens_literally() {
        let matcher = NameMatcher::new("report.*", false, false).expect("plain matcher");

        assert!(matcher.is_match("REPORT.*.txt"));
        assert!(!matcher.is_match("report-2026.txt"));
    }

    #[test]
    fn regex_file_name_search_respects_case_setting() {
        let insensitive =
            NameMatcher::new(r"^report_\d{4}\.pdf$", false, true).expect("case-insensitive regex");
        let sensitive =
            NameMatcher::new(r"^report_\d{4}\.pdf$", true, true).expect("case-sensitive regex");

        assert!(insensitive.is_match("REPORT_2026.PDF"));
        assert!(!sensitive.is_match("REPORT_2026.PDF"));
    }

    #[test]
    fn invalid_regex_is_rejected_before_scanning() {
        assert_eq!(
            NameMatcher::new("[unfinished", false, true)
                .err()
                .as_deref(),
            Some("invalidRegex")
        );
    }

    #[test]
    fn empty_plain_query_matches_every_file_name() {
        let matcher = NameMatcher::new("", false, false).expect("empty plain matcher");

        assert!(matcher.is_match("report.pdf"));
        assert!(matcher.is_match("nested-folder"));
    }

    #[test]
    fn fast_plain_matching_preserves_ascii_and_unicode_behavior() {
        let ascii = NameMatcher::new("Report", false, false).expect("plain matcher");
        assert!(ascii.is_match("MY_REPORT.TXT"));
        assert!(!ascii.is_match("rep.txt"));
        let unicode = NameMatcher::new("Ä", false, false).expect("unicode matcher");
        assert!(unicode.is_match("über_ä.txt"));
        let sensitive = NameMatcher::new("Report", true, false).expect("sensitive matcher");
        assert!(!sensitive.is_match("REPORT.TXT"));
        assert!(sensitive.is_match("MyReport.txt"));
    }

    #[test]
    fn starting_a_search_cancels_previous_scans() {
        let sessions = SearchSessions::default();
        let previous = Arc::new(AtomicBool::new(false));
        let current = Arc::new(AtomicBool::new(false));
        sessions
            .start("previous".into(), previous.clone())
            .expect("first search");
        sessions
            .start("current".into(), current.clone())
            .expect("second search");
        assert!(previous.load(Ordering::Relaxed));
        assert!(!current.load(Ordering::Relaxed));
    }

    #[test]
    fn search_matches_keep_files_and_directories_separate() {
        let mut matches = SearchMatchCounts::default();

        matches.record(false);
        matches.record(false);
        matches.record(true);

        assert_eq!(matches.files, 2);
        assert_eq!(matches.directories, 1);
    }

    #[test]
    fn empty_query_scan_reports_matching_files_separately_from_directories() {
        let directory = std::env::temp_dir().join(format!(
            "filenavigation-search-count-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("system time")
                .as_nanos()
        ));
        let nested = directory.join("nested");
        fs::create_dir_all(&nested).expect("create test directory");
        fs::write(directory.join("root.txt"), b"root").expect("write root file");
        fs::write(nested.join("child.txt"), b"child").expect("write nested file");

        assert_eq!(
            select_dropped_directory(vec![
                directory.join("root.txt").to_string_lossy().to_string(),
                nested.to_string_lossy().to_string(),
                directory.to_string_lossy().to_string(),
            ])
            .expect("first dropped directory"),
            nested.to_string_lossy()
        );
        assert_eq!(
            select_dropped_directory(Vec::new()).unwrap_err(),
            "invalidDirectory"
        );
        assert_eq!(
            select_dropped_directory(vec![
                directory.join("root.txt").to_string_lossy().to_string()
            ])
            .unwrap_err(),
            "invalidDirectory"
        );

        let response = scan_directory(
            SearchRequest {
                search_id: "count-test".to_string(),
                root: directory.to_string_lossy().to_string(),
                query: String::new(),
                case_sensitive: false,
                use_regex: false,
                include_hidden: true,
            },
            Arc::new(AtomicBool::new(false)),
            |_| {},
        )
        .expect("scan test directory");

        assert_eq!(response.stats.files_scanned, 2);
        assert_eq!(response.stats.files_matched, 2);
        assert_eq!(response.stats.directories_scanned, 2);
        assert_eq!(response.stats.directories_matched, 1);
        assert_eq!(response.results.len(), 3);

        fs::write(directory.join(".hidden.txt"), b"hidden").expect("write hidden file");
        fs::create_dir(directory.join(".hidden-folder")).expect("create hidden folder");
        fs::write(directory.join(".hidden-folder/child.txt"), b"hidden child")
            .expect("write hidden child");
        let filtered = scan_directory(
            SearchRequest {
                search_id: "filtered-count-test".to_string(),
                root: directory.to_string_lossy().to_string(),
                query: r"^child\.txt$".to_string(),
                case_sensitive: false,
                use_regex: true,
                include_hidden: false,
            },
            Arc::new(AtomicBool::new(false)),
            |progress| {
                assert!(progress.files_matched <= progress.files_scanned);
                assert!(progress.directories_matched <= progress.directories_scanned);
            },
        )
        .expect("filtered scan");
        assert_eq!(filtered.stats.files_scanned, 2);
        assert_eq!(filtered.stats.files_matched, 1);
        assert_eq!(filtered.stats.directories_scanned, 2);
        assert_eq!(filtered.results.len(), 1);

        let cancelled = scan_directory(
            SearchRequest {
                search_id: "cancel-test".into(),
                root: directory.to_string_lossy().to_string(),
                query: String::new(),
                case_sensitive: false,
                use_regex: false,
                include_hidden: true,
            },
            Arc::new(AtomicBool::new(true)),
            |_| {},
        )
        .expect("cancelled scan");
        assert!(cancelled.cancelled);
        assert!(cancelled.results.is_empty());

        fs::remove_dir_all(directory).expect("remove test directory");
    }

    #[test]
    fn result_paths_are_relative_to_the_selected_root() {
        let root = std::path::PathBuf::from("search-root");
        let nested = root.join("xx").join("123").join("abc").join("report.pdf");

        assert_eq!(relative_path(&root, &nested), "xx/123/abc/report.pdf");
    }

    #[test]
    fn many_file_scan_progress_and_elapsed_are_monotonic() {
        let directory = std::env::temp_dir().join(format!(
            "fn-many-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&directory).unwrap();
        for index in 0..4096 {
            fs::write(directory.join(format!("file-{index}.txt")), b"fixture").unwrap();
        }
        let mut previous = (0, 0, 0);
        let response = scan_directory(
            SearchRequest {
                search_id: "many-file-monotonic".into(),
                root: directory.to_string_lossy().into(),
                query: String::new(),
                case_sensitive: false,
                use_regex: false,
                include_hidden: true,
            },
            Arc::new(AtomicBool::new(false)),
            |progress| {
                assert!(progress.files_scanned >= previous.0);
                assert!(progress.files_matched >= previous.1);
                assert!(progress.elapsed_ms >= previous.2);
                previous = (
                    progress.files_scanned,
                    progress.files_matched,
                    progress.elapsed_ms,
                );
            },
        )
        .unwrap();
        assert_eq!(response.stats.files_scanned, 4096);
        assert_eq!(response.stats.files_matched, 4096);
        assert!(response.stats.elapsed_ms >= previous.2);
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn directory_links_do_not_create_recursive_scans() {
        let directory = std::env::temp_dir().join(format!(
            "fn-link-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(directory.join("nested")).unwrap();
        fs::write(directory.join("nested/file.txt"), b"fixture").unwrap();
        let link = directory.join("nested/back");
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            let status = std::process::Command::new("powershell.exe")
                .args(["-NoProfile", "-NonInteractive", "-Command", "New-Item -ItemType Junction -Path $env:FN_TEST_LINK -Target $env:FN_TEST_ROOT -ErrorAction Stop | Out-Null"])
                .env("FN_TEST_LINK", &link).env("FN_TEST_ROOT", &directory).creation_flags(0x08000000).status().unwrap();
            assert!(status.success());
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(&directory, &link).unwrap();
        let response = scan_directory(
            SearchRequest {
                search_id: "link-cycle".into(),
                root: directory.to_string_lossy().into(),
                query: String::new(),
                case_sensitive: false,
                use_regex: false,
                include_hidden: true,
            },
            Arc::new(AtomicBool::new(false)),
            |_| {},
        )
        .unwrap();
        assert!(response.stats.files_scanned <= 2);
        assert!(response.stats.directories_scanned <= 3);
        #[cfg(windows)]
        {
            assert_eq!(response.stats.skipped_entries, 1);
            fs::remove_dir(&link).unwrap();
        }
        #[cfg(unix)]
        fs::remove_file(&link).unwrap();
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn sha256_matches_known_test_vector() {
        let mut hasher = IntegrityHasher::new("sha256").expect("supported algorithm");
        hasher.update(b"abc");

        assert_eq!(
            hasher.finalize(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn sha512_matches_known_test_vector() {
        let mut hasher = IntegrityHasher::new("sha512").expect("supported algorithm");
        hasher.update(b"abc");

        assert_eq!(
            hasher.finalize(),
            concat!(
                "ddaf35a193617abacc417349ae204131",
                "12e6fa4e89a97ea20a9eeee64b55d39a",
                "2192992a274fc1a836ba3c23a3feebbd",
                "454d4423643ce80e2a9ac94fa54ca49f"
            )
        );
    }

    #[test]
    fn duplicate_hashing_compares_file_contents() {
        let directory = std::env::temp_dir().join(format!(
            "filenavigation-duplicate-test-{}",
            std::process::id()
        ));
        fs::create_dir_all(&directory).expect("create test directory");
        let first = directory.join("first.bin");
        let second = directory.join("second.bin");
        fs::write(&first, b"same content").expect("write first file");
        fs::write(&second, b"same content").expect("write second file");

        let first_hash = hash_duplicate_file(&first, None, |_| {}).expect("hash first file");
        let second_hash = hash_duplicate_file(&second, None, |_| {}).expect("hash second file");
        assert_eq!(first_hash, second_hash);

        fs::write(&second, b"different content").expect("replace second file");
        let changed_hash = hash_duplicate_file(&second, None, |_| {}).expect("hash changed file");
        assert_ne!(first_hash, changed_hash);

        fs::remove_dir_all(directory).expect("remove test directory");
    }

    #[test]
    fn expected_fingerprint_ignores_whitespace_and_validates_length() {
        let value =
            "BA78 16BF 8F01 CFEA 4141 40DE 5DAE 2223 B003 61A3 9617 7A9C B410 FF61 F200 15AD";

        assert_eq!(
            normalize_expected_hash(Some(value), 64).expect("valid fingerprint"),
            Some("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".to_string())
        );
        assert_eq!(
            normalize_expected_hash(Some("not-a-hash"), 64).expect_err("invalid fingerprint"),
            "invalidExpectedHash"
        );
    }

    #[test]
    fn aggregate_fingerprint_changes_when_relative_paths_change() {
        let file = |relative_path: &str| IntegrityFileResult {
            path: relative_path.to_string(),
            relative_path: relative_path.to_string(),
            hash: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".to_string(),
            size: 3,
        };

        let first =
            aggregate_integrity_hash("sha256", &[file("one.txt"), file("two.txt")]).expect("hash");
        let renamed = aggregate_integrity_hash("sha256", &[file("one.txt"), file("renamed.txt")])
            .expect("hash");

        assert_ne!(first, renamed);
    }

    #[tokio::test]
    #[ignore = "requires network access"]
    async fn live_updater_mirrors_are_reachable() {
        let client = UpdateChecker::default().client;
        let mut reachable = 0;

        for url in UPDATER_MANIFEST_URLS {
            if fetch_updater_manifest_once(&client, url).await.is_ok() {
                reachable += 1;
            }
        }

        assert!(
            reachable >= 2,
            "only {reachable} updater mirror was reachable"
        );
    }
}
