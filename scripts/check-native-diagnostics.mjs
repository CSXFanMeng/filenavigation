import assert from "node:assert/strict";
import { mkdir, writeFile, readFile, readdir, symlink, lstat } from "node:fs/promises";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

const output = "H:/DevelopmentTesting/FileNavigation/.tmp/native-diagnostics";
const root = join(output, `run-${Date.now()}-${process.pid}`);
const expectedPid = process.env.NATIVE_APP_PID;
assert.ok(/^\d+$/.test(expectedPid || ""), "Explicit NATIVE_APP_PID is required");
await mkdir(root, { recursive: true });
await writeFile(join(root, "alpha.txt"), "native diagnostic fixture");
await writeFile(join(root, "beta.txt"), "native diagnostic fixture");
await writeFile(join(root, ".hidden.txt"), "excluded diagnostic fixture");
await mkdir(join(root, ".hidden-folder"));
try { await lstat(join(root, "back")); }
catch (error) { if (error.code !== "ENOENT") throw error; await symlink(root, join(root, "back"), "junction"); }
const { chromium } = await import(pathToFileURL(process.env.PLAYWRIGHT_MODULE_PATH).href);
const browser = await chromium.connectOverCDP(process.env.NATIVE_CDP_URL || "http://127.0.0.1:9226");
try {
  const page = browser.contexts()[0].pages().find((page) => !page.url().startsWith("devtools:"));
  assert.ok(page, "Native WebView page must be present");
  await page.waitForSelector("#root-path");
  const snapshot = () => page.evaluate(() => window.__TAURI_INTERNALS__.invoke("get_diagnostics"));
  async function waitForEntry(event, predicate = () => true) {
    const deadline = Date.now() + 15000;
    while (Date.now() < deadline) {
      const current = await snapshot();
      if (current.entries.some((entry) => entry.event === event && predicate(entry))) return current;
      await new Promise((resolve) => setTimeout(resolve, 100));
    }
    throw new Error(`Native event not received: ${event}`);
  }
  assert.ok((await snapshot()).entries.some((entry) => entry.event === "app.started" && entry.id.startsWith(`${expectedPid}-`)),
    "CDP must belong to the explicitly selected test app process");
  await page.locator("#root-path").fill(root);
  await page.waitForFunction(() => !document.querySelector("#search").disabled && document.querySelectorAll(".result-row").length >= 3);
  const scanned = await snapshot();
  const summary = scanned.entries.findLast((entry) => entry.event === "search.summary");
  const scan = summary.context;
  assert.equal(scan.status, "completed");
  assert.equal(scan.files_scanned, 2);
  assert.equal(scan.directories_scanned, 2);
  assert.equal(scan.directories_opened, 1);
  assert.equal(scan.matched_files, 2);
  assert.equal(scan.matched_directories, 1);
  assert.equal(scan.skipped_entries, 1);
  assert.equal(scan.skipped, 3);
  assert.deepEqual(scan.skipped_by_reason, { directory_link_not_followed: 1, hidden_excluded: 2 });
  assert.deepEqual(Object.keys(scan.phase_elapsed_us).sort(), [
    "build_results", "emit_progress", "filter_and_traverse", "match_names", "open_directory",
    "prepare_entries", "prepare_matcher", "read_entries", "read_metadata", "record_diagnostics",
    "scan_overhead", "validate_root"
  ]);
  const phaseTotal = Object.values(scan.phase_elapsed_us).reduce((total, value) => total + value, 0);
  assert.ok(phaseTotal > 0 && phaseTotal <= scan.elapsed_us);
  assert.ok(scan.elapsed_us - phaseTotal <= Object.keys(scan.phase_elapsed_us).length);
  assert.ok(scanned.entries.some((entry) => entry.event === "search.directory_link_not_followed" && entry.level === "warn"));
  await page.locator("#use-regex").check();
  await page.locator("#query").fill("(");
  const failed = await waitForEntry("invalidRegex");
  const error = failed.entries.findLast((entry) => entry.event === "invalidRegex");
  assert.equal(error.level, "error");
  assert.ok(error.source.includes("lib.rs:"));
  assert.ok(error.code.startsWith("FN-"));
  assert.ok(error.backtrace.length > 0);
  assert.ok(error.context.error_debug.length > 0);
  const failedScan = await waitForEntry("search.summary", (entry) => entry.context.status === "failed");
  const failure = failedScan.entries.findLast((entry) => entry.event === "search.summary" && entry.context.status === "failed");
  assert.equal(failure.context.error, "invalidRegex");
  assert.equal(failure.context.files_scanned, 0);
  assert.equal(failure.context.phase_elapsed_us.read_entries, 0);
  assert.deepEqual(failure.context.skipped_by_reason, {});
  await page.locator("#tool-locks").click();
  await page.locator("#lock-path").fill(join(root, "alpha.txt"));
  await page.locator("#inspect-locks").click();
  await waitForEntry("file_locks.inspect.completed");
  await page.locator("#open-settings").click();
  await page.locator("#settings-tab-diagnostics").click();
  await page.waitForSelector(".diagnostic-entry");
  const final = await snapshot();
  assert.equal(final.storage_error, null);
  assert.equal(final.dropped_entries, 0);
  assert.equal(new Set(final.entries.map((entry) => entry.id)).size, final.entries.length);
  const start = Date.now();
  let persisted = [];
  while (Date.now() - start < 10000) {
    const files = (await readdir(final.directory)).filter((name) => name.endsWith(".jsonl"));
    const contents = await Promise.all(files.map((name) => readFile(join(final.directory, name), "utf8")));
    persisted = contents.flatMap((content) => content.split("\n").filter(Boolean).flatMap((line) => {
      try { return [JSON.parse(line)]; } catch { return []; }
    }));
    if (persisted.some((entry) => entry.id === error.id)) break;
    await new Promise((resolve) => setTimeout(resolve, 100));
  }
  assert.ok(persisted.some((entry) => entry.id === error.id), "Error must reach JSONL on disk");
  assert.deepEqual(persisted.find((entry) => entry.id === summary.id)?.context, scan);
  assert.ok(persisted.some((entry) => entry.event === "search.directory_link_not_followed"));
  await page.screenshot({ path: join(output, "native-log-viewer.png") });
  console.log(`PASS native app: ${final.entries.length} recent entries, all levels, exact error source/backtrace, JSONL persistence, file inspection, settings viewer`);
} finally { await browser.close(); }
