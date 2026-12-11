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

Run `node scripts/check-diagnostics-ui.mjs` with the same Playwright environment
variables to check diagnostic filtering, independent scrolling, large progress
counters, duplicate-search suppression, and the file-lock confirmation flow in
light/dark themes and desktop/mobile layouts. Its default `UI_TEST_URL` is
`http://127.0.0.1:5182/`. Process inspection and termination are mocked in this
browser test; it never terminates real processes. Native tests cover inspection
tokens and identity validation separately.

`node scripts/check-lock-platforms.mjs` generates an isolated native-module
type-check harness on H and checks Linux/macOS x86-64 and ARM64 targets offline.
The corresponding Rust targets and cached dependencies must already be installed.
The harness preserves native code and dependencies, replacing only Tauri command
attributes and runtime/diagnostic plumbing. This checks native types and API
availability, not the full Tauri application or OS runtime behavior.

On Windows, `powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-file-lock-live.ps1`
explicitly launches a copied disposable test binary with one exclusive fixture
file, validates its identity, exercises the production unlock function and
verifies that process exited. It touches only the dedicated H-drive fixture and
the exact process it starts. Normal test runs do not execute this opt-in test.

`scripts/check-native-diagnostics.mjs` checks a dedicated running Windows test
app through its local WebView CDP endpoint. Set `NATIVE_APP_PID` to that exact
test process, `NATIVE_CDP_URL` to its loopback debug endpoint, and
`PLAYWRIGHT_MODULE_PATH` to the installed Playwright module. Launch only the test
app with a dedicated H-drive WebView profile and close it after the check. The
script verifies real native log levels, origin codes, backtraces, JSONL writes,
file inspection and the settings viewer; it never calls the unlock command.
