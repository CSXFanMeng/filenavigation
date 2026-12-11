import test from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { translations } from "../src/i18n/index.js";

test("every locale provides diagnostics and native occupancy messages", async () => {
  const sources = await Promise.all(["../src-tauri/src/file_locks.rs", "../src/file-locks.js"].map((path) => readFile(new URL(path, import.meta.url), "utf8")));
  const keys = new Set(sources.join("\n").match(/fileLock[A-Z][A-Za-z]+/g));
  for (const key of ["diagnosticsTitle", "logInfo", "logWarn", "logError", "logAll", "logEmpty", "logStorageError", "logDropped",
    "refreshLogs", "openLogDirectory", "diagnosticsUnavailable", "toolLocks", "lockFile", "lockFilePlaceholder", "inspectLocks",
    "locksReady", "locksInspecting", "locksFound", "locksNone", "locksFailed", "unlockFile", "unlockConfirmTitle", "unlockWarning",
    "confirmUnlock", "locksUnlocking", "lockUnknown", "lockExecutable", "lockCommandLine", "lockUser", "lockParentPid", "lockStartedAt",
    "lockService", "lockSession", "lockApplicationType", "lockIdentity", "lockEndRequested", "lockRestartable", "lockYes", "lockNo"]) keys.add(key);
  assert.equal(Object.keys(translations).length, 20);
  for (const [locale, messages] of Object.entries(translations)) {
    for (const key of keys) assert.ok(typeof messages[key] === "string" && messages[key].length, `${locale}: ${key}`);
  }
});
