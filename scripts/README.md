# Local Test Environment

On Windows, run `npm run test:local` from the source checkout.

The default test workspace is `H:\DevelopmentTesting\FileNavigation`.
The script copies tracked and untracked source files, including current uncommitted edits,
then installs dependencies and runs frontend tests, the frontend production
build, and Rust tests in that workspace.

Dependencies, npm cache, frontend build output, Rust build output, and test
temporary files are stored in the test workspace. Process environment variables
are restored after the run. The source checkout remains on its original drive.
The test workspace is a generated copy; edit source files in the source checkout.

To use another location:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/test-local.ps1 -TestRoot H:\DevelopmentTesting\FileNavigation
```

Run `node scripts/benchmark-results.mjs` from the source checkout to compare
result processing against `v0.1.15`. Pass another Git reference as the first
argument to change the baseline.

The optional UI check requires Playwright and a local preview server.
Set `PLAYWRIGHT_MODULE_PATH` to an installed Playwright `index.mjs`,
`UI_BROWSER_PATH` to a Chromium browser executable, and `UI_SCREENSHOT_DIR`
to the screenshot destination. Run `node scripts/check-directory-drop-ui.mjs`.
`UI_TEST_URL` defaults to `http://127.0.0.1:5181/`. Native Tauri events and IPC
are simulated for the browser check; Rust tests separately verify path validation.
