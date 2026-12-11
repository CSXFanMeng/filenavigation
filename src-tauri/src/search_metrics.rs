use std::{
    collections::BTreeMap,
    io,
    time::{Duration, Instant},
};

#[repr(usize)]
pub enum Phase {
    ValidateRoot,
    PrepareMatcher,
    OpenDirectory,
    ReadEntry,
    PrepareEntry,
    ReadMetadata,
    FilterAndTraverse,
    MatchName,
    BuildResult,
    EmitProgress,
    WriteDiagnostics,
}

const PHASE_NAMES: [&str; Phase::WriteDiagnostics as usize + 1] = [
    "validate_root",
    "prepare_matcher",
    "open_directory",
    "read_entries",
    "prepare_entries",
    "read_metadata",
    "filter_and_traverse",
    "match_names",
    "build_results",
    "emit_progress",
    "record_diagnostics",
];

pub struct SearchMetrics {
    started: Instant,
    durations: [Duration; PHASE_NAMES.len()],
    operational_skips: u64,
    hidden_skips: u64,
    skip_reasons: BTreeMap<String, u64>,
}

impl SearchMetrics {
    pub fn new() -> Self {
        Self {
            started: Instant::now(),
            durations: [Duration::ZERO; PHASE_NAMES.len()],
            operational_skips: 0,
            hidden_skips: 0,
            skip_reasons: BTreeMap::new(),
        }
    }

    #[inline]
    pub fn measure<T>(&mut self, phase: Phase, action: impl FnOnce() -> T) -> T {
        let started = Instant::now();
        let result = action();
        self.durations[phase as usize] += started.elapsed();
        result
    }

    pub fn elapsed(&self) -> Duration {
        self.started.elapsed()
    }

    pub fn timings_us(&self, elapsed: Duration) -> BTreeMap<&'static str, u128> {
        let measured: Duration = self.durations.iter().sum();
        let mut result = PHASE_NAMES
            .into_iter()
            .zip(self.durations.iter().map(Duration::as_micros))
            .collect::<BTreeMap<_, _>>();
        result.insert(
            "scan_overhead",
            elapsed.saturating_sub(measured).as_micros(),
        );
        result
    }

    pub fn skip_io(&mut self, error: &io::Error) {
        self.skip(&format!("io.{:?}", error.kind()));
    }

    pub fn skip(&mut self, reason: &str) {
        self.operational_skips += 1;
        *self.skip_reasons.entry(reason.to_owned()).or_default() += 1;
    }

    pub fn skip_hidden(&mut self) {
        self.hidden_skips += 1;
    }

    pub fn operational_skips(&self) -> u64 {
        self.operational_skips
    }

    pub fn total_skips(&self) -> u64 {
        self.operational_skips + self.hidden_skips
    }

    pub fn skip_reasons(&self) -> BTreeMap<String, u64> {
        let mut result = self.skip_reasons.clone();
        if self.hidden_skips > 0 {
            result.insert("hidden_excluded".into(), self.hidden_skips);
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sub_microsecond_measurements_accumulate_before_rounding() {
        let mut metrics = SearchMetrics::new();
        for _ in 0..5 {
            metrics.durations[Phase::ReadEntry as usize] += Duration::from_nanos(400);
        }
        let snapshot = metrics.timings_us(Duration::from_micros(10));
        assert_eq!(snapshot["read_entries"], 2);
        assert_eq!(snapshot["scan_overhead"], 8);
        assert_eq!(snapshot.values().sum::<u128>(), 10);
    }

    #[test]
    fn groups_skip_counts_by_reason() {
        let mut metrics = SearchMetrics::new();
        metrics.skip_io(&io::Error::new(io::ErrorKind::NotFound, "one"));
        metrics.skip_io(&io::Error::new(io::ErrorKind::NotFound, "two"));
        metrics.skip_io(&io::Error::from(io::ErrorKind::PermissionDenied));
        metrics.skip_io(&io::Error::from(io::ErrorKind::PermissionDenied));
        metrics.skip("directory_link_not_followed");
        metrics.skip_hidden();
        metrics.skip_hidden();
        let reasons = metrics.skip_reasons();
        assert_eq!(reasons["io.NotFound"], 2);
        assert_eq!(reasons["io.PermissionDenied"], 2);
        assert_eq!(reasons["directory_link_not_followed"], 1);
        assert_eq!(reasons["hidden_excluded"], 2);
        assert_eq!(metrics.operational_skips(), 5);
        assert_eq!(reasons.values().sum::<u64>(), metrics.total_skips());
    }
}
