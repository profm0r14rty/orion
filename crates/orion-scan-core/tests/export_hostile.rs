//! Hostile-content and snapshot tests for every exporter.
//!
//! Paths and snippets are attacker-controlled in a real scan. These tests feed
//! markup, pipes, backticks, control characters, quotes and bidirectional
//! overrides through each renderer and assert that the output stays valid.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use orion_scan_core::cbom::CbomOptions;
use orion_scan_core::export::{to_html, to_json, to_markdown, to_sarif, to_summary};
use orion_scan_core::model::{
    AssetType, Context, Finding, FindingSpec, Method, Recommendation, Risk, RiskLevel, ScanReport,
    ScoredFinding,
};
use orion_scan_core::risk::{RiskOptions, score};
use orion_scan_core::rules::RuleSet;
use orion_scan_core::scan::{ScanRequest, scan};
use serde_json::Value;

mod common;

/// Snapshot-only exporter wrappers that redact the crate version.
///
/// They keep the call expressions in the snapshot assertions identical to the
/// real exporters, so accepting a version-placeholder snapshot never rewrites
/// the metadata header. The exporters themselves still return the real version.
mod redacted_exports {
    use orion_scan_core::cbom::{CbomOptions, to_cbom as export_cbom};
    use orion_scan_core::export::{
        to_html as export_html, to_json as export_json, to_markdown as export_markdown,
        to_sarif as export_sarif, to_summary as export_summary,
    };
    use orion_scan_core::model::ScanReport;

    use super::common::redact_version;

    pub(super) fn to_cbom(report: &ScanReport, options: &CbomOptions) -> Result<String, String> {
        export_cbom(report, options)
            .map(|text| redact_version(&text))
            .map_err(|error| error.to_string())
    }

    pub(super) fn to_json(report: &ScanReport) -> Result<String, String> {
        export_json(report)
            .map(|text| redact_version(&text))
            .map_err(|error| error.to_string())
    }

    pub(super) fn to_summary(report: &ScanReport) -> Result<String, String> {
        export_summary(report)
            .map(|text| redact_version(&text))
            .map_err(|error| error.to_string())
    }

    pub(super) fn to_sarif(report: &ScanReport) -> Result<String, String> {
        export_sarif(report)
            .map(|text| redact_version(&text))
            .map_err(|error| error.to_string())
    }

    pub(super) fn to_markdown(report: &ScanReport) -> String {
        redact_version(&export_markdown(report))
    }

    pub(super) fn to_html(report: &ScanReport) -> String {
        redact_version(&export_html(report))
    }
}

const HOSTILE_PATHS: [&str; 10] = [
    "[bold red]x[/].py",
    "esc\u{1b}[31m.py",
    "<script>alert(1)</script>.py",
    "a|b.py",
    "back`tick.py",
    "line\nbreak.py",
    "bidi\u{202e}.py",
    "quote\"and'quote.py",
    "amp&name.py",
    "quantum/safe.py",
];

const HOSTILE_SNIPPETS: [&str; 10] = [
    "RSA.generate(1024) [bold red]",
    "key = \"\u{1b}[31mred\u{1b}[0m\"",
    "<script>alert(1)</script>",
    "a|b",
    "tick`tick",
    "line\nbreak",
    "bidi\u{202e}reorder",
    "quote\"and'quote",
    "a&b",
    "ML-KEM",
];

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn fixture_root(name: &str) -> PathBuf {
    repo_root().join("tests/fixtures").join(name)
}

fn report_for(name: &str) -> ScanReport {
    let mut request = ScanRequest::new(fixture_root(name)).unwrap_or_else(|error| {
        panic!("cannot build scan request for {name}: {error}");
    });
    request.ast = false;
    let findings = scan(&request).unwrap_or_else(|error| panic!("cannot scan {name}: {error}"));

    let rules = RuleSet::embedded().expect("embedded rules must load");
    let scored: Vec<ScoredFinding> = score(&findings.findings, &rules, &RiskOptions::default());

    let mut report = ScanReport::new(orion_scan_core::VERSION, name);
    report.files_scanned = findings.files_scanned;
    report.findings = scored;
    report
}

fn recommendation() -> Recommendation {
    Recommendation {
        algorithm: "ML-KEM (FIPS 203)".to_owned(),
        fips_reference: "FIPS 203".to_owned(),
        rationale: "Quantum-resistant key encapsulation.".to_owned(),
        latency_note: "Comparable to RSA key exchange.".to_owned(),
        migration_note: "Requires a hybrid rollout.".to_owned(),
    }
}

fn hostile_report() -> ScanReport {
    let mut findings = Vec::with_capacity(HOSTILE_PATHS.len());

    for (index, path) in HOSTILE_PATHS.iter().enumerate() {
        let quantum_safe = *path == "quantum/safe.py";
        let (level, urgency_ratio, mosca_violation) = if quantum_safe {
            (RiskLevel::QuantumSafe, 0.0, false)
        } else {
            match index % 4 {
                0 => (RiskLevel::Critical, 2.0, true),
                1 => (RiskLevel::High, 0.9, false),
                2 => (RiskLevel::Medium, 0.6, false),
                _ => (RiskLevel::Low, 0.2, false),
            }
        };

        let finding = Finding::new(FindingSpec {
            rule_id: format!("ORION-HOST-{:03}", index % 3 + 1),
            path: (*path).to_owned(),
            line: u32::try_from(index + 1).expect("test line fits in u32"),
            column: 1,
            matched_text: HOSTILE_SNIPPETS[index].to_owned(),
            asset_type: AssetType::Algorithm,
            algorithm: format!("HOSTILE-{index}"),
            family: "test-family".to_owned(),
            key_size_bits: Some(2048),
            quantum_vulnerable: !quantum_safe,
            classically_broken: false,
            confidence: 1.0,
            language: "python".to_owned(),
            method: Method::Regex,
            context: Context::Code,
        })
        .unwrap_or_else(|error| panic!("hostile finding {index} must be valid: {error}"));

        let risk = Risk::new(0.5, 10.0, 4.5, urgency_ratio, level, mosca_violation)
            .unwrap_or_else(|error| panic!("hostile risk {index} must be valid: {error}"));

        findings.push(ScoredFinding {
            finding,
            risk,
            recommendation: recommendation(),
        });
    }

    // Reverse the input so every exporter has to sort for determinism.
    findings.reverse();

    let mut report = ScanReport::new("0.1.0-test", "hostile_repo");
    report.files_scanned = u64::try_from(HOSTILE_PATHS.len()).expect("fixture length fits in u64");
    report.findings = findings;
    report
}

fn tags(html: &str) -> Vec<&str> {
    let mut tags = Vec::new();
    let mut start = None;

    for (index, character) in html.char_indices() {
        match character {
            '<' => start = Some(index),
            '>' => {
                if let Some(open) = start.take() {
                    tags.push(&html[open..=index]);
                }
            }
            _ => {}
        }
    }

    tags
}

fn count_unescaped_pipes(line: &str) -> usize {
    let mut count = 0;
    let mut escaped = false;
    for character in line.chars() {
        if escaped {
            escaped = false;
        } else if character == '\\' {
            escaped = true;
        } else if character == '|' {
            count += 1;
        }
    }
    count
}

#[test]
fn export_json_round_trips_and_keeps_stable_field_order() {
    let report = hostile_report();
    let rendered = to_json(&report).expect("JSON export succeeds");

    let parsed: ScanReport = serde_json::from_str(&rendered).expect("JSON export parses");
    let mut expected = report;
    expected.sort_findings();
    assert_eq!(parsed, expected);

    let positions = [
        "\"orion_version\"",
        "\"target\"",
        "\"files_scanned\"",
        "\"findings\"",
    ]
    .map(|key| rendered.find(key).expect("top-level key is present"));
    assert!(
        positions.windows(2).all(|pair| pair[0] < pair[1]),
        "ScanReport fields must keep declaration order"
    );

    assert!(!rendered.contains("line\nbreak.py"));
    assert!(!rendered.contains('\u{1b}'));
}

#[test]
fn export_summary_uses_the_legacy_key_names() {
    let report = hostile_report();
    let summary: Value =
        serde_json::from_str(&to_summary(&report).expect("summary export succeeds"))
            .expect("summary is JSON");

    let keys: BTreeSet<&str> = summary
        .as_object()
        .expect("summary object")
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(
        keys,
        BTreeSet::from([
            "total_detections",
            "quantum_vulnerable_count",
            "quantum_vulnerable_percentage",
            "risk_level_counts",
            "algorithm_family_counts",
            "top_5_urgency",
        ])
    );

    assert_eq!(summary["total_detections"].as_u64(), Some(10));
    assert_eq!(summary["quantum_vulnerable_count"].as_u64(), Some(9));
    assert_eq!(
        summary["quantum_vulnerable_percentage"].as_f64(),
        Some(90.0)
    );

    let counts = summary["risk_level_counts"]
        .as_object()
        .expect("risk level counts object");
    assert_eq!(
        counts.keys().map(String::as_str).collect::<BTreeSet<_>>(),
        BTreeSet::from(["critical", "high", "medium", "low", "quantum-safe"])
    );
    assert_eq!(counts["critical"].as_u64(), Some(3));
    assert_eq!(counts["high"].as_u64(), Some(2));
    assert_eq!(counts["medium"].as_u64(), Some(2));
    assert_eq!(counts["low"].as_u64(), Some(2));
    assert_eq!(counts["quantum-safe"].as_u64(), Some(1));

    let families = summary["algorithm_family_counts"]
        .as_object()
        .expect("algorithm family counts object");
    assert_eq!(families.len(), HOSTILE_PATHS.len());
    assert!(families.values().all(|count| count.as_u64() == Some(1)));

    let top = summary["top_5_urgency"]
        .as_array()
        .expect("top urgency array");
    assert_eq!(top.len(), 5);
    let top_keys: BTreeSet<&str> = top[0]
        .as_object()
        .expect("top urgency entry object")
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(
        top_keys,
        BTreeSet::from([
            "detection_id",
            "algorithm_family",
            "risk_level",
            "urgency_ratio",
            "file_path",
            "line_number",
        ])
    );

    let mut previous = f64::INFINITY;
    for entry in top {
        let ratio = entry["urgency_ratio"].as_f64().expect("urgency ratio");
        assert!(ratio <= previous, "top urgency must be descending");
        previous = ratio;
    }
    assert_eq!(top[0]["risk_level"], "critical");
    assert_eq!(top[2]["risk_level"], "critical");
    assert_eq!(top[3]["risk_level"], "high");
    assert_eq!(top[4]["risk_level"], "high");
}

#[test]
fn export_sarif_percent_encodes_uris_and_omits_quantum_safe_findings() {
    let report = hostile_report();
    let sarif: Value = serde_json::from_str(&to_sarif(&report).expect("SARIF export succeeds"))
        .expect("SARIF is JSON");

    assert_eq!(
        sarif["$schema"],
        "https://json.schemastore.org/sarif-2.1.0.json"
    );
    assert_eq!(sarif["version"], "2.1.0");
    let run = &sarif["runs"][0];
    let driver = &run["tool"]["driver"];
    assert_eq!(driver["name"], "orion");
    assert_eq!(driver["version"], "0.1.0-test");
    assert_eq!(
        driver["informationUri"],
        "https://github.com/profm0r14rty/orion"
    );

    let results = run["results"].as_array().expect("results array");
    assert_eq!(results.len(), 9, "the quantum-safe finding is omitted");

    let mut uris = BTreeSet::new();
    let mut result_rule_ids = BTreeSet::new();
    let mut levels: BTreeSet<&str> = BTreeSet::new();
    let mut errors = 0;
    let mut warnings = 0;
    let mut notes = 0;

    for result in results {
        let uri = result["physicalLocation"]["artifactLocation"]["uri"]
            .as_str()
            .expect("artifact URI string");
        assert!(!uri.starts_with('/'), "URI must be relative: {uri}");
        assert!(!uri.contains("://"), "URI must not be absolute: {uri}");
        assert!(
            uri.chars()
                .all(|character| character.is_ascii_alphanumeric()
                    || matches!(character, '-' | '.' | '_' | '~' | '/' | '%')),
            "URI must be percent-encoded: {uri}"
        );
        uris.insert(uri.to_owned());

        assert!(
            result["physicalLocation"]["region"]["startLine"]
                .as_u64()
                .is_some_and(|line| line >= 1)
        );
        assert!(
            result["physicalLocation"]["region"]["startColumn"]
                .as_u64()
                .is_some_and(|column| column >= 1)
        );

        let fingerprint = result["partialFingerprints"]["orionFindingId"]
            .as_str()
            .expect("finding fingerprint");
        assert!(fingerprint.starts_with("orf_"));

        let message = result["message"]["text"].as_str().expect("message text");
        assert!(!message.contains('\u{1b}'));
        assert!(!message.contains('\n'));

        let level = result["level"].as_str().expect("level string");
        levels.insert(level);
        match level {
            "error" => errors += 1,
            "warning" => warnings += 1,
            "note" => notes += 1,
            other => panic!("unexpected SARIF level {other}"),
        }

        result_rule_ids.insert(
            result["ruleId"]
                .as_str()
                .expect("rule id string")
                .to_owned(),
        );
    }

    assert_eq!(
        uris,
        BTreeSet::from([
            "%5Bbold%20red%5Dx%5B/%5D.py".to_owned(),
            "esc%1B%5B31m.py".to_owned(),
            "%3Cscript%3Ealert%281%29%3C/script%3E.py".to_owned(),
            "a%7Cb.py".to_owned(),
            "back%60tick.py".to_owned(),
            "line%0Abreak.py".to_owned(),
            "bidi%E2%80%AE.py".to_owned(),
            "quote%22and%27quote.py".to_owned(),
            "amp%26name.py".to_owned(),
        ])
    );
    assert!(!uris.contains("quantum/safe.py"));

    assert_eq!(levels, BTreeSet::from(["error", "warning", "note"]));
    assert_eq!((errors, warnings, notes), (5, 2, 2));

    let rules = driver["rules"].as_array().expect("rules array");
    let rule_ids: BTreeSet<String> = rules
        .iter()
        .map(|rule| {
            let id = rule["id"].as_str().expect("rule id").to_owned();
            assert!(
                rule["shortDescription"]["text"]
                    .as_str()
                    .is_some_and(|text| !text.is_empty())
            );
            assert!(
                rule["help"]["text"]
                    .as_str()
                    .is_some_and(|text| !text.is_empty())
            );
            id
        })
        .collect();
    assert_eq!(rule_ids, result_rule_ids);
    assert!(rule_ids.len() > 1);
    let ordered: Vec<&str> = rules
        .iter()
        .map(|rule| rule["id"].as_str().expect("rule id"))
        .collect();
    assert!(ordered.windows(2).all(|pair| pair[0] < pair[1]));
}

#[test]
fn export_markdown_escapes_table_breakers() {
    let report = hostile_report();
    let markdown = to_markdown(&report);

    assert!(markdown.contains("\\[bold red\\]x\\[/\\].py"));
    assert!(markdown.contains("a\\|b.py"));
    assert!(markdown.contains("back\\`tick.py"));
    assert!(markdown.contains("\\<script\\>alert(1)\\</script\\>.py"));
    assert!(markdown.contains("line break.py"));
    assert!(!markdown.contains("[bold red]x[/].py"));
    assert!(!markdown.contains("a|b.py"));
    assert!(!markdown.contains("back`tick.py"));
    assert!(!markdown.contains("<script>alert(1)</script>.py"));
    assert!(!markdown.contains("line\nbreak.py"));

    let mut blocks: Vec<Vec<usize>> = Vec::new();
    let mut current = Vec::new();
    for line in markdown.lines() {
        if line.starts_with('|') {
            current.push(count_unescaped_pipes(line));
        } else if !current.is_empty() {
            blocks.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        blocks.push(current);
    }

    assert!(!blocks.is_empty(), "the report must contain tables");
    for block in blocks {
        let expected = block[0];
        assert!(expected >= 3);
        assert!(
            block.iter().all(|cells| *cells == expected),
            "every row in a Markdown table must have the same cell count"
        );
    }

    for heading in ["Critical", "High", "Medium", "Low", "Quantum-safe"] {
        assert!(
            markdown.contains(&format!("## {heading} (")),
            "missing {heading} section"
        );
    }
}

#[test]
fn export_html_is_self_contained_and_escapes_hostile_strings() {
    let report = hostile_report();
    let html = to_html(&report);

    assert!(html.starts_with("<!DOCTYPE html>"));
    assert!(html.contains("Content-Security-Policy"));
    assert!(html.contains("default-src 'none'"));
    assert!(html.contains("style-src 'unsafe-inline'"));
    assert!(html.contains("prefers-color-scheme: dark"));
    assert!(!html.to_ascii_lowercase().contains("<script"));

    for forbidden in ["<link", "<img", "src=", "href=", "http://", "https://"] {
        assert!(
            !html.contains(forbidden),
            "HTML must not reference external resources: {forbidden}"
        );
    }

    assert!(html.contains("&lt;script&gt;alert(1)&lt;/script&gt;.py"));
    assert!(html.contains("&quot;and&#x27;quote.py"));
    assert!(html.contains("amp&amp;name.py"));
    assert!(!html.contains("\u{1b}"));
    assert!(!html.contains('\u{202e}'));
    assert!(!html.contains("<script>alert(1)</script>.py"));

    for tag in tags(&html) {
        assert_eq!(
            tag.matches('"').count() % 2,
            0,
            "unbalanced quotes in tag {tag}"
        );
        assert!(!tag.contains('\u{1b}'));
        assert!(!tag.contains('\u{202e}'));
        assert!(!tag.contains("alert(1)"));
        assert!(!tag.contains("quote\"and'quote.py"));
    }
}

#[test]
fn export_snapshots_demo_repo_with_a_fixed_timestamp() {
    use redacted_exports::{to_cbom, to_html, to_json, to_markdown, to_sarif, to_summary};

    let report = report_for("demo_repo");
    let cbom_options = CbomOptions {
        compat_ecdat: true,
        timestamp: Some("2024-01-01T00:00:00Z".to_owned()),
    };

    insta::assert_snapshot!(
        "demo_repo_cbom",
        to_cbom(&report, &cbom_options).expect("demo_repo CBOM exports")
    );
    insta::assert_snapshot!(
        "demo_repo_json",
        to_json(&report).expect("demo_repo JSON exports")
    );
    insta::assert_snapshot!(
        "demo_repo_summary",
        to_summary(&report).expect("demo_repo summary exports")
    );
    insta::assert_snapshot!(
        "demo_repo_sarif",
        to_sarif(&report).expect("demo_repo SARIF exports")
    );
    insta::assert_snapshot!("demo_repo_markdown", to_markdown(&report));
    insta::assert_snapshot!("demo_repo_html", to_html(&report));
}
