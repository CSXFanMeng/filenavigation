import assert from "node:assert/strict";
import test from "node:test";
import { normalizeUpdater } from "../scripts/normalize-updater.mjs";

const asset = { url: "https://api.github.com/repos/owner/app/releases/assets/42", browser_download_url: "https://github.com/owner/app/releases/download/v1.0.0/app.exe" };
const release = { tag_name: "v1.0.0", assets: [asset] };
const manifest = { version: "1.0.0", notes: "notes", platforms: { "windows-x86_64": { url: asset.url, signature: "original-signature" } } };

test("publication prefers the public download URL and preserves the signature", () => {
  const result = normalizeUpdater(manifest, release);
  assert.equal(result.platforms["windows-x86_64"].url, asset.browser_download_url);
  assert.equal(result.platforms["windows-x86_64"].signature, "original-signature");
  assert.deepEqual(result.platforms["windows-x86_64"].fallback_urls, [asset.url]);
  assert.deepEqual(normalizeUpdater(result, release), result);
  assert.equal(manifest.platforms["windows-x86_64"].url, asset.url);
});

test("publication rejects mismatched releases or unknown assets", () => {
  assert.throws(() => normalizeUpdater(manifest, { ...release, tag_name: "v2.0.0" }));
  assert.throws(() => normalizeUpdater(manifest, { ...release, assets: [] }));
});

test("publication refuses an incomplete platform matrix", () => {
  assert.throws(() => normalizeUpdater(manifest, release, ["windows-x86_64", "darwin-aarch64"]), /Missing required updater target/);
  assert.doesNotThrow(() => normalizeUpdater(manifest, release, ["windows-x86_64"]));
});

test("draft asset URLs are pinned to the final release tag", () => {
  const draft = { ...release, assets: [{ ...asset,
    browser_download_url: asset.browser_download_url.replace("/v1.0.0/", "/untagged-draft/") }] };
  const result = normalizeUpdater(manifest, draft);
  assert.equal(result.platforms["windows-x86_64"].url, asset.browser_download_url);
  assert.deepEqual(normalizeUpdater(result, draft), result);
});
