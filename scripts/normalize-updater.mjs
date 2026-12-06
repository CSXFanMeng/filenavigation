import fs from "node:fs";
import { pathToFileURL } from "node:url";

export function normalizeUpdater(manifest, release) {
  if (manifest.version?.replace(/^v/, "") !== release.tag_name?.replace(/^v/, "")) {
    throw new Error("Release and updater manifest versions differ");
  }
  if (!manifest.platforms || !Object.keys(manifest.platforms).length) {
    throw new Error("Updater manifest has no platforms");
  }
  const platforms = {};
  for (const [target, platform] of Object.entries(manifest.platforms)) {
    const asset = release.assets.find((asset) => asset.url === platform.url || asset.browser_download_url === platform.url);
    if (!asset || !platform.signature || !asset.browser_download_url?.startsWith("https://github.com/")) {
      throw new Error(`No signed release asset found for ${target}`);
    }
    platforms[target] = { ...platform, url: asset.browser_download_url, fallback_urls: [asset.url] };
  }
  return { ...manifest, platforms };
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const [manifestPath, releasePath] = process.argv.slice(2);
  if (!manifestPath || !releasePath) throw new Error("Usage: node scripts/normalize-updater.mjs MANIFEST RELEASE_METADATA");
  const manifest = JSON.parse(fs.readFileSync(manifestPath, "utf8"));
  const release = JSON.parse(fs.readFileSync(releasePath, "utf8"));
  fs.writeFileSync(manifestPath, `${JSON.stringify(normalizeUpdater(manifest, release), null, 2)}\n`);
}
