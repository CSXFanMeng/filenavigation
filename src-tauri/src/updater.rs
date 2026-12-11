use super::diagnostics::{self, Level, Operation};
use serde::Serialize;
use serde_json::json;
use std::{
    future::Future,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
use tauri::{AppHandle, State, ipc::Channel};
use tauri_plugin_updater::UpdaterExt;

#[derive(Default)]
pub struct InstallState(AtomicBool);

struct InstallGuard<'a>(&'a AtomicBool);
impl Drop for InstallGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

#[derive(Clone, Serialize)]
#[serde(tag = "event", content = "data")]
pub enum DownloadEvent {
    Started {
        #[serde(rename = "contentLength")]
        content_length: Option<u64>,
    },
    Progress {
        #[serde(rename = "chunkLength")]
        chunk_length: usize,
    },
    Finished,
}

fn candidates(url: &str, signature: &str, raw: &serde_json::Value) -> Vec<String> {
    let mut urls = vec![url.to_string()];
    if let Some(platforms) = raw.get("platforms").and_then(|value| value.as_object()) {
        for platform in platforms.values() {
            if platform.get("url").and_then(|value| value.as_str()) != Some(url)
                || platform.get("signature").and_then(|value| value.as_str()) != Some(signature)
            {
                continue;
            }
            if let Some(fallbacks) = platform
                .get("fallback_urls")
                .and_then(|value| value.as_array())
            {
                for fallback in fallbacks.iter().filter_map(|value| value.as_str()) {
                    if fallback.starts_with("https://") && !urls.iter().any(|url| url == fallback) {
                        urls.push(fallback.to_string());
                    }
                }
            }
        }
    }
    urls
}

async fn watch_download<F>(
    download: F,
    bytes: Arc<AtomicU64>,
    idle: Duration,
) -> Result<Vec<u8>, String>
where
    F: Future<Output = Result<Vec<u8>, String>>,
{
    tokio::pin!(download);
    let mut tick = tokio::time::interval(Duration::from_millis(250));
    let mut last_progress = Instant::now();
    let mut previous = 0;
    loop {
        tokio::select! {
            result = &mut download => return result,
            _ = tick.tick() => {
                let current = bytes.load(Ordering::Relaxed);
                if current != previous {
                    previous = current;
                    last_progress = Instant::now();
                } else if last_progress.elapsed() >= idle {
                    diagnostics::record(Level::Error, "update.download_stalled", json!({"idle_seconds":idle.as_secs()}));
                    return Err("Download stalled: no data received".to_string());
                }
            }
        }
    }
}

async fn first_download<T, F, D>(urls: Vec<String>, mut download: F) -> Result<T, String>
where
    F: FnMut(String) -> D,
    D: Future<Output = Result<T, String>>,
{
    let mut errors = Vec::new();
    for url in urls {
        diagnostics::record(Level::Info, "update.download_attempt", json!({"url":url}));
        match download(url.clone()).await {
            Ok(result) => return Ok(result),
            Err(error) => {
                diagnostics::record(
                    Level::Warn,
                    "update.download_fallback",
                    json!({"url":url,"error":error}),
                );
                errors.push(format!("{url}: {error}"));
            }
        }
    }
    Err(errors.join("; "))
}

#[tauri::command]
pub async fn install_update(
    app: AppHandle,
    state: State<'_, InstallState>,
    expected_version: String,
    on_event: Channel<DownloadEvent>,
) -> Result<(), String> {
    let mut operation = Operation::start(
        "update.install",
        json!({"expected_version":expected_version}),
    );
    let result = install_update_inner(app, state, expected_version, on_event).await;
    operation.finish(&result);
    diagnostics::flush();
    result
}

async fn install_update_inner(
    app: AppHandle,
    state: State<'_, InstallState>,
    expected_version: String,
    on_event: Channel<DownloadEvent>,
) -> Result<(), String> {
    state
        .0
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Relaxed)
        .map_err(|error| diagnostics::failure("updaterUnavailable", error))?;
    let _guard = InstallGuard(&state.0);
    let mut selected = None;
    let mut check_errors = Vec::new();
    for endpoint in super::UPDATER_MANIFEST_URLS {
        let updater = app
            .updater_builder()
            .endpoints(vec![endpoint.parse().map_err(|error| format!("{error}"))?])
            .map_err(|error| error.to_string())?
            .header("Cache-Control", "no-cache")
            .map_err(|error| error.to_string())?
            .timeout(Duration::from_secs(12))
            .build()
            .map_err(|error| error.to_string())?;
        match updater.check().await {
            Ok(Some(update)) if update.version == expected_version.trim_start_matches('v') => {
                let has_fallback = candidates(
                    update.download_url.as_str(),
                    &update.signature,
                    &update.raw_json,
                )
                .len()
                    > 1;
                selected = Some(update);
                if has_fallback {
                    break;
                }
            }
            Ok(_) => continue,
            Err(error) => {
                diagnostics::record(
                    Level::Warn,
                    "update.manifest_fallback",
                    json!({"endpoint":endpoint,"error":format!("{error:?}")}),
                );
                check_errors.push(format!("{endpoint}: {error}"));
            }
        }
    }
    let update = selected.ok_or_else(|| {
        if check_errors.is_empty() {
            "updaterUnavailable".to_string()
        } else {
            check_errors.join("; ")
        }
    })?;

    let urls = candidates(
        update.download_url.as_str(),
        &update.signature,
        &update.raw_json,
    );
    let (candidate, bytes) = first_download(urls, |url| {
        // Each candidate is verified by Tauri against the same embedded public key.
        let mut candidate = update.clone();
        let on_event = on_event.clone();
        async move {
            candidate.download_url = url.parse().map_err(|error| format!("{error}"))?;
            candidate.timeout = Some(Duration::from_secs(15 * 60));
            let downloaded = Arc::new(AtomicU64::new(0));
            let chunk_bytes = downloaded.clone();
            let progress = on_event.clone();
            let mut started = false;
            let _ = on_event.send(DownloadEvent::Started {
                content_length: None,
            });
            let download = candidate.download(
                move |chunk, total| {
                    if !started {
                        let _ = progress.send(DownloadEvent::Started {
                            content_length: total,
                        });
                        started = true;
                    }
                    chunk_bytes.fetch_add(chunk as u64, Ordering::Relaxed);
                    let _ = progress.send(DownloadEvent::Progress {
                        chunk_length: chunk,
                    });
                },
                || {},
            );
            let bytes = watch_download(
                async { download.await.map_err(|error| error.to_string()) },
                downloaded,
                Duration::from_secs(15),
            )
            .await?;
            Ok((candidate, bytes))
        }
    })
    .await?;
    let _ = on_event.send(DownloadEvent::Finished);
    diagnostics::record(
        Level::Info,
        "update.signature_verified_installing",
        json!({"version":candidate.version,"bytes":bytes.len()}),
    );
    diagnostics::flush();
    candidate.install(bytes).map_err(|error| {
        diagnostics::record(
            Level::Error,
            "update.native_install_failed",
            json!({"error":format!("{error:?}")}),
        );
        error.to_string()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_uses_fallbacks_for_the_selected_signed_package() {
        let raw = serde_json::json!({"platforms": {
            "windows-x86_64": {"url":"https://example.com/app.exe","signature":"signed", "fallback_urls":["https://backup.example.com/app.exe","http://insecure/app.exe","https://example.com/app.exe"]},
            "darwin-aarch64": {"url":"https://example.com/mac.tar.gz","signature":"other", "fallback_urls":["https://backup.example.com/mac.tar.gz"]}
        }});
        assert_eq!(
            candidates("https://example.com/app.exe", "signed", &raw),
            vec![
                "https://example.com/app.exe",
                "https://backup.example.com/app.exe"
            ]
        );
    }

    #[tokio::test]
    async fn abandons_a_download_that_stops_responding() {
        let result = watch_download(
            std::future::pending(),
            Arc::new(AtomicU64::new(0)),
            Duration::from_millis(10),
        )
        .await;
        assert!(result.unwrap_err().contains("stalled"));
    }

    #[tokio::test]
    async fn forbidden_download_falls_back_without_retrying_a_success() {
        let mut attempts = Vec::new();
        let result = first_download(
            vec!["blocked".into(), "working".into(), "unused".into()],
            |url| {
                attempts.push(url.clone());
                async move {
                    if url == "blocked" {
                        Err("403 Forbidden".to_string())
                    } else {
                        Ok(vec![1, 2, 3])
                    }
                }
            },
        )
        .await
        .expect("fallback download");
        assert_eq!(result, vec![1, 2, 3]);
        assert_eq!(attempts, vec!["blocked", "working"]);
    }

    #[tokio::test]
    #[ignore = "downloads the current Windows installer without installing it"]
    async fn live_updater_transport_downloads_installer() {
        // Updater::check installs this provider before constructing its client.
        let _ = rustls::crypto::ring::default_provider().install_default();
        let client = reqwest_updater_transport::Client::builder()
            .user_agent("tauri-updater")
            .connect_timeout(Duration::from_secs(8))
            .timeout(Duration::from_secs(60))
            .build()
            .expect("updater transport");
        let manifest = client
            .get(super::super::UPDATER_MANIFEST_URLS[0])
            .send()
            .await
            .expect("fetch manifest")
            .error_for_status()
            .expect("manifest status")
            .json::<super::super::UpdaterManifest>()
            .await
            .expect("valid manifest");
        let platform = manifest
            .platforms
            .get("windows-x86_64")
            .expect("Windows target");
        assert!(!platform.signature.is_empty());
        let response = client
            .get(&platform.url)
            .header("Accept", "application/octet-stream")
            .send()
            .await
            .expect("download installer")
            .error_for_status()
            .expect("installer status");
        assert!(response.content_length().unwrap_or(0) < 256 * 1024 * 1024);
        let bytes = response.bytes().await.expect("installer bytes");
        assert!(
            bytes.starts_with(b"MZ"),
            "expected a Windows executable, not a JSON/HTML response"
        );
    }
}
