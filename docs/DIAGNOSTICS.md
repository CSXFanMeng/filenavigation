# Diagnostics And File Occupancy

## Local Logs

Settings > Diagnostic logs shows the current session's latest 500 entries with
level filtering, expandable structured details, and an independently scrolling
list. The folder button opens the platform-specific Tauri application log
directory; its resolved path is displayed above the list. Files from previous
sessions remain in that directory, but are not loaded into the live viewer.

JSONL files use UTC timestamps, INFO/WARN/ERROR levels, event names, structured
context, and a per-occurrence ID made from the process ID, timestamp and counter.
The `FN-<version>-<file>:<line>:<column>` code identifies the emitting source
location within a version. Error conversion helpers preserve the original
failure location before returning a localized UI error key. Rust errors capture
a backtrace and JavaScript failures include their stack or reporting call site.
Native symbol and source resolution depends on the build and available debug
symbols; the explicit source location does not depend on symbol resolution.

Coverage includes startup/shutdown, search and cancellation, result views,
integrity verification, duplicate detection and trash operations, update checks,
download fallback and installation, path opening, file occupancy operations,
drag/drop, settings changes, and frontend exceptions. Search records include
the request ID, rules, counts, skipped entries and elapsed time. Frontend session
IDs and navigation events help distinguish a fresh WebView from a restarted scan.

Disk writes run on a dedicated worker with a nonblocking 1,024-entry queue.
The current file rotates at 2 MiB with four archives, retaining approximately
10 MiB. Structured context and captured stacks have size limits. Queue overflow
is counted in the viewer; storage failures are shown there and recorded in its
memory buffer. Abrupt process termination can lose pending entries. This is a
diagnostic log, not a durable audit trail.

Scans log periodic progress at most once per ten seconds, not one successful
entry per scanned file. The first 20 skipped-entry warnings include details;
the final summary includes the complete skipped count. Large directory trees
therefore do not generate unbounded successful-file logs. Duplicate cleanup
records individual successful trash operations and errors.

Logs are local and are not automatically uploaded. They can contain paths,
search patterns, exception details and other sensitive diagnostic context, but
not file contents. Review and redact them before sharing. Occupying process
command lines are displayed locally and may themselves contain secrets.

## Scan Progress

Each scan has a unique request ID and monotonic backend timer. The frontend
ignores duplicate starts with unchanged rules while that scan is active, rejects
regressing progress counters, and retains elapsed time when a task fails. A
frontend clock continues during gaps between backend events. A deliberate new
search still starts from zero. Directory links and Windows reparse directories
are not recursively followed to prevent traversal loops.

For each file search, `search.summary` logs the final totals; `search.progress`
contains cumulative snapshots for long searches. Both use the same `search_id`.
The summary keeps completed work on cancellation and reports setup time even
when directory validation or matcher creation fails.

- `elapsed_us` is the overall native scan time. Each value in
  `phase_elapsed_us` sums every execution of that step during this search,
  rounded to microseconds only after accumulation. Steps cover root validation,
  matcher preparation, opening directories, enumerating and preparing entries,
  reading metadata, filtering and traversing, matching names, building results,
  emitting progress and recording diagnostics. `scan_overhead` is the remaining
  loop and bookkeeping time. Frontend rendering, IPC return and asynchronous
  disk log writing are not part of the scan.
- `files_scanned` and `directories_scanned` count classified entries (the latter
  includes the root); `directories_opened` counts successful directory opens.
  `matched_files` and `matched_directories` count returned matches.
- `skipped` is the sum of `skipped_by_reason`, including hidden files and folders,
  directory links not traversed, and I/O failures. The same I/O error kind, such
  as `io.PermissionDenied`, increments one count across all stages. Sample
  warnings retain the failing step, path and system error. Children of skipped
  directories are not counted because they were not visited. Ordinary keyword
  non-matches are scanned, not skipped. `skipped_entries` retains the UI count
  that excludes intentionally hidden entries.

These safeguards and logs improve diagnosis; they do not establish that a
particular previously reported large-directory restart had one confirmed cause.
Results still require memory proportional to the matched entries.

## File Occupancy

Choose File locks and select or drop exactly one regular file. The list shows
available PID, executable, command line, user/SID/UID, parent PID, launch time,
service name, session and creation identity. Missing fields and safety failures
are explicit. Occupancy is a snapshot; an empty list is not proof of exclusive
access. Permissions, services, kernel handles and system APIs can limit visibility.

Unlocking requires a separate confirmation listing the eligible programs and
warning about unsaved data and effects on their other files. It does not merely
close one file handle: it requests or forces program termination. Save work first.
There is no elevation, process injection or remote handle closing.

- Windows uses Restart Manager and process APIs. Eligible processes are forcefully
  terminated only after confirmation. Critical processes, other users/sessions,
  elevated processes, Windows system-directory programs, this app and its process
  ancestry are conservatively protected. This also protects some ordinary apps.
- Linux requires `lsof` and an available pidfd API. Only verified same-user,
  nonprivileged processes receive SIGTERM through an identity-bound pidfd. There
  is no automatic SIGKILL escalation.
- macOS requires `lsof`. Eligible non-system GUI apps receive a normal quit request
  through the retained `NSRunningApplication` instance. Apple/system apps,
  non-GUI processes and unverifiable identities are protected. No force-quit is used.

Backend-issued inspection tokens expire after 60 seconds, are consumed once and
invalidate sibling selections. They bind the file identity and process creation,
owner and executable identity. These identities and safety rules are rechecked
before acting. A token is not evidence of human consent; the UI confirmation is
mandatory. Process-specific outcomes and the re-inspected remaining holders are
returned after the action. A program may refuse to quit or reopen the file.

Native references: [Windows Restart Manager](https://learn.microsoft.com/en-us/windows/win32/api/_rstmgr/),
[lsof machine output](https://man.archlinux.org/man/lsof.8), and
[NSRunningApplication](https://developer.apple.com/documentation/appkit/nsrunningapplication).

## Verification

`scripts/test-local.ps1` runs the frontend suite, production frontend build and
Rust tests in the H-drive test environment. `scripts/check-diagnostics-ui.mjs`
uses mocked IPC for responsive themes, log filtering, monotonic counters and the
unlock confirmation flow. The ignored native Windows live-holder tests require
explicit fixture paths/PIDs and only terminate an exact copied disposable test
binary. They never target an arbitrary user process. Linux/macOS native behavior
requires verification on those operating systems.
