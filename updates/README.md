# Update Delivery

Release manifests use the public GitHub Release download URL as the primary
package URL and retain the matching asset API URL in `fallback_urls`. Both
addresses must refer to the same release asset. Signatures are preserved.

The publish job runs `scripts/normalize-updater.mjs` before exposing a release,
then mirrors the same manifest to `updates/latest.json`. The normalizer refuses
version mismatches and assets that cannot be matched to release metadata.

Both the manifest client and the Tauri download transport enable OS proxy
discovery. This includes Windows system proxy settings; environment-only proxy
discovery is not sufficient for users who configure their proxy through Windows.

The desktop backend checks GitHub Raw, jsDelivr, and the latest Release manifest.
Before installation it requires the exact version displayed in the update UI;
a stale manifest does not stop it from trying another endpoint. jsDelivr mirrors
metadata only; installer packages remain on GitHub.

Installer downloads try the public URL, then the declared API fallback. Each
attempt resets progress, has a 15-minute overall limit, and is abandoned after
15 seconds without data. Tauri verifies the package against the embedded update
public key before installation. Failed downloads are never installed, and an
installation error does not trigger a second installation attempt.

GitHub Release and its asset API are two access paths to the same provider,
not independent hosting. This handles some path-specific failures but cannot
guarantee access when GitHub is unavailable on a user's network. No GitHub token
or third-party proxy credentials are embedded in the application.

To normalize a manifest locally, obtain the matching Release API JSON and run:

```sh
node scripts/normalize-updater.mjs latest.json release-metadata.json
```

Upload the normalized manifest to that release and synchronize the repository
mirror together. Do not change installer bytes or their signatures in this step.
