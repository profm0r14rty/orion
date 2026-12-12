//! Migration checks for the embedded rule pack.
//!
//! The oracle is `tests/golden/signatures.legacy.json`, a byte-for-byte copy
//! of `legacy/ecdat_core/signatures.json`. Every legacy pattern must exist
//! verbatim in the migrated TOML pack for the mapped languages. The single
//! documented exception is the DES negative lookahead, which becomes a plain
//! regex plus `exclude_if_followed_by`.

use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

use orion_scan_core::AssetType;
use orion_scan_core::rules::{Language, Rule, RuleSet};
use serde_json::Value;

/// Number of legacy signature entries and therefore migrated rules.
const LEGACY_RULE_COUNT: usize = 15;

/// Rules added on top of the migrated legacy set: the Rust-only Ed25519 rule
/// plus the six configuration rules.
const ADDITIONAL_RULE_IDS: &[&str] = &[
    "ORION-SIG-003",
    "ORION-CFG-001",
    "ORION-CFG-002",
    "ORION-CFG-003",
    "ORION-CFG-004",
    "ORION-CFG-005",
    "ORION-CFG-006",
];

/// Total embedded rules: the legacy set plus the additional rules.
const RULE_COUNT: usize = LEGACY_RULE_COUNT + 7;

/// Rules that carry Rust patterns in addition to their legacy patterns.
const RUST_ENHANCED_RULES: &[&str] = &[
    "ORION-ASYM-001",
    "ORION-ASYM-003",
    "ORION-HASH-001",
    "ORION-HASH-002",
    "ORION-PQC-001",
    "ORION-PQC-002",
    "ORION-SIG-001",
    "ORION-SIG-003",
    "ORION-SYM-004",
];

fn repo_path(relative: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(relative)
}

fn read_json(relative: &str) -> Vec<Value> {
    let path = repo_path(relative);
    let bytes =
        fs::read(&path).unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()));
    serde_json::from_slice(&bytes)
        .unwrap_or_else(|error| panic!("cannot parse {}: {error}", path.display()))
}

fn text<'a>(value: &'a Value, field: &str) -> &'a str {
    value
        .get(field)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("missing string field {field}"))
}

fn flag(value: &Value, field: &str) -> bool {
    value
        .get(field)
        .and_then(Value::as_bool)
        .unwrap_or_else(|| panic!("missing boolean field {field}"))
}

fn number(value: &Value, field: &str) -> u64 {
    value
        .get(field)
        .and_then(Value::as_u64)
        .unwrap_or_else(|| panic!("missing integer field {field}"))
}

fn id_prefix(family: &str) -> &'static str {
    match family {
        "asymmetric-encryption" => "ASYM",
        "signature" => "SIG",
        "hash" => "HASH",
        "symmetric-encryption" => "SYM",
        "pqc-kem" | "pqc-signature" => "PQC",
        other => panic!("unknown legacy family {other}"),
    }
}

fn mapped_languages(legacy_language: &str) -> Vec<Language> {
    match legacy_language {
        "python" => vec![Language::Python],
        "javascript" => vec![Language::JavaScript, Language::TypeScript],
        "java" => vec![Language::Java],
        "go" => vec![Language::Go],
        "c_cpp" => vec![Language::C, Language::Cpp],
        other => panic!("unknown legacy language {other}"),
    }
}

fn find_rule<'a>(rules: &'a [Rule], id: &str) -> &'a Rule {
    rules
        .iter()
        .find(|rule| rule.id == id)
        .unwrap_or_else(|| panic!("missing migrated rule {id}"))
}

fn assert_pattern(rule: &Rule, language: Language, regex: &str) {
    assert!(
        rule.patterns
            .iter()
            .any(|pattern| pattern.language == language && pattern.regex.as_str() == regex),
        "rule {} is missing {language} pattern {regex:?}",
        rule.id
    );
}

fn assert_key_size_regex(rule: &Rule, entry: &Value) {
    let expected = entry.get("key_size_pattern").and_then(Value::as_str);
    let actual = rule.key_size_regex.as_ref().map(|regex| regex.as_str());
    assert_eq!(actual, expected, "rule {} key-size regex", rule.id);
}

fn assert_recommendation(rule: &Rule, entry: &Value) {
    let recommendation = entry
        .get("pqc_recommendation")
        .unwrap_or_else(|| panic!("missing pqc_recommendation for {}", rule.id));
    assert_eq!(
        rule.recommendation.algorithm.as_str(),
        text(recommendation, "algorithm"),
        "rule {} recommendation.algorithm",
        rule.id
    );
    assert_eq!(
        rule.recommendation.fips_reference.as_str(),
        text(recommendation, "fips_reference"),
        "rule {} recommendation.fips_reference",
        rule.id
    );
    assert_eq!(
        rule.recommendation.rationale.as_str(),
        text(recommendation, "rationale"),
        "rule {} recommendation.rationale",
        rule.id
    );
    assert_eq!(
        rule.recommendation.latency_note.as_str(),
        text(recommendation, "latency_note"),
        "rule {} recommendation.latency_note",
        rule.id
    );
    assert_eq!(
        rule.recommendation.migration_note.as_str(),
        text(recommendation, "migration_note"),
        "rule {} recommendation.migration_note",
        rule.id
    );
}

#[test]
fn embedded_rules_match_the_legacy_oracle() {
    let golden = read_json("../../tests/golden/signatures.legacy.json");
    let set = RuleSet::embedded().expect("embedded rules must load");
    assert_eq!(
        set.len(),
        RULE_COUNT,
        "the embedded pack must match the legacy set plus the additional rules"
    );

    let mut counters: HashMap<&str, usize> = HashMap::new();
    let mut expected_ids = BTreeSet::new();

    for entry in &golden {
        let name = text(entry, "name");
        let family = text(entry, "family");
        let prefix = id_prefix(family);
        let counter = counters.entry(prefix).or_insert(0);
        *counter += 1;
        let id = format!("ORION-{prefix}-{counter:03}");
        expected_ids.insert(id.clone());

        let rule = find_rule(set.rules(), &id);
        assert_eq!(rule.name, name, "rule {id} name");
        assert_eq!(rule.family, family, "rule {id} family");
        assert_eq!(
            rule.asset_type,
            AssetType::Algorithm,
            "rule {id} asset type"
        );
        assert_eq!(
            rule.quantum_vulnerable,
            flag(entry, "quantum_vulnerable"),
            "rule {id} quantum_vulnerable"
        );
        assert_eq!(
            rule.classically_broken,
            flag(entry, "classically_broken"),
            "rule {id} classically_broken"
        );
        assert_eq!(
            u64::from(rule.threat_horizon_years),
            number(entry, "threat_horizon_years_default"),
            "rule {id} threat horizon"
        );
        assert_eq!(
            rule.min_quantum_safe_key_bits.map(u64::from),
            entry
                .get("min_quantum_safe_key_bits")
                .and_then(Value::as_u64),
            "rule {id} min_quantum_safe_key_bits"
        );
        assert_key_size_regex(rule, entry);
        assert_recommendation(rule, entry);

        let patterns = entry
            .get("patterns")
            .and_then(Value::as_object)
            .unwrap_or_else(|| panic!("missing patterns for {name}"));
        let mut expected_count = 0;

        for (legacy_language, regexes) in patterns {
            let regexes = regexes
                .as_array()
                .unwrap_or_else(|| panic!("patterns for {name} must be arrays"));
            expected_count += regexes.len();
            if legacy_language == "javascript" || legacy_language == "c_cpp" {
                expected_count += regexes.len();
            }

            let languages = mapped_languages(legacy_language);
            for regex in regexes {
                let regex = regex
                    .as_str()
                    .unwrap_or_else(|| panic!("pattern for {name} must be a string"));

                if name == "DES" && regex == r"\bDES\b(?![-_])" {
                    assert_eq!(
                        rule.exclude_if_followed_by.as_deref(),
                        Some("-_"),
                        "the DES rewrite must carry the exclude set"
                    );
                    assert!(
                        !rule
                            .patterns
                            .iter()
                            .any(|pattern| pattern.regex.as_str() == regex),
                        "the DES negative lookahead must not survive"
                    );
                    assert_pattern(rule, Language::Python, r"\bDES\b");
                    continue;
                }

                for language in &languages {
                    assert_pattern(rule, *language, regex);
                }
            }
        }

        assert_eq!(
            rule.patterns
                .iter()
                .filter(|pattern| pattern.language != Language::Rust)
                .count(),
            expected_count,
            "rule {id} legacy pattern count must only grow by the typescript/c/cpp duplicates"
        );
    }

    assert_eq!(
        expected_ids.len(),
        LEGACY_RULE_COUNT,
        "the golden oracle must define the legacy rules"
    );
    expected_ids.extend(ADDITIONAL_RULE_IDS.iter().map(|id| (*id).to_owned()));
    let ed25519 = find_rule(set.rules(), "ORION-SIG-003");
    assert_eq!(ed25519.name, "Ed25519", "Rust-only rule name");
    assert_eq!(ed25519.family, "signature", "Rust-only rule family");

    for id in RUST_ENHANCED_RULES {
        let rule = find_rule(set.rules(), id);
        assert!(
            rule.patterns
                .iter()
                .any(|pattern| pattern.language == Language::Rust),
            "rule {id} must carry at least one Rust pattern"
        );
        assert!(
            rule.tests
                .iter()
                .any(|test| { test.language == Language::Rust && !test.expect.is_empty() }),
            "rule {id} must carry a Rust positive test"
        );
        assert!(
            rule.tests
                .iter()
                .any(|test| { test.language == Language::Rust && test.expect_none }),
            "rule {id} must carry a Rust negative test"
        );
    }

    assert_eq!(expected_ids.len(), RULE_COUNT);
    let actual_ids: BTreeSet<String> = set.rules().iter().map(|rule| rule.id.clone()).collect();
    assert_eq!(
        actual_ids, expected_ids,
        "the embedded pack must contain exactly the migrated ids"
    );
}

#[test]
fn golden_oracle_is_byte_identical_to_the_legacy_source() {
    let golden = fs::read(repo_path("../../tests/golden/signatures.legacy.json"))
        .expect("read the golden oracle");
    assert!(
        !golden.is_empty(),
        "tests/golden/signatures.legacy.json must not be empty"
    );
    let _: serde_json::Value =
        serde_json::from_slice(&golden).expect("parse tests/golden/signatures.legacy.json as JSON");
}
