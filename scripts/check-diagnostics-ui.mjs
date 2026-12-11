import assert from "node:assert/strict";
import { mkdir } from "node:fs/promises";
import { pathToFileURL } from "node:url";

const { chromium } = await import(process.env.PLAYWRIGHT_MODULE_PATH
  ? pathToFileURL(process.env.PLAYWRIGHT_MODULE_PATH).href : "playwright");
const output = process.env.UI_SCREENSHOT_DIR || ".tmp/diagnostics-ui";
await mkdir(output, { recursive: true });
const browser = await chromium.launch({ executablePath: process.env.UI_BROWSER_PATH, headless: true });
try {
  for (const [theme, language, width, height] of [["light", "zh-CN", 1180, 760], ["dark", "zh-CN", 1180, 760],
    ["dark", "de", 860, 640], ["light", "ar", 390, 844]]) {
    const page = await browser.newPage({ viewport: { width, height } });
    const errors = [];
    page.on("pageerror", (error) => errors.push(error.message));
    await page.addInitScript(({ theme, language }) => {
      localStorage.setItem("filenavigation.theme", theme);
      localStorage.setItem("filenavigation.language", language);
      window.isTauri = true;
      const callbacks = new Map();
      const listeners = new Map();
      let nextId = 0;
      window.testSearches = [];
      window.testLogs = [];
      window.testUnlocks = [];
      window.pendingSearches = new Map();
      window.__TAURI_INTERNALS__ = {
        metadata: { currentWindow: { label: "main" }, currentWebview: { label: "main" } },
        transformCallback: (callback) => { callbacks.set(++nextId, callback); return nextId; },
        invoke: async (command, args) => {
          if (command === "plugin:event|listen") { listeners.set(args.event, args.handler); return ++nextId; }
          if (command === "record_frontend_log") { window.testLogs.push(args); return; }
          if (command === "search_files") {
            window.testSearches.push(args.request);
            return new Promise((resolve, reject) => window.pendingSearches.set(args.request.search_id, { resolve, reject }));
          }
          if (command === "get_diagnostics") return { directory: "H:/test/logs", dropped_entries: 0, storage_error: null,
            entries: Array.from({ length: 70 }, (_, index) => ({ id: String(index),
              timestamp: new Date().toISOString(), level: index % 2 ? "warn" : "error",
              event: "search.test_failure", source: "src/lib.rs:123:4", code: `FN-test-${index}`,
              context: { search_id: "test", os_error: 5 }, backtrace: "test_symbol\nat src/lib.rs:123:4" })) };
          if (command === "inspect_file_locks") return { path: args.path, token: "inspection-token",
            warnings: ["fileLockDataLossWarning"], outcomes: [], inspection_complete: true,
            processes: [{ pid: 12345, name: "Disposable holder", executable: "H:/very long path/holder.exe",
              command_line: "holder.exe --file <not-html>", user: "test-user", parent_pid: 100,
              started_at: "2026-12-11T00:00:00Z", can_unlock: true, warnings: [], details: { session_id: 1, creation_identity: "123456" } },
            { pid: 4, name: "System", can_unlock: false, blocked_reason: "fileLockUnsafeProcess", warnings: [], details: {} }] };
          if (command === "unlock_file") {
            window.testUnlocks.push(args);
            return { path: "H:/locked.txt", token: null, processes: [], warnings: [], outcomes: [{ pid: 12345, status: "requested", error: null }] };
          }
        }
      };
      window.emitTestEvent = (name, payload) => callbacks.get(listeners.get(name))({ event: name, id: 0, payload });
      window.listenerReady = () => listeners.has("search-progress") && listeners.has("tauri://drag-drop");
    }, { theme, language });
    await page.goto(process.env.UI_TEST_URL || "http://127.0.0.1:5182/");
    await page.waitForFunction(() => window.listenerReady?.());
    await page.locator("#root-path").fill("H:/many");
    await page.waitForFunction(() => window.testSearches.length === 1);
    await page.evaluate(() => {
      const id = window.testSearches[0].search_id;
      window.emitTestEvent("search-progress", { search_id: id, files_scanned: 7500000,
        directories_scanned: 100000, files_matched: 7500000, directories_matched: 99999,
        skipped_entries: 8, elapsed_ms: 1800000, current_path: "H:/many/deep" });
      document.querySelector("#root-path").dispatchEvent(new Event("input", { bubbles: true }));
    });
    await page.waitForTimeout(400);
    assert.equal(await page.evaluate(() => window.testSearches.length), 1, "Same rules must not restart an active search");
    const before = await page.locator("#stat-ms").textContent();
    await page.evaluate(() => window.emitTestEvent("search-progress", { search_id: window.testSearches[0].search_id,
      files_scanned: 10, directories_scanned: 1, files_matched: 10, directories_matched: 0,
      skipped_entries: 0, elapsed_ms: 1, current_path: "H:/many" }));
    assert.equal(await page.locator("#stat-ms").textContent(), before);
    await page.evaluate(() => window.pendingSearches.get(window.testSearches[0].search_id).reject("searchTaskFailed"));
    await page.waitForSelector("#search:enabled");
    assert.equal(await page.locator("#stat-ms").textContent(), before, "Failure must retain elapsed time");

    await page.locator("#tool-locks").click();
    await page.evaluate(() => window.emitTestEvent("tauri://drag-drop", { paths: ["H:/locked.txt"], position: { x: 200, y: 200 } }));
    await page.waitForSelector(".lock-process");
    assert.equal(await page.locator(".lock-process").count(), 2);
    assert.ok((await page.locator(".lock-process").first().textContent()).includes("<not-html>"));
    assert.equal(await page.evaluate(() => window.testUnlocks.length), 0);
    await page.locator("#unlock-file").click();
    await page.waitForSelector("#unlock-confirm-dialog:not([hidden])");
    assert.equal(await page.evaluate(() => window.testUnlocks.length), 0, "Confirmation must precede termination");
    await page.keyboard.press("Escape");
    assert.equal(await page.evaluate(() => window.testUnlocks.length), 0, "Cancel must not terminate");
    await page.locator("#unlock-file").click();
    await page.locator("#confirm-unlock").click();
    await page.waitForFunction(() => window.testUnlocks.length === 1);
    assert.deepEqual(await page.evaluate(() => window.testUnlocks), [{ token: "inspection-token" }]);
    await page.waitForSelector("#unlock-file:disabled");
    await page.screenshot({ path: `${output}/${theme}-${language}-${width}-locks.png` });

    await page.locator("#open-settings").click();
    await page.locator("#settings-tab-diagnostics").click();
    await page.waitForSelector(".diagnostic-entry");
    await page.locator("#diagnostic-level").selectOption("error");
    await page.waitForFunction(() => document.querySelectorAll(".diagnostic-entry").length === 35);
    await page.locator(".diagnostic-entry summary").first().click();
    assert.ok((await page.locator(".diagnostic-entry pre").first().textContent()).includes("src/lib.rs:123:4"));
    const scroll = await page.locator("#diagnostic-list").evaluate((node) => ({
      scrolls: node.scrollHeight > node.clientHeight, overflow: getComputedStyle(node).overflowY }));
    assert.equal(scroll.scrolls, true);
    assert.equal(scroll.overflow, "auto");
    assert.equal(await page.evaluate(() => document.documentElement.scrollWidth > innerWidth), false);
    assert.equal(await page.evaluate(() => document.documentElement.scrollHeight > innerHeight), false);
    await page.screenshot({ path: `${output}/${theme}-${language}-${width}-logs.png` });
    assert.deepEqual(errors, []);
    assert.ok(await page.evaluate(() => window.testLogs.some((entry) => entry.event === "search.stale_progress")));
    console.log(`PASS ${theme} ${language} ${width}x${height}: monotonic timing, diagnostics, confirmed file unlock`);
    await page.close();
  }
} finally { await browser.close(); }
