//! Human- and machine-readable exporters for [`ScanReport`].
//!
//! Every exporter is deterministic and treats all strings that originate from
//! scanned content as untrusted. JSON-shaped payloads use `serde` for escaping,
//! SARIF artifact URIs are percent-encoded, and the Markdown and HTML renderers
//! escape every dynamic value before writing it.

mod html;
mod json;
mod markdown;
mod sarif;
mod summary;

pub use html::to_html;
pub use json::to_json;
pub use markdown::to_markdown;
pub use sarif::to_sarif;
pub use summary::to_summary;

use crate::model::{RiskLevel, ScanReport, ScoredFinding};

/// Every risk level, in the order used by the report renderers.
pub(crate) const RISK_LEVELS: [RiskLevel; 5] = [
    RiskLevel::Critical,
    RiskLevel::High,
    RiskLevel::Medium,
    RiskLevel::Low,
    RiskLevel::QuantumSafe,
];

/// Findings in the deterministic output order: `(path, line, rule id)`, with
/// the stable finding id as the final tie-breaker.
pub(crate) fn sorted_findings(report: &ScanReport) -> Vec<&ScoredFinding> {
    let mut findings: Vec<&ScoredFinding> = report.findings.iter().collect();
    findings.sort_by(|left, right| {
        left.finding
            .path
            .cmp(&right.finding.path)
            .then_with(|| left.finding.line.cmp(&right.finding.line))
            .then_with(|| left.finding.rule_id.cmp(&right.finding.rule_id))
            .then_with(|| left.finding.id.cmp(&right.finding.id))
    });
    findings
}

/// The stable lowercase name of a risk level.
pub(crate) fn risk_level_name(level: RiskLevel) -> &'static str {
    match level {
        RiskLevel::Critical => "critical",
        RiskLevel::High => "high",
        RiskLevel::Medium => "medium",
        RiskLevel::Low => "low",
        RiskLevel::QuantumSafe => "quantum-safe",
    }
}

/// A stable, human-readable heading for a risk level.
pub(crate) fn risk_level_heading(level: RiskLevel) -> &'static str {
    match level {
        RiskLevel::Critical => "Critical",
        RiskLevel::High => "High",
        RiskLevel::Medium => "Medium",
        RiskLevel::Low => "Low",
        RiskLevel::QuantumSafe => "Quantum-safe",
    }
}

/// Percentage of `part` in `total`, or `0.0` for an empty report.
pub(crate) fn percentage(part: usize, total: usize) -> f64 {
    if total == 0 {
        0.0
    } else {
        part as f64 / total as f64 * 100.0
    }
}

/// Whether a character is a control or bidirectional formatting character that
/// must not reach a terminal, Markdown document or HTML attribute verbatim.
pub(crate) fn is_unsafe_control(character: char) -> bool {
    character.is_control()
        || matches!(
            character,
            '\u{061c}'
                | '\u{200e}'
                | '\u{200f}'
                | '\u{202a}'..='\u{202e}'
                | '\u{2066}'..='\u{2069}'
        )
}

/// Replace unsafe control characters with spaces and trim the result.
pub(crate) fn flatten_controls(value: &str) -> String {
    let flattened: String = value
        .chars()
        .map(|character| {
            if is_unsafe_control(character) {
                ' '
            } else {
                character
            }
        })
        .collect();
    flattened.trim().to_owned()
}
