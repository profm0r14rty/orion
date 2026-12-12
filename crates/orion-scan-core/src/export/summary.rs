//! Risk-rollup summary exporter.
//!
//! The key names and shape match legacy ECDAT's `export_summary` exactly, so
//! existing dashboards can consume Orion summaries without a translation layer.
//! Values are derived from Orion's scored findings: `detection_id` is the
//! finding id, `algorithm_family` is the finding's rule name, and `file_path`
//! is the scan-root-relative path.

use std::collections::BTreeMap;

use serde::Serialize;

use crate::error::{OrionError, Result};
use crate::model::{RiskLevel, ScanReport};

use super::{percentage, risk_level_name, sorted_findings};

/// Render `report` as the legacy-compatible summary JSON object.
///
/// # Errors
///
/// Returns [`OrionError::Export`] when the summary cannot be serialised.
pub fn to_summary(report: &ScanReport) -> Result<String> {
    let total = report.findings.len();
    let quantum_vulnerable_count = report
        .findings
        .iter()
        .filter(|scored| scored.finding.quantum_vulnerable)
        .count();

    let mut risk_level_counts = RiskLevelCounts::default();
    let mut algorithm_family_counts: BTreeMap<String, usize> = BTreeMap::new();
    for scored in &report.findings {
        match scored.risk.level {
            RiskLevel::Critical => risk_level_counts.critical += 1,
            RiskLevel::High => risk_level_counts.high += 1,
            RiskLevel::Medium => risk_level_counts.medium += 1,
            RiskLevel::Low => risk_level_counts.low += 1,
            RiskLevel::QuantumSafe => risk_level_counts.quantum_safe += 1,
        }
        *algorithm_family_counts
            .entry(scored.finding.algorithm.clone())
            .or_default() += 1;
    }

    let summary = Summary {
        total_detections: total,
        quantum_vulnerable_count,
        quantum_vulnerable_percentage: percentage(quantum_vulnerable_count, total),
        risk_level_counts,
        algorithm_family_counts,
        top_5_urgency: top_urgency(report),
    };

    serde_json::to_string_pretty(&summary)
        .map_err(|error| OrionError::Export(format!("cannot serialise summary: {error}")))
}

fn top_urgency(report: &ScanReport) -> Vec<TopUrgency> {
    let mut ranked: Vec<TopUrgency> = sorted_findings(report)
        .into_iter()
        .map(|scored| TopUrgency {
            detection_id: scored.finding.id.clone(),
            algorithm_family: scored.finding.algorithm.clone(),
            risk_level: risk_level_name(scored.risk.level).to_owned(),
            urgency_ratio: scored.risk.urgency_ratio,
            file_path: scored.finding.path.clone(),
            line_number: scored.finding.line,
        })
        .collect();

    ranked.sort_by(|left, right| {
        right
            .urgency_ratio
            .total_cmp(&left.urgency_ratio)
            .then_with(|| left.file_path.cmp(&right.file_path))
            .then_with(|| left.line_number.cmp(&right.line_number))
            .then_with(|| left.detection_id.cmp(&right.detection_id))
    });
    ranked.truncate(5);
    ranked
}

#[derive(Serialize)]
struct Summary {
    total_detections: usize,
    quantum_vulnerable_count: usize,
    quantum_vulnerable_percentage: f64,
    risk_level_counts: RiskLevelCounts,
    algorithm_family_counts: BTreeMap<String, usize>,
    top_5_urgency: Vec<TopUrgency>,
}

#[derive(Default, Serialize)]
struct RiskLevelCounts {
    critical: usize,
    high: usize,
    medium: usize,
    low: usize,
    #[serde(rename = "quantum-safe")]
    quantum_safe: usize,
}

#[derive(Serialize)]
struct TopUrgency {
    detection_id: String,
    algorithm_family: String,
    risk_level: String,
    urgency_ratio: f64,
    file_path: String,
    line_number: u32,
}
