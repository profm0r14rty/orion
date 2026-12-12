//! SARIF 2.1.0 exporter.
//!
//! Each non-quantum-safe finding becomes one result. Quantum-safe findings are
//! omitted because they are not actionable alerts. Artifact URIs are always
//! scan-root-relative and RFC 3986 percent-encoded, so hostile file names never
//! become absolute paths or raw markup.

use std::collections::BTreeMap;

use serde::Serialize;

use crate::error::{OrionError, Result};
use crate::model::{Recommendation, RiskLevel, ScanReport, ScoredFinding};

use super::{flatten_controls, risk_level_name, sorted_findings};

/// The SARIF 2.1.0 schema URL.
const SARIF_SCHEMA: &str = "https://json.schemastore.org/sarif-2.1.0.json";

/// The project information URI embedded in the tool driver.
const INFORMATION_URI: &str = env!("CARGO_PKG_REPOSITORY");

/// Render `report` as a SARIF 2.1.0 log.
///
/// # Errors
///
/// Returns [`OrionError::Export`] when the log cannot be serialised.
pub fn to_sarif(report: &ScanReport) -> Result<String> {
    let mut rules: BTreeMap<String, RuleDescriptor> = BTreeMap::new();
    let mut results = Vec::new();

    for scored in sorted_findings(report) {
        if scored.risk.level == RiskLevel::QuantumSafe {
            continue;
        }

        rules
            .entry(scored.finding.rule_id.clone())
            .or_insert_with(|| rule_descriptor(scored));
        results.push(result(scored));
    }

    let log = Sarif {
        schema: SARIF_SCHEMA,
        version: "2.1.0",
        runs: vec![Run {
            tool: Tool {
                driver: Driver {
                    name: "orion",
                    version: &report.orion_version,
                    information_uri: INFORMATION_URI,
                    rules: rules.into_values().collect(),
                },
            },
            results,
        }],
    };

    serde_json::to_string_pretty(&log)
        .map_err(|error| OrionError::Export(format!("cannot serialise SARIF: {error}")))
}

fn rule_descriptor(scored: &ScoredFinding) -> RuleDescriptor {
    RuleDescriptor {
        id: scored.finding.rule_id.clone(),
        short_description: Message {
            text: flatten_controls(&scored.finding.algorithm),
        },
        help: Message {
            text: help_text(&scored.recommendation),
        },
    }
}

fn help_text(recommendation: &Recommendation) -> String {
    let mut parts = Vec::new();

    if !recommendation.algorithm.is_empty() {
        parts.push(format!(
            "Recommended algorithm: {}.",
            recommendation.algorithm
        ));
    }
    if !recommendation.fips_reference.is_empty() {
        parts.push(format!(
            "FIPS reference: {}.",
            recommendation.fips_reference
        ));
    }
    if !recommendation.rationale.is_empty() {
        parts.push(recommendation.rationale.clone());
    }
    if !recommendation.migration_note.is_empty() {
        parts.push(format!("Migration: {}", recommendation.migration_note));
    }
    if !recommendation.latency_note.is_empty() {
        parts.push(format!("Latency: {}", recommendation.latency_note));
    }

    if parts.is_empty() {
        "No migration guidance available.".to_owned()
    } else {
        parts.join("\n\n")
    }
}

fn result(scored: &ScoredFinding) -> ResultItem {
    ResultItem {
        rule_id: scored.finding.rule_id.clone(),
        level: sarif_level(scored.risk.level),
        message: Message {
            text: message_text(scored),
        },
        physical_location: PhysicalLocation {
            artifact_location: ArtifactLocation {
                uri: percent_encode_path(&scored.finding.path),
            },
            region: Region {
                start_line: scored.finding.line,
                start_column: scored.finding.column,
            },
        },
        partial_fingerprints: BTreeMap::from([(
            "orionFindingId".to_owned(),
            scored.finding.id.clone(),
        )]),
    }
}

fn message_text(scored: &ScoredFinding) -> String {
    let algorithm = flatten_controls(&scored.finding.algorithm);
    let snippet = flatten_controls(&scored.finding.matched_text);
    let level = risk_level_name(scored.risk.level);

    if snippet.is_empty() {
        format!("{algorithm} ({level} risk)")
    } else {
        format!("{algorithm} ({level} risk): {snippet}")
    }
}

fn sarif_level(level: RiskLevel) -> &'static str {
    match level {
        RiskLevel::Critical | RiskLevel::High => "error",
        RiskLevel::Medium => "warning",
        RiskLevel::Low | RiskLevel::QuantumSafe => "note",
    }
}

/// Percent-encode a scan-root-relative path as an RFC 3986 relative URI.
///
/// `/` is preserved as the path separator; every other byte outside the
/// unreserved set is encoded with uppercase hex. Leading slashes are removed so
/// the result can never be an absolute-path reference, and an empty path
/// becomes `.`.
fn percent_encode_path(path: &str) -> String {
    let relative = path.trim_start_matches('/');
    if relative.is_empty() {
        return ".".to_owned();
    }

    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut encoded = String::with_capacity(relative.len());
    for &byte in relative.as_bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~' | b'/') {
            encoded.push(char::from(byte));
        } else {
            encoded.push('%');
            encoded.push(char::from(HEX[usize::from(byte >> 4)]));
            encoded.push(char::from(HEX[usize::from(byte & 0x0f)]));
        }
    }
    encoded
}

#[derive(Serialize)]
struct Sarif<'a> {
    #[serde(rename = "$schema")]
    schema: &'a str,
    version: &'a str,
    runs: Vec<Run<'a>>,
}

#[derive(Serialize)]
struct Run<'a> {
    tool: Tool<'a>,
    results: Vec<ResultItem>,
}

#[derive(Serialize)]
struct Tool<'a> {
    driver: Driver<'a>,
}

#[derive(Serialize)]
struct Driver<'a> {
    name: &'a str,
    version: &'a str,
    #[serde(rename = "informationUri")]
    information_uri: &'a str,
    rules: Vec<RuleDescriptor>,
}

#[derive(Serialize)]
struct RuleDescriptor {
    id: String,
    #[serde(rename = "shortDescription")]
    short_description: Message,
    help: Message,
}

#[derive(Serialize)]
struct Message {
    text: String,
}

#[derive(Serialize)]
struct ResultItem {
    #[serde(rename = "ruleId")]
    rule_id: String,
    level: &'static str,
    message: Message,
    #[serde(rename = "physicalLocation")]
    physical_location: PhysicalLocation,
    #[serde(rename = "partialFingerprints")]
    partial_fingerprints: BTreeMap<String, String>,
}

#[derive(Serialize)]
struct PhysicalLocation {
    #[serde(rename = "artifactLocation")]
    artifact_location: ArtifactLocation,
    region: Region,
}

#[derive(Serialize)]
struct ArtifactLocation {
    uri: String,
}

#[derive(Serialize)]
struct Region {
    #[serde(rename = "startLine")]
    start_line: u32,
    #[serde(rename = "startColumn")]
    start_column: u32,
}

#[cfg(test)]
mod tests {
    use super::percent_encode_path;

    #[test]
    fn relative_paths_are_percent_encoded() {
        assert_eq!(percent_encode_path("src/crypto.py"), "src/crypto.py");
        assert_eq!(
            percent_encode_path("[bold red]x[/].py"),
            "%5Bbold%20red%5Dx%5B/%5D.py"
        );
        assert_eq!(percent_encode_path("/absolute/path.py"), "absolute/path.py");
        assert_eq!(percent_encode_path(""), ".");
        assert_eq!(percent_encode_path("esc\u{1b}[31m.py"), "esc%1B%5B31m.py");
        assert_eq!(percent_encode_path("bidi\u{202e}.py"), "bidi%E2%80%AE.py");
        assert_eq!(
            percent_encode_path("<script>alert(1)</script>.py"),
            "%3Cscript%3Ealert%281%29%3C/script%3E.py"
        );
    }
}
