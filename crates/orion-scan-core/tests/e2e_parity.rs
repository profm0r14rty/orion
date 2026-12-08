//! End-to-end parity with the legacy Python ECDAT oracle.
//!
//! Every fixture that has a normalized golden under `tests/golden/*.findings.json`
//! is scanned with the public Orion API (`ast = false`), scored with Mosca risk
//! and recommendations, normalized to exactly the golden keys, and compared
//! field by field.
//!
//! Differences listed in `tests/parity-allowlist.toml` are tolerated. Every
//! other difference fails the test. The allowlist is a human decision record:
//! this test never creates or edits entries.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use orion_scan_core::model::{AssetType, RiskLevel};
use orion_scan_core::risk::{RiskOptions, score};
use orion_scan_core::rules::RuleSet;
use orion_scan_core::scan::{ScanRequest, scan};
use serde::Deserialize;

/// Every key emitted by `scripts/parity/normalize.py`, in golden sorted order.
///
/// A golden object with any other key set fails before comparison, so a future
/// normalizer change cannot silently skip a field.
const GOLDEN_KEYS: [&str; 16] = [
    "algorithm_family",
    "asset_type",
    "classically_broken",
    "confidence",
    "key_size_bits",
    "language",
    "line",
    "matched_text",
    "migration_time_years",
    "path",
    "quantum_vulnerable",
    "recommended_algorithm",
    "risk_level",
    "shelf_life_years",
    "threat_horizon_years",
    "urgency_ratio",
];

/// One normalized finding row shared by the golden and Orion sides.
#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Row {
    path: String,
    line: u32,
    algorithm_family: String,
    matched_text: String,
    asset_type: String,
    key_size_bits: Option<u32>,
    quantum_vulnerable: bool,
    classically_broken: bool,
    confidence: f32,
    language: String,
    risk_level: String,
    urgency_ratio: f64,
    migration_time_years: f64,
    shelf_life_years: f64,
    threat_horizon_years: f64,
    recommended_algorithm: String,
}

/// One human-approved difference from `tests/parity-allowlist.toml`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AllowEntry {
    fixture: String,
    path: String,
    line: u32,
    field: String,
    reason: String,
    date: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AllowlistFile {
    #[serde(default, rename = "allow")]
    allow: Vec<AllowEntry>,
}

#[derive(Debug)]
enum Pair {
    Both(Box<Row>, Box<Row>),
    Missing(Row),
    Extra(Row),
}

#[derive(Debug)]
struct FieldDiff {
    field: &'static str,
    expected: String,
    actual: String,
}

#[derive(Debug)]
struct Difference {
    path: String,
    line: u32,
    field: &'static str,
    expected: String,
    actual: String,
}

struct FixtureTally {
    fixture: String,
    legacy: usize,
    orion: usize,
    mismatches: usize,
    allowlisted: usize,
    differences: Vec<Difference>,
}

impl FixtureTally {
    fn record(&mut self, fixture: &str, difference: Difference, allowlist: &[AllowEntry]) {
        if allowlist.iter().any(|entry| {
            entry.fixture == fixture
                && entry.path == difference.path
                && entry.line == difference.line
                && entry.field == difference.field
        }) {
            self.allowlisted += 1;
        } else {
            self.mismatches += 1;
            self.differences.push(difference);
        }
    }
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn fixture_root(name: &str) -> PathBuf {
    repo_root().join("tests/fixtures").join(name)
}

fn golden_path(name: &str) -> PathBuf {
    repo_root()
        .join("tests/golden")
        .join(format!("{name}.findings.json"))
}

fn allowlist_path() -> PathBuf {
    repo_root().join("tests/parity-allowlist.toml")
}

fn fixture_names() -> Vec<String> {
    let golden_dir = repo_root().join("tests/golden");
    let entries = fs::read_dir(&golden_dir).unwrap_or_else(|error| {
        panic!(
            "cannot read golden directory {}: {error}",
            golden_dir.display()
        );
    });

    let mut names = Vec::new();
    for entry in entries {
        let path = entry
            .unwrap_or_else(|error| panic!("cannot read golden directory entry: {error}"))
            .path();
        let Some(file_name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        let Some(name) = file_name.strip_suffix(".findings.json") else {
            continue;
        };
        names.push(name.to_owned());
    }
    names.sort();
    names
}

fn load_allowlist() -> Vec<AllowEntry> {
    let path = allowlist_path();
    let text = fs::read_to_string(&path).unwrap_or_else(|error| {
        panic!("cannot read parity allowlist {}: {error}", path.display());
    });
    let file: AllowlistFile = toml::from_str(&text).unwrap_or_else(|error| {
        panic!("cannot parse parity allowlist {}: {error}", path.display());
    });

    for entry in &file.allow {
        assert!(
            !entry.reason.trim().is_empty(),
            "allowlist entry for {}:{} field {} must have a reason",
            entry.path,
            entry.line,
            entry.field
        );
        assert!(
            !entry.date.trim().is_empty(),
            "allowlist entry for {}:{} field {} must have a date",
            entry.path,
            entry.line,
            entry.field
        );
    }

    file.allow
}

fn load_golden(name: &str) -> Vec<Row> {
    let path = golden_path(name);
    let bytes = fs::read(&path).unwrap_or_else(|error| {
        panic!("cannot read golden {}: {error}", path.display());
    });

    let objects: Vec<serde_json::Value> = serde_json::from_slice(&bytes).unwrap_or_else(|error| {
        panic!("cannot parse golden {}: {error}", path.display());
    });
    let expected_keys: BTreeSet<&str> = GOLDEN_KEYS.into_iter().collect();
    for object in &objects {
        let map = object.as_object().unwrap_or_else(|| {
            panic!("golden {} contains a non-object row", path.display());
        });
        let keys: BTreeSet<&str> = map.keys().map(String::as_str).collect();
        assert_eq!(
            keys,
            expected_keys,
            "golden {} row does not have the normalized key set",
            path.display()
        );
    }

    serde_json::from_slice(&bytes).unwrap_or_else(|error| {
        panic!("cannot deserialize golden {}: {error}", path.display());
    })
}

fn asset_type_name(asset_type: AssetType) -> &'static str {
    match asset_type {
        AssetType::Algorithm => "algorithm",
        AssetType::Certificate => "certificate",
        AssetType::Protocol => "protocol",
        AssetType::RelatedCryptoMaterial => "related-crypto-material",
    }
}

fn risk_level_name(level: RiskLevel) -> &'static str {
    match level {
        RiskLevel::Critical => "critical",
        RiskLevel::High => "high",
        RiskLevel::Medium => "medium",
        RiskLevel::Low => "low",
        RiskLevel::QuantumSafe => "quantum-safe",
    }
}

fn actual_rows(name: &str) -> Vec<Row> {
    let root = fixture_root(name);
    assert!(
        root.is_dir(),
        "fixture directory {} does not exist",
        root.display()
    );

    let mut request = ScanRequest::new(&root).unwrap_or_else(|error| {
        panic!("cannot build scan request for {name}: {error}");
    });
    request.ast = false;
    let findings = scan(&request)
        .unwrap_or_else(|error| panic!("cannot scan {name}: {error}"))
        .findings;

    let rules = RuleSet::embedded().expect("embedded rules must load");
    score(&findings, &rules, &RiskOptions::default())
        .into_iter()
        .map(|scored| Row {
            path: scored.finding.path,
            line: scored.finding.line,
            algorithm_family: scored.finding.algorithm,
            matched_text: scored.finding.matched_text,
            asset_type: asset_type_name(scored.finding.asset_type).to_owned(),
            key_size_bits: scored.finding.key_size_bits,
            quantum_vulnerable: scored.finding.quantum_vulnerable,
            classically_broken: scored.finding.classically_broken,
            confidence: scored.finding.confidence,
            language: scored.finding.language,
            risk_level: risk_level_name(scored.risk.level).to_owned(),
            urgency_ratio: scored.risk.urgency_ratio,
            migration_time_years: scored.risk.migration_time_years,
            shelf_life_years: scored.risk.shelf_life_years,
            threat_horizon_years: scored.risk.threat_horizon_years,
            recommended_algorithm: scored.recommendation.algorithm,
        })
        .collect()
}

fn row_sort_key(row: &Row) -> (String, u32, String, String) {
    (
        row.path.clone(),
        row.line,
        row.algorithm_family.clone(),
        row.matched_text.clone(),
    )
}

fn identity_matches(expected: &Row, actual: &Row) -> bool {
    expected.path == actual.path
        || expected.line == actual.line
        || expected.algorithm_family == actual.algorithm_family
        || expected.matched_text == actual.matched_text
}

fn similarity(expected: &Row, actual: &Row) -> u32 {
    let mut score = 0_u32;
    if expected.path == actual.path {
        score += 8;
    }
    if expected.line == actual.line {
        score += 4;
    }
    if expected.algorithm_family == actual.algorithm_family {
        score += 4;
    }
    if expected.matched_text == actual.matched_text {
        score += 4;
    }
    score += u32::from(expected.asset_type == actual.asset_type);
    score += u32::from(expected.key_size_bits == actual.key_size_bits);
    score += u32::from(expected.quantum_vulnerable == actual.quantum_vulnerable);
    score += u32::from(expected.classically_broken == actual.classically_broken);
    score += u32::from(expected.confidence.to_bits() == actual.confidence.to_bits());
    score += u32::from(expected.language == actual.language);
    score += u32::from(expected.risk_level == actual.risk_level);
    score += u32::from(
        four_decimal_places(expected.urgency_ratio) == four_decimal_places(actual.urgency_ratio),
    );
    score +=
        u32::from(expected.migration_time_years.to_bits() == actual.migration_time_years.to_bits());
    score += u32::from(expected.shelf_life_years.to_bits() == actual.shelf_life_years.to_bits());
    score +=
        u32::from(expected.threat_horizon_years.to_bits() == actual.threat_horizon_years.to_bits());
    score += u32::from(expected.recommended_algorithm == actual.recommended_algorithm);
    score
}

fn pair_rows(expected: Vec<Row>, actual: Vec<Row>) -> Vec<Pair> {
    let mut expected: Vec<Row> = expected;
    expected.sort_by_key(row_sort_key);
    let mut actual: Vec<Row> = actual;
    actual.sort_by_key(row_sort_key);

    let mut used = vec![false; actual.len()];
    let mut pairs = Vec::with_capacity(expected.len().max(actual.len()));

    for expected_row in expected {
        let mut best: Option<(u32, usize)> = None;
        for (index, actual_row) in actual.iter().enumerate() {
            if used[index] || !identity_matches(&expected_row, actual_row) {
                continue;
            }
            let score = similarity(&expected_row, actual_row);
            if best.is_none_or(|(best_score, _)| score > best_score) {
                best = Some((score, index));
            }
        }

        match best {
            Some((_, index)) => {
                used[index] = true;
                pairs.push(Pair::Both(
                    Box::new(expected_row),
                    Box::new(actual[index].clone()),
                ));
            }
            None => pairs.push(Pair::Missing(expected_row)),
        }
    }

    for (index, actual_row) in actual.into_iter().enumerate() {
        if !used[index] {
            pairs.push(Pair::Extra(actual_row));
        }
    }

    pairs
}

fn four_decimal_places(value: f64) -> i64 {
    (value * 10_000.0).round() as i64
}

fn text(value: &str) -> String {
    value.to_owned()
}

fn optional_key_size(value: Option<u32>) -> String {
    value.map_or_else(|| "null".to_owned(), |bits| bits.to_string())
}

fn compare_rows(expected: &Row, actual: &Row) -> Vec<FieldDiff> {
    let fields: [(&'static str, String, String, bool); 16] = [
        (
            "path",
            text(&expected.path),
            text(&actual.path),
            expected.path == actual.path,
        ),
        (
            "line",
            expected.line.to_string(),
            actual.line.to_string(),
            expected.line == actual.line,
        ),
        (
            "algorithm_family",
            text(&expected.algorithm_family),
            text(&actual.algorithm_family),
            expected.algorithm_family == actual.algorithm_family,
        ),
        (
            "matched_text",
            text(&expected.matched_text),
            text(&actual.matched_text),
            expected.matched_text == actual.matched_text,
        ),
        (
            "asset_type",
            text(&expected.asset_type),
            text(&actual.asset_type),
            expected.asset_type == actual.asset_type,
        ),
        (
            "key_size_bits",
            optional_key_size(expected.key_size_bits),
            optional_key_size(actual.key_size_bits),
            expected.key_size_bits == actual.key_size_bits,
        ),
        (
            "quantum_vulnerable",
            expected.quantum_vulnerable.to_string(),
            actual.quantum_vulnerable.to_string(),
            expected.quantum_vulnerable == actual.quantum_vulnerable,
        ),
        (
            "classically_broken",
            expected.classically_broken.to_string(),
            actual.classically_broken.to_string(),
            expected.classically_broken == actual.classically_broken,
        ),
        (
            "confidence",
            expected.confidence.to_string(),
            actual.confidence.to_string(),
            expected.confidence.to_bits() == actual.confidence.to_bits(),
        ),
        (
            "language",
            text(&expected.language),
            text(&actual.language),
            expected.language == actual.language,
        ),
        (
            "risk_level",
            text(&expected.risk_level),
            text(&actual.risk_level),
            expected.risk_level == actual.risk_level,
        ),
        (
            "urgency_ratio",
            expected.urgency_ratio.to_string(),
            actual.urgency_ratio.to_string(),
            four_decimal_places(expected.urgency_ratio)
                == four_decimal_places(actual.urgency_ratio),
        ),
        (
            "migration_time_years",
            expected.migration_time_years.to_string(),
            actual.migration_time_years.to_string(),
            expected.migration_time_years.to_bits() == actual.migration_time_years.to_bits(),
        ),
        (
            "shelf_life_years",
            expected.shelf_life_years.to_string(),
            actual.shelf_life_years.to_string(),
            expected.shelf_life_years.to_bits() == actual.shelf_life_years.to_bits(),
        ),
        (
            "threat_horizon_years",
            expected.threat_horizon_years.to_string(),
            actual.threat_horizon_years.to_string(),
            expected.threat_horizon_years.to_bits() == actual.threat_horizon_years.to_bits(),
        ),
        (
            "recommended_algorithm",
            text(&expected.recommended_algorithm),
            text(&actual.recommended_algorithm),
            expected.recommended_algorithm == actual.recommended_algorithm,
        ),
    ];

    fields
        .into_iter()
        .filter(|(_, _, _, equal)| !equal)
        .map(|(field, expected, actual, _)| FieldDiff {
            field,
            expected,
            actual,
        })
        .collect()
}

fn run_fixture(name: &str, allowlist: &[AllowEntry]) -> FixtureTally {
    let expected = load_golden(name);
    let actual = actual_rows(name);
    let mut tally = FixtureTally {
        fixture: name.to_owned(),
        legacy: expected.len(),
        orion: actual.len(),
        mismatches: 0,
        allowlisted: 0,
        differences: Vec::new(),
    };

    for pair in pair_rows(expected, actual) {
        match pair {
            Pair::Both(expected, actual) => {
                for difference in compare_rows(&expected, &actual) {
                    tally.record(
                        name,
                        Difference {
                            path: expected.path.clone(),
                            line: expected.line,
                            field: difference.field,
                            expected: difference.expected,
                            actual: difference.actual,
                        },
                        allowlist,
                    );
                }
            }
            Pair::Missing(expected) => tally.record(
                name,
                Difference {
                    path: expected.path,
                    line: expected.line,
                    field: "presence",
                    expected: "present".to_owned(),
                    actual: "absent".to_owned(),
                },
                allowlist,
            ),
            Pair::Extra(actual) => tally.record(
                name,
                Difference {
                    path: actual.path,
                    line: actual.line,
                    field: "presence",
                    expected: "absent".to_owned(),
                    actual: "present".to_owned(),
                },
                allowlist,
            ),
        }
    }

    tally
}

fn write_report(tallies: &[FixtureTally]) {
    let Some(path) = std::env::var_os("ORION_PARITY_REPORT") else {
        return;
    };
    let path = PathBuf::from(path);

    let mut report = String::from("fixture\tlegacy\torion\tmismatches\tallowlisted\n");
    for tally in tallies {
        report.push_str(&format!(
            "{}\t{}\t{}\t{}\t{}\n",
            tally.fixture, tally.legacy, tally.orion, tally.mismatches, tally.allowlisted
        ));
    }

    fs::write(&path, report).unwrap_or_else(|error| {
        panic!("cannot write parity report {}: {error}", path.display());
    });
}

fn failure_message(tallies: &[FixtureTally]) -> String {
    let mut message = String::from("legacy parity mismatches:\n");
    for tally in tallies {
        if tally.mismatches == 0 {
            continue;
        }
        message.push_str(&format!(
            "\n{} (legacy {}, orion {}, {} mismatch(es), {} allowlisted):\n",
            tally.fixture, tally.legacy, tally.orion, tally.mismatches, tally.allowlisted
        ));
        for difference in &tally.differences {
            message.push_str(&format!(
                "  {}:{} field {}: expected {:?}, actual {:?}\n",
                difference.path,
                difference.line,
                difference.field,
                difference.expected,
                difference.actual
            ));
        }
    }
    message.push_str(
        "\nNo allowlist entry matched these differences. Review each one; only a \
         human may add an entry to tests/parity-allowlist.toml.\n",
    );
    message
}

#[test]
fn every_fixture_matches_the_legacy_golden_end_to_end() {
    let allowlist = load_allowlist();
    let names = fixture_names();
    assert!(
        !names.is_empty(),
        "no tests/golden/*.findings.json fixtures were found"
    );

    let tallies: Vec<FixtureTally> = names
        .iter()
        .map(|name| run_fixture(name, &allowlist))
        .collect();
    write_report(&tallies);

    let failed = tallies.iter().any(|tally| tally.mismatches > 0);
    assert!(!failed, "{}", failure_message(&tallies));
}
