//! Markdown exporter.
//!
//! The report contains a summary table followed by one section per risk level.
//! Every dynamic value is escaped so a pipe, backtick, angle bracket, square
//! bracket, backslash or newline in a scanned path or snippet cannot break the
//! table or inject markup.

use crate::model::{RiskLevel, ScanReport};

use super::{
    RISK_LEVELS, is_unsafe_control, percentage, risk_level_heading, risk_level_name,
    sorted_findings,
};

/// Render `report` as a Markdown document.
#[must_use]
pub fn to_markdown(report: &ScanReport) -> String {
    let mut output = String::new();
    let total = report.findings.len();
    let quantum_vulnerable_count = report
        .findings
        .iter()
        .filter(|scored| scored.finding.quantum_vulnerable)
        .count();

    output.push_str("# Orion scan report\n\n");
    output.push_str(&format!(
        "- **Target:** {}\n",
        escape_markdown(&report.target)
    ));
    output.push_str(&format!(
        "- **Orion version:** {}\n",
        escape_markdown(&report.orion_version)
    ));
    output.push_str(&format!(
        "- **Files scanned:** {}\n\n",
        report.files_scanned
    ));

    output.push_str("## Summary\n\n");
    output.push_str("| Metric | Value |\n");
    output.push_str("| --- | ---: |\n");
    output.push_str(&format!("| Total findings | {total} |\n"));
    output.push_str(&format!(
        "| Quantum-vulnerable | {quantum_vulnerable_count} ({:.1}%) |\n",
        percentage(quantum_vulnerable_count, total)
    ));
    for level in RISK_LEVELS {
        output.push_str(&format!(
            "| {} | {} |\n",
            risk_level_heading(level),
            count_level(report, level)
        ));
    }
    output.push('\n');

    let findings = sorted_findings(report);
    for level in RISK_LEVELS {
        let matching: Vec<_> = findings
            .iter()
            .copied()
            .filter(|scored| scored.risk.level == level)
            .collect();

        output.push_str(&format!(
            "## {} ({} {})\n\n",
            risk_level_heading(level),
            matching.len(),
            risk_level_name(level)
        ));

        if matching.is_empty() {
            output.push_str("_No findings at this level._\n\n");
            continue;
        }

        output.push_str("| Path | Line | Algorithm | Rule | Snippet |\n");
        output.push_str("| --- | ---: | --- | --- | --- |\n");
        for scored in matching {
            output.push_str(&format!(
                "| {} | {} | {} | {} | {} |\n",
                escape_markdown(&scored.finding.path),
                scored.finding.line,
                escape_markdown(&scored.finding.algorithm),
                escape_markdown(&scored.finding.rule_id),
                escape_markdown(&scored.finding.matched_text),
            ));
        }
        output.push('\n');
    }

    output
}

fn count_level(report: &ScanReport, level: RiskLevel) -> usize {
    report
        .findings
        .iter()
        .filter(|scored| scored.risk.level == level)
        .count()
}

fn escape_markdown(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '\\' => escaped.push_str("\\\\"),
            '|' => escaped.push_str("\\|"),
            '`' => escaped.push_str("\\`"),
            '<' => escaped.push_str("\\<"),
            '>' => escaped.push_str("\\>"),
            '[' => escaped.push_str("\\["),
            ']' => escaped.push_str("\\]"),
            control if is_unsafe_control(control) => escaped.push(' '),
            other => escaped.push(other),
        }
    }
    escaped
}
