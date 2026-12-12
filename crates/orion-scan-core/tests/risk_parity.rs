//! Mosca risk and recommendation parity with the legacy golden findings.
//!
//! Each fixture is scanned through the public API with AST refinement off,
//! scored with [`score`], and compared field by field with the normalized
//! legacy manifest. Zero differences are tolerated.

use std::fs;
use std::path::{Path, PathBuf};

use orion_scan_core::model::{Finding, RiskLevel};
use orion_scan_core::risk::{RiskOptions, score};
use orion_scan_core::rules::RuleSet;
use orion_scan_core::scan::{ScanRequest, scan};
use serde::Deserialize;

/// The normalized legacy fields this phase owns.
#[derive(Debug, Deserialize)]
struct GoldenFinding {
    path: String,
    line: u32,
    algorithm_family: String,
    matched_text: String,
    risk_level: String,
    urgency_ratio: f64,
    migration_time_years: f64,
    shelf_life_years: f64,
    threat_horizon_years: f64,
    recommended_algorithm: String,
}

/// One comparable row. Floats other than the urgency ratio are compared by
/// their IEEE-754 bit pattern; the urgency ratio is compared at four decimal
/// places, exactly like the normalizer emitted it.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Record {
    path: String,
    line: u32,
    algorithm: String,
    matched_text: String,
    risk_level: &'static str,
    urgency_ratio_4dp: i64,
    migration_time_bits: u64,
    shelf_life_bits: u64,
    threat_horizon_bits: u64,
    recommended_algorithm: String,
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn fixture_root(name: &str) -> PathBuf {
    repo_root().join("tests/fixtures").join(name)
}

fn golden(name: &str) -> Vec<GoldenFinding> {
    let path = repo_root()
        .join("tests/golden")
        .join(format!("{name}.findings.json"));
    let bytes = fs::read(&path).unwrap_or_else(|error| {
        panic!("cannot read golden {}: {error}", path.display());
    });
    serde_json::from_slice(&bytes)
        .unwrap_or_else(|error| panic!("cannot parse golden {}: {error}", path.display()))
}

fn level_name(level: RiskLevel) -> &'static str {
    match level {
        RiskLevel::Critical => "critical",
        RiskLevel::High => "high",
        RiskLevel::Medium => "medium",
        RiskLevel::Low => "low",
        RiskLevel::QuantumSafe => "quantum-safe",
    }
}

fn four_decimal_places(value: f64) -> i64 {
    (value * 10_000.0).round() as i64
}

fn scored_records(name: &str) -> Vec<Record> {
    let mut request = ScanRequest::new(fixture_root(name)).unwrap_or_else(|error| {
        panic!("cannot build scan request for {name}: {error}");
    });
    request.ast = false;
    let findings: Vec<Finding> = scan(&request)
        .unwrap_or_else(|error| panic!("cannot scan {name}: {error}"))
        .findings;

    let rules = RuleSet::embedded().expect("embedded rules must load");
    score(&findings, &rules, &RiskOptions::default())
        .into_iter()
        .map(|scored| Record {
            path: scored.finding.path,
            line: scored.finding.line,
            algorithm: scored.finding.algorithm,
            matched_text: scored.finding.matched_text,
            risk_level: level_name(scored.risk.level),
            urgency_ratio_4dp: four_decimal_places(scored.risk.urgency_ratio),
            migration_time_bits: scored.risk.migration_time_years.to_bits(),
            shelf_life_bits: scored.risk.shelf_life_years.to_bits(),
            threat_horizon_bits: scored.risk.threat_horizon_years.to_bits(),
            recommended_algorithm: scored.recommendation.algorithm,
        })
        .collect()
}

fn golden_records(name: &str) -> Vec<Record> {
    golden(name)
        .into_iter()
        .map(|expected| Record {
            path: expected.path,
            line: expected.line,
            algorithm: expected.algorithm_family,
            matched_text: expected.matched_text,
            risk_level: level_name_from_str(&expected.risk_level),
            urgency_ratio_4dp: four_decimal_places(expected.urgency_ratio),
            migration_time_bits: expected.migration_time_years.to_bits(),
            shelf_life_bits: expected.shelf_life_years.to_bits(),
            threat_horizon_bits: expected.threat_horizon_years.to_bits(),
            recommended_algorithm: expected.recommended_algorithm,
        })
        .collect()
}

fn level_name_from_str(value: &str) -> &'static str {
    match value {
        "critical" => "critical",
        "high" => "high",
        "medium" => "medium",
        "low" => "low",
        "quantum-safe" => "quantum-safe",
        other => panic!("unknown golden risk level {other:?}"),
    }
}

fn assert_fixture(name: &str) {
    let mut actual = scored_records(name);
    let mut expected = golden_records(name);
    actual.sort();
    expected.sort();

    assert_eq!(
        actual, expected,
        "{name}: every scored field must match the legacy golden"
    );
    assert!(
        !actual.is_empty(),
        "{name}: the fixture must produce scored findings"
    );
}

#[test]
fn demo_repo_risk_and_recommendations_match_the_golden() {
    assert_fixture("demo_repo");
}

#[test]
fn demo_project_risk_and_recommendations_match_the_golden() {
    assert_fixture("demo_project");
}

#[test]
fn showcase_repo_risk_and_recommendations_match_the_golden() {
    assert_fixture("showcase_repo");
}
