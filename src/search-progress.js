export function searchFingerprint(request) {
  return JSON.stringify([request.root, request.query, request.case_sensitive,
    request.use_regex, request.include_hidden]);
}

export function mergeSearchProgress(previous, progress) {
  const incoming = {
    files: Number(progress.files_scanned), dirs: Number(progress.directories_scanned),
    filesMatched: Number(progress.files_matched), dirsMatched: Number(progress.directories_matched),
    skipped: Number(progress.skipped_entries), elapsedMs: Number(progress.elapsed_ms)
  };
  if (Object.values(incoming).some((value) => !Number.isFinite(value) || value < 0)) return null;
  for (const key of ["files", "dirs", "filesMatched", "dirsMatched", "skipped"]) {
    if (incoming[key] < previous[key]) return null;
  }
  incoming.elapsedMs = Math.max(previous.elapsedMs, incoming.elapsedMs);
  return incoming;
}
