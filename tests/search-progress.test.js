import assert from "node:assert/strict";
import test from "node:test";
import { mergeSearchProgress, searchFingerprint } from "../src/search-progress.js";

test("large counters and delayed elapsed values never rewind a search", () => {
  const previous = { files: 4500000, dirs: 120000, filesMatched: 4500000,
    dirsMatched: 119999, skipped: 4, elapsedMs: 3600000 };
  const progress = { files_scanned: 4500001, directories_scanned: 120000,
    files_matched: 4500001, directories_matched: 119999, skipped_entries: 4, elapsed_ms: 3599000 };
  assert.equal(mergeSearchProgress(previous, progress).elapsedMs, 3600000);
  assert.equal(mergeSearchProgress(previous, { ...progress, files_scanned: 1 }), null);
  assert.equal(mergeSearchProgress(previous, { ...progress, elapsed_ms: NaN }), null);
});

test("only actual rule changes alter a search fingerprint", () => {
  const request = { root: "D:/many", query: "", case_sensitive: false, use_regex: false, include_hidden: true };
  assert.equal(searchFingerprint(request), searchFingerprint({ ...request, search_id: "new" }));
  for (const key of Object.keys(request)) {
    assert.notEqual(searchFingerprint(request), searchFingerprint({ ...request, [key]: !request[key] }));
  }
});
