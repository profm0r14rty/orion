//! Full-report JSON exporter.
//!
//! The payload is the [`ScanReport`] itself, serialised with the model's stable
//! field order. Findings are emitted in the contract order so the same input
//! always produces byte-identical output.

use crate::error::{OrionError, Result};
use crate::model::ScanReport;

use super::sorted_findings;

/// Render `report` as pretty-printed JSON.
///
/// Findings are sorted by `(path, line, rule id)` with the stable finding id as
/// the final tie-breaker. The object field order comes from the model types and
/// never depends on a hash map.
///
/// # Errors
///
/// Returns [`OrionError::Export`] when the report cannot be serialised.
pub fn to_json(report: &ScanReport) -> Result<String> {
    let mut sorted = ScanReport::new(report.orion_version.clone(), report.target.clone());
    sorted.files_scanned = report.files_scanned;
    sorted.findings = sorted_findings(report).into_iter().cloned().collect();

    serde_json::to_string_pretty(&sorted)
        .map_err(|error| OrionError::Export(format!("cannot serialise JSON report: {error}")))
}
