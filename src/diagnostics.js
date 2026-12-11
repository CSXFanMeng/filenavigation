import { invoke as nativeInvoke, isTauri } from "@tauri-apps/api/core";

export function errorDetails(error) {
  return { message: String(error?.message ?? error), name: error?.name,
    stack: error?.stack || new Error("Diagnostic call site").stack,
    cause: error?.cause ? String(error.cause) : undefined };
}

export function sanitizeContext(context) {
  const seen = new WeakSet();
  const encoded = JSON.stringify(context, (_, value) => {
    if (typeof value === "bigint") return String(value);
    if (value && typeof value === "object") {
      if (seen.has(value)) return "[Circular]";
      seen.add(value);
    }
    return value;
  }) || "{}";
  const size = new TextEncoder().encode(encoded).length;
  if (size <= 7000) return JSON.parse(encoded);
  return { truncated: true, original_bytes: size, code: String(context?.code || "").slice(0, 80),
    preview: encoded.slice(0, 1000) };
}

export function report(level, event, context = {}) {
  if (!isTauri()) return;
  void nativeInvoke("record_frontend_log", { level, event, context: sanitizeContext(context) }).catch(() => {});
}

export async function invoke(command, args) {
  const started = performance.now();
  const request = args?.request;
  const context = { command, operation_id: request?.search_id || request?.operation_id,
    source: request?.source, root: request?.root, path: request?.path || args?.path,
    selected_count: request?.paths?.length, language: args?.language, version: args?.expectedVersion };
  report("info", "command.started", context);
  try {
    const result = await nativeInvoke(command, args);
    report("info", "command.completed", { ...context, elapsed_ms: performance.now() - started,
      cancelled: result?.cancelled, results: result?.results?.length, stats: result?.stats });
    return result;
  } catch (error) {
    report("error", "command.failed", { ...context, code: `FN-IPC-${command}`,
      elapsed_ms: performance.now() - started, ...errorDetails(error) });
    throw error;
  }
}

export function initializeDiagnostics() {
  const frontendSession = globalThis.crypto?.randomUUID?.() || `${Date.now()}-${Math.random()}`;
  window.addEventListener("error", (event) => report("error", "runtime.error", {
    code: `FN-JS-${event.filename}:${event.lineno}:${event.colno}`,
    ...errorDetails(event.error || event.message), file: event.filename, line: event.lineno, column: event.colno
  }));
  window.addEventListener("unhandledrejection", (event) =>
    report("error", "runtime.unhandled_rejection", errorDetails(event.reason)));
  const original = console.error.bind(console);
  console.error = (...errors) => {
    report("error", "console.error", { errors: errors.map(errorDetails) });
    original(...errors);
  };
  for (const name of ["click", "change"]) {
    document.addEventListener(name, (event) => {
      const target = event.target.closest("button, select, input[type=checkbox], input[type=radio]");
      if (!target || target.closest("#settings-panel-diagnostics")) return;
      report("info", `control.${name}`, { id: target.id || target.dataset.settingsTarget || target.dataset.toolTarget || target.name,
        value: target.type === "checkbox" ? target.checked : target.matches("select, input[type=radio]") ? target.value : undefined });
    });
  }
  window.addEventListener("pagehide", (event) => report("info", "page_hidden", { frontend_session: frontendSession, persisted: event.persisted }));
  window.addEventListener("pageshow", (event) => report("info", "page_shown", { frontend_session: frontendSession, persisted: event.persisted }));
  document.addEventListener("visibilitychange", () => report("info", "visibility_changed", { frontend_session: frontendSession, state: document.visibilityState }));
  report("info", "ready", { frontend_session: frontendSession,
    navigation: performance.getEntriesByType("navigation")[0]?.type,
    language: document.documentElement.lang, theme: document.documentElement.dataset.theme });
}

export function initializeLogViewer(translate) {
  const panel = document.querySelector("#settings-panel-diagnostics");
  const list = document.querySelector("#diagnostic-list");
  const status = document.querySelector("#diagnostic-status");
  const filter = document.querySelector("#diagnostic-level");
  const refresh = document.querySelector("#refresh-logs");
  let busy = false;
  const opened = new Set();
  async function render() {
    if (busy || panel.hidden || document.querySelector("#settings-dialog").hidden) return;
    busy = true;
    refresh.disabled = true;
    try {
      const snapshot = await nativeInvoke("get_diagnostics");
      document.querySelector("#diagnostic-directory").textContent = snapshot.directory;
      status.textContent = snapshot.storage_error
        ? `${translate("logStorageError")} ${snapshot.storage_error}`
        : snapshot.dropped_entries ? `${translate("logDropped")}: ${snapshot.dropped_entries}` : "";
      const entries = snapshot.entries.filter((entry) => filter.value === "all" || entry.level === filter.value).reverse();
      const fragment = document.createDocumentFragment();
      if (!entries.length) {
        const empty = document.createElement("p");
        empty.className = "diagnostic-empty";
        empty.textContent = translate("logEmpty");
        fragment.append(empty);
      }
      for (const entry of entries) {
        const row = document.createElement("details");
        row.className = `diagnostic-entry diagnostic-${entry.level}`;
        row.open = opened.has(entry.id);
        row.addEventListener("toggle", () => row.open ? opened.add(entry.id) : opened.delete(entry.id));
        const summary = document.createElement("summary");
        const badge = document.createElement("span");
        badge.className = "diagnostic-level";
        badge.textContent = translate(`log${entry.level[0].toUpperCase()}${entry.level.slice(1)}`);
        const time = document.createElement("time");
        time.dateTime = entry.timestamp;
        time.textContent = new Date(entry.timestamp).toLocaleTimeString(document.documentElement.lang);
        const event = document.createElement("code");
        event.textContent = entry.event;
        summary.append(badge, time, event);
        const detail = document.createElement("pre");
        detail.textContent = JSON.stringify(entry, null, 2);
        row.append(summary, detail);
        fragment.append(row);
      }
      list.replaceChildren(fragment);
    } catch (error) { status.textContent = `${translate("diagnosticsUnavailable")} ${String(error)}`; }
    finally { busy = false; refresh.disabled = false; }
  }
  refresh.addEventListener("click", render);
  filter.addEventListener("change", render);
  document.querySelector("#open-log-directory").addEventListener("click", () =>
    invoke("open_log_directory").catch((error) => { status.textContent = `${translate("openFailed")} ${String(error)}`; }));
  const timer = setInterval(render, 2000);
  window.addEventListener("pagehide", () => clearInterval(timer), { once: true });
  return render;
}
