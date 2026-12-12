//! Engine parity checks.
//!
//! Two independent oracles guard the Aho-Corasick prefilter:
//!
//! 1. A proptest compares `scan_text` (prefiltered) with a brute-force oracle
//!    that runs every regex on every line, on random text assembled from rule
//!    needle fragments.
//! 2. The `demo_repo` fixture is compared against the legacy golden findings.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use orion_scan_core::AssetType;
use orion_scan_core::engine::{Prefilter, extract_key_size, scan_text};
use orion_scan_core::lang::Language;
use orion_scan_core::model::{Context, Finding, FindingSpec, Method};
use orion_scan_core::rules::{Pattern, Rule, RuleSet};
use proptest::prelude::*;
use regex::Regex;
use serde::Deserialize;

const API_CALL_PATTERN: &str = r"\w+\s*\(";
const MAX_MATCHED_TEXT_CHARS: usize = 200;

fn rule_set() -> RuleSet {
    RuleSet::embedded().expect("embedded rules must load")
}

fn api_call_regex() -> &'static Regex {
    static API_CALL_RE: OnceLock<Regex> = OnceLock::new();
    API_CALL_RE.get_or_init(|| Regex::new(API_CALL_PATTERN).expect("API call regex"))
}

fn trim_matched_text(text: &str) -> &str {
    text.char_indices()
        .nth(MAX_MATCHED_TEXT_CHARS)
        .map_or(text, |(index, _)| &text[..index])
}

fn column_of(line: &str, byte_index: usize) -> u32 {
    let prefix = line
        .get(..byte_index)
        .expect("match start is on a char boundary");
    u32::try_from(prefix.chars().count().saturating_add(1)).expect("fixture line fits in u32")
}

fn confidence(pattern: &Pattern, matched_text: &str) -> f32 {
    pattern.confidence.unwrap_or_else(|| {
        if api_call_regex().is_match(matched_text) {
            1.0
        } else {
            0.6
        }
    })
}

fn is_excluded(line: &str, match_end: usize, exclusions: Option<&str>) -> bool {
    let Some(exclusions) = exclusions else {
        return false;
    };
    line.get(match_end..)
        .and_then(|rest| rest.chars().next())
        .is_some_and(|next| exclusions.contains(next))
}

#[derive(Debug, Clone)]
struct RawMatch {
    line: u32,
    column: u32,
    matched_text: String,
    key_size_bits: Option<u32>,
    confidence: f32,
}

fn brute_force(rule_set: &RuleSet, rel_path: &str, language: Language, text: &str) -> Vec<Finding> {
    let lines: Vec<&str> = text
        .split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
        .collect();
    let mut findings = Vec::new();

    for rule in rule_set.rules() {
        let key_sizes: Vec<Option<u32>> = lines
            .iter()
            .map(|line| extract_key_size(rule.key_size_regex.as_ref(), line))
            .collect();
        let mut raw_matches = Vec::new();

        for pattern in &rule.patterns {
            if pattern.language != language {
                continue;
            }
            for (index, line) in lines.iter().enumerate() {
                for matched in pattern.regex.find_iter(line) {
                    if is_excluded(line, matched.end(), rule.exclude_if_followed_by.as_deref()) {
                        continue;
                    }
                    raw_matches.push(RawMatch {
                        line: u32::try_from(index + 1).expect("test line fits in u32"),
                        column: column_of(line, matched.start()),
                        matched_text: trim_matched_text(matched.as_str()).to_owned(),
                        key_size_bits: key_sizes[index],
                        confidence: confidence(pattern, matched.as_str()),
                    });
                }
            }
        }

        for raw in dedupe(raw_matches) {
            findings.push(build_finding(rule, rel_path, language, raw));
        }
    }

    findings
}

fn dedupe(raw_matches: Vec<RawMatch>) -> Vec<RawMatch> {
    // Insertion order preserves the first-seen line order.
    let mut best: Vec<(u32, RawMatch)> = Vec::new();

    for candidate in raw_matches {
        if let Some((_, current)) = best.iter_mut().find(|(line, _)| *line == candidate.line) {
            let better = candidate.confidence > current.confidence
                || (candidate.confidence == current.confidence
                    && candidate.matched_text.chars().count()
                        > current.matched_text.chars().count());
            if better {
                *current = candidate;
            }
        } else {
            best.push((candidate.line, candidate));
        }
    }

    best.into_iter().map(|(_, matched)| matched).collect()
}

fn build_finding(rule: &Rule, rel_path: &str, language: Language, raw: RawMatch) -> Finding {
    let quantum_vulnerable = match (rule.min_quantum_safe_key_bits, raw.key_size_bits) {
        (Some(threshold), Some(key_size)) => key_size < threshold,
        _ => rule.quantum_vulnerable,
    };
    Finding::new(FindingSpec {
        rule_id: rule.id.clone(),
        path: rel_path.to_owned(),
        line: raw.line,
        column: raw.column,
        matched_text: raw.matched_text,
        asset_type: rule.asset_type,
        algorithm: rule.name.clone(),
        family: rule.family.clone(),
        key_size_bits: raw.key_size_bits,
        quantum_vulnerable,
        classically_broken: rule.classically_broken,
        confidence: raw.confidence,
        language: language.family_key().to_owned(),
        method: Method::Regex,
        context: Context::Code,
    })
    .expect("oracle findings are valid")
}

const FRAGMENTS: &[&str] = &[
    "rsa",
    "RSA",
    "RSA.generate(1024)",
    "jsencrypt",
    "pkcs1",
    "dh",
    "DiffieHellman",
    "dh.GenerateKey(Group14)",
    "ec",
    "ECDH.generate(",
    "elliptic.P256()",
    "ecdsa",
    "DSA.generate(512)",
    "dss",
    "hashlib.md5(",
    "md5",
    "SHA1",
    "sha-1",
    "sha1.Sum(der)",
    "des",
    "DES-CBC",
    "des-ede3-cbc",
    "3DES",
    "rc4",
    "ARC4",
    "aes",
    "AES-128",
    "AES-256-GCM",
    "aes_192_cbc",
    "ML-KEM",
    "MLKEM768",
    "kyber",
    "ML-DSA",
    "MLDSA65",
    "dilithium",
    "SLH-DSA",
    "SPHINCS+",
    "crypto_sign",
    "crypto_kem",
    "NID_X9_62_prime256v1",
];

const SEPARATORS: &[&str] = &["", " ", "\n", "\r\n", " = ", "\"", "'", "(", ")", "\t", ";"];

const LANGUAGES: &[Language] = &[
    Language::Python,
    Language::JavaScript,
    Language::Java,
    Language::Go,
    Language::C,
];

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prefiltered_scan_equals_brute_force(
        parts in prop::collection::vec(
            (0usize..FRAGMENTS.len(), 0usize..SEPARATORS.len()),
            0..36,
        ),
        language_index in 0usize..LANGUAGES.len(),
    ) {
        let mut text = String::new();
        for (index, (fragment, separator)) in parts.iter().enumerate() {
            if index > 0 {
                text.push_str(SEPARATORS[*separator]);
            }
            text.push_str(FRAGMENTS[*fragment]);
        }

        let set = rule_set();
        let prefilter = Prefilter::build(&set);
        let language = LANGUAGES[language_index];
        let filtered = scan_text(&set, &prefilter, "prop.py", language, &text);
        let brute = brute_force(&set, "prop.py", language, &text);

        prop_assert_eq!(filtered, brute);
    }
}

#[derive(Debug, Deserialize)]
struct GoldenFinding {
    path: String,
    line: u32,
    algorithm_family: String,
    key_size_bits: Option<u32>,
    quantum_vulnerable: bool,
    classically_broken: bool,
    confidence: f64,
    language: String,
}

type FindingKey = (String, u32, String, Option<u32>, bool, bool, u32, String);

fn finding_key(finding: &Finding) -> FindingKey {
    (
        finding.path.clone(),
        finding.line,
        finding.algorithm.clone(),
        finding.key_size_bits,
        finding.quantum_vulnerable,
        finding.classically_broken,
        finding.confidence.to_bits(),
        finding.language.clone(),
    )
}

fn golden_key(finding: &GoldenFinding) -> FindingKey {
    (
        finding.path.clone(),
        finding.line,
        finding.algorithm_family.clone(),
        finding.key_size_bits,
        finding.quantum_vulnerable,
        finding.classically_broken,
        (finding.confidence as f32).to_bits(),
        finding.language.clone(),
    )
}

fn demo_repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/demo_repo")
        .canonicalize()
        .expect("demo_repo fixture must exist")
}

fn collect_files(root: &Path, files: &mut Vec<PathBuf>) {
    let entries = fs::read_dir(root).expect("fixture directory must be readable");
    for entry in entries {
        let path = entry.expect("fixture entry must be readable").path();
        if path.is_dir() {
            collect_files(&path, files);
        } else {
            files.push(path);
        }
    }
}

#[test]
fn demo_repo_matches_the_legacy_golden_findings() {
    let set = rule_set();
    let prefilter = Prefilter::build(&set);
    let root = demo_repo_root();

    let mut files = Vec::new();
    collect_files(&root, &mut files);
    files.sort();

    let mut findings = Vec::new();
    let mut scanned_files = 0_u32;
    for file in &files {
        let Some(language) = Language::from_path(file) else {
            continue;
        };
        let bytes = fs::read(file).expect("fixture file must be readable");
        let text = String::from_utf8_lossy(&bytes);
        let relative = file
            .strip_prefix(&root)
            .expect("fixture file is under the root")
            .to_string_lossy()
            .replace('\\', "/");

        findings.extend(scan_text(&set, &prefilter, &relative, language, &text));
        scanned_files += 1;
    }

    assert_eq!(
        scanned_files, 4,
        "demo_repo has four supported source files"
    );

    let golden: Vec<GoldenFinding> = serde_json::from_str(include_str!(
        "../../../tests/golden/demo_repo.findings.json"
    ))
    .expect("golden findings must parse");

    let mut actual: Vec<FindingKey> = findings.iter().map(finding_key).collect();
    let mut expected: Vec<FindingKey> = golden.iter().map(golden_key).collect();
    actual.sort();
    expected.sort();

    assert_eq!(actual, expected);

    // Phase 5.4 compares risk; the golden also records fields this phase has
    // already produced, so keep a couple of exact spot checks.
    assert!(findings.iter().any(|finding| {
        finding.path == "auth/login.py"
            && finding.line == 21
            && finding.algorithm == "RSA"
            && finding.key_size_bits == Some(1024)
            && finding.confidence == 1.0
    }));
    assert!(findings.iter().any(|finding| {
        finding.path == "utils/hasher.py"
            && finding.line == 10
            && finding.matched_text == "hashlib.md5("
            && finding.confidence == 1.0
    }));

    let asset_types: Vec<AssetType> = findings.iter().map(|finding| finding.asset_type).collect();
    assert!(
        asset_types
            .iter()
            .all(|asset| *asset == AssetType::Algorithm)
    );
}
