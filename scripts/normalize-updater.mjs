import fs from "node:fs";
import { pathToFileURL } from "node:url";

function publicAssetUrl(asset, tag) {
  const url = new URL(asset.browser_download_url);
  const marker = "/releases/download/";
  const index = url.pathname.indexOf(marker);
  if (url.origin !== "https://github.com" || index < 0) throw new Error("Unexpected release download host/path");
  const name = asset.name || decodeURIComponent(url.pathname.split("/").at(-1));
  url.pathname = `${url.pathname.slice(0, index)}${marker}${encodeURIComponent(tag)}/${encodeURIComponent(name)}`;
  url.search = "";
  url.hash = "";
  return url.href;
}

export function normalizeUpdater(manifest, release, requiredTargets = []) {
  if (manifest.version?.replace(/^v/, "") !== release.tag_name?.replace(/^v/, "")) {
    throw new Error("Release and updater manifest versions differ");
  }
  if (!manifest.platforms || !Object.keys(manifest.platforms).length) {
    throw new Error("Updater manifest has no platforms");
  }
  for (const target of requiredTargets) {
    if (!manifest.platforms[target]) throw new Error(`Missing required updater target: ${target}`);
  }
  const platforms = {};
  for (const [target, platform] of Object.entries(manifest.platforms)) {
    const asset = release.assets.find((asset) => asset.url === platform.url || asset.browser_download_url === platform.url || publicAssetUrl(asset, release.tag_name) === platform.url);
    if (!asset || !platform.signature || !asset.browser_download_url?.startsWith("https://github.com/")) {
      throw new Error(`No signed release asset found for ${target}`);
    }
    platforms[target] = { ...platform, url: publicAssetUrl(asset, release.tag_name), fallback_urls: [asset.url] };
  }
  return { ...manifest, platforms };
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const [manifestPath, releasePath] = process.argv.slice(2);
  if (!manifestPath || !releasePath) throw new Error("Usage: node scripts/normalize-updater.mjs MANIFEST RELEASE_METADATA");
  const manifest = JSON.parse(fs.readFileSync(manifestPath, "utf8"));
  const release = JSON.parse(fs.readFileSync(releasePath, "utf8"));
  const requiredTargets = ["windows-x86_64", "windows-x86_64-nsis", "windows-x86_64-msi",
    "darwin-aarch64", "darwin-aarch64-app", "darwin-x86_64", "darwin-x86_64-app",
    "linux-x86_64", "linux-x86_64-appimage", "linux-x86_64-deb", "linux-x86_64-rpm"];
  fs.writeFileSync(manifestPath, `${JSON.stringify(normalizeUpdater(manifest, release, requiredTargets), null, 2)}\n`);
}
