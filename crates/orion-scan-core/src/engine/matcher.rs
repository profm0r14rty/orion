//! Port of the legacy `scan_file_content` matcher.
//!
//! Matching stays line by line: content is split on LF, a trailing CR is
//! stripped for regex matching, and line numbers are one-based. For every
//! rule the patterns run in source order and every raw match becomes a
//! candidate. Candidates that resolve to the same line are collapsed, keeping
//! the highest confidence and then the longest matched text.

use std::collections::HashMap;
use std::sync::OnceLock;

use regex::Regex;

use crate::engine::keysize::extract_key_size;
use crate::engine::prefilter::{CandidateLine, Prefilter};
use crate::lang::Language;
use crate::model::{Context, Finding, FindingSpec, MAX_MATCHED_TEXT_CHARS, Method};
use crate::rules::{Pattern, Rule, RuleSet};

/// Confidence for matched text that contains an API-call-like invocation.
const CONFIDENCE_API_CALL: f32 = 1.0;

/// Confidence for looser import-only or bare-keyword matches.
const CONFIDENCE_IMPORT_KEYWORD: f32 = 0.6;

/// Legacy `_API_CALL_RE`: an identifier immediately followed by an opening
/// parenthesis, allowing whitespace between the two.
const API_CALL_PATTERN: &str = r"\w+\s*\(";

/// Scan `text` as `rel_path` in `language`, returning every finding in legacy
/// order.
///
/// The order is: rules in rule-set order, patterns in source order, lines in
/// ascending order. Within one rule and file, candidates on the same line are
/// collapsed and keep their first-seen line position, exactly like
/// `_dedupe_detections`.
#[must_use]
pub fn scan_text(
    rule_set: &RuleSet,
    prefilter: &Prefilter,
    rel_path: &str,
    language: Language,
    text: &str,
) -> Vec<Finding> {
    let candidates = prefilter.candidate_lines(language, text);
    if candidates.is_empty() {
        return Vec::new();
    }

    let mut lines_for_rule: Vec<Vec<&CandidateLine<'_>>> = vec![Vec::new(); rule_set.len()];
    for candidate in &candidates {
        for rule_index in &candidate.rule_indices {
            if let Some(lines) = lines_for_rule.get_mut(*rule_index) {
                lines.push(candidate);
            }
        }
    }

    let mut findings = Vec::new();
    for (rule_index, rule) in rule_set.rules().iter().enumerate() {
        let Some(rule_lines) = lines_for_rule.get(rule_index) else {
            continue;
        };
        if rule_lines.is_empty() {
            continue;
        }
        append_rule_findings(&mut findings, rule, rule_lines, rel_path, language);
    }
    findings
}

fn append_rule_findings(
    findings: &mut Vec<Finding>,
    rule: &Rule,
    lines: &[&CandidateLine<'_>],
    rel_path: &str,
    language: Language,
) {
    let contexts: Vec<(&str, u32, Option<u32>)> = lines
        .iter()
        .map(|candidate| {
            let line = strip_trailing_cr(candidate.line);
            (
                line,
                candidate.line_number,
                extract_key_size(rule.key_size_regex.as_ref(), line),
            )
        })
        .collect();

    let mut raw_matches = Vec::new();
    for pattern in &rule.patterns {
        if pattern.language != language {
            continue;
        }
        collect_pattern_matches(rule, pattern, &contexts, &mut raw_matches);
    }

    for raw in dedupe(raw_matches) {
        let spec = FindingSpec {
            rule_id: rule.id.clone(),
            path: rel_path.to_owned(),
            line: raw.line_number,
            column: raw.column,
            matched_text: raw.matched_text,
            asset_type: rule.asset_type,
            algorithm: rule.name.clone(),
            family: rule.family.clone(),
            key_size_bits: raw.key_size_bits,
            quantum_vulnerable: resolve_quantum_vulnerable(rule, raw.key_size_bits),
            classically_broken: rule.classically_broken,
            confidence: raw.confidence,
            language: language.family_key().to_owned(),
            method: Method::Regex,
            context: Context::Code,
        };
        // The engine only produces valid lines and confidences; an invalid
        // spec would mean an internal invariant broke, not a scan failure.
        if let Ok(finding) = Finding::new(spec) {
            findings.push(finding);
        }
    }
}

fn collect_pattern_matches(
    rule: &Rule,
    pattern: &Pattern,
    contexts: &[(&str, u32, Option<u32>)],
    raw_matches: &mut Vec<RawMatch>,
) {
    for (line, line_number, key_size_bits) in contexts {
        for matched in pattern.regex.find_iter(line) {
            if is_excluded(line, matched.end(), rule.exclude_if_followed_by.as_deref()) {
                continue;
            }
            let matched_text = matched.as_str();
            raw_matches.push(RawMatch {
                line_number: *line_number,
                column: column_of(line, matched.start()),
                matched_text: trim_match(matched_text).to_owned(),
                key_size_bits: *key_size_bits,
                confidence: pattern
                    .confidence
                    .unwrap_or_else(|| compute_confidence(matched_text)),
            });
        }
    }
}

/// A candidate match before same-line deduplication.
#[derive(Debug, Clone)]
struct RawMatch {
    line_number: u32,
    column: u32,
    matched_text: String,
    key_size_bits: Option<u32>,
    confidence: f32,
}

/// Collapse candidates on the same line within one rule and file.
fn dedupe(raw_matches: Vec<RawMatch>) -> Vec<RawMatch> {
    let mut best_by_line: HashMap<u32, RawMatch> = HashMap::new();
    let mut first_seen: Vec<u32> = Vec::new();

    for candidate in raw_matches {
        let line = candidate.line_number;
        if let Some(current) = best_by_line.get_mut(&line) {
            if is_better_match(&candidate, current) {
                *current = candidate;
            }
        } else {
            first_seen.push(line);
            best_by_line.insert(line, candidate);
        }
    }

    first_seen
        .into_iter()
        .filter_map(|line| best_by_line.remove(&line))
        .collect()
}

/// Higher confidence wins; on a tie, the longer matched text wins.
fn is_better_match(candidate: &RawMatch, current: &RawMatch) -> bool {
    if candidate.confidence != current.confidence {
        return candidate.confidence > current.confidence;
    }
    candidate.matched_text.chars().count() > current.matched_text.chars().count()
}

/// Reject a match when the character right after it is in the exclusion set.
fn is_excluded(line: &str, match_end: usize, exclude_if_followed_by: Option<&str>) -> bool {
    let Some(exclusions) = exclude_if_followed_by else {
        return false;
    };
    let Some(next) = line.get(match_end..).and_then(|rest| rest.chars().next()) else {
        return false;
    };
    exclusions.contains(next)
}

/// `key_size < min_quantum_safe_key_bits` when both are known, else the rule's
/// static value.
fn resolve_quantum_vulnerable(rule: &Rule, key_size_bits: Option<u32>) -> bool {
    match (rule.min_quantum_safe_key_bits, key_size_bits) {
        (Some(threshold), Some(key_size)) => key_size < threshold,
        _ => rule.quantum_vulnerable,
    }
}

/// Convert a byte offset within `line` to a one-based Unicode scalar column.
fn column_of(line: &str, byte_index: usize) -> u32 {
    let prefix = line.get(..byte_index).unwrap_or(line);
    u32::try_from(prefix.chars().count().saturating_add(1)).unwrap_or(u32::MAX)
}

/// Trim to at most [`MAX_MATCHED_TEXT_CHARS`] Unicode scalar values.
fn trim_match(text: &str) -> &str {
    text.char_indices()
        .nth(MAX_MATCHED_TEXT_CHARS)
        .map_or(text, |(index, _)| &text[..index])
}

fn compute_confidence(matched_text: &str) -> f32 {
    if api_call_regex().is_some_and(|regex| regex.is_match(matched_text)) {
        CONFIDENCE_API_CALL
    } else {
        CONFIDENCE_IMPORT_KEYWORD
    }
}

fn api_call_regex() -> Option<&'static Regex> {
    static API_CALL_RE: OnceLock<Option<Regex>> = OnceLock::new();
    API_CALL_RE
        .get_or_init(|| Regex::new(API_CALL_PATTERN).ok())
        .as_ref()
}

fn strip_trailing_cr(line: &str) -> &str {
    line.strip_suffix('\r').unwrap_or(line)
}

#[cfg(test)]
mod tests {
    use crate::engine::prefilter::Prefilter;
    use crate::lang::Language;
    use crate::model::Finding;
    use crate::rules::RuleSet;

    use super::scan_text;

    const SOURCE: &str = r#"
[[rule]]
id = "ORION-TEST-001"
name = "Test cipher"
family = "TEST"
asset_type = "algorithm"
quantum_vulnerable = true
classically_broken = false
threat_horizon_years = 15
min_quantum_safe_key_bits = 192
needles = ["testcipher"]
exclude_if_followed_by = "-_"
key_size_regex = 'testcipher\D*(\d+)'
[[rule.pattern]]
language = "python"
regex = '\btestcipher\b'
[[rule.pattern]]
language = "python"
regex = 'testcipher\s*\('
confidence = 0.9
[rule.recommendation]
algorithm = "ML-KEM (FIPS 203)"
fips_reference = "FIPS 203"
rationale = "Quantum-resistant."
latency_note = "Comparable."
migration_note = "Hybrid rollout."
[[rule.test]]
language = "python"
code = "cipher = testcipher(2048)"
expect = [{ line = 1, key_size_bits = 2048 }]
[[rule.test]]
language = "python"
code = "mode = 'testcipher-name'"
expect_none = true
"#;

    fn rule_set() -> RuleSet {
        RuleSet::from_toml_strs(&[("inline.toml", SOURCE)]).expect("test rule must load")
    }

    fn scan(text: &str) -> Vec<Finding> {
        let set = rule_set();
        let prefilter = Prefilter::build(&set);
        scan_text(&set, &prefilter, "src/test.py", Language::Python, text)
    }

    #[test]
    fn strips_cr_and_uses_one_based_lines() {
        let findings = scan("first\r\ncipher = testcipher(2048)\r\n");

        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].line, 2);
        assert_eq!(findings[0].matched_text, "testcipher(");
    }

    #[test]
    fn rejects_a_match_followed_by_an_excluded_character() {
        let findings = scan("mode = 'testcipher-name'\n");

        assert!(findings.is_empty());
    }

    #[test]
    fn collapses_same_line_matches_by_confidence_then_length() {
        let findings = scan("cipher = testcipher(2048)\n");

        assert_eq!(findings.len(), 1);
        // The bare keyword matches first at confidence 0.6; the call pattern
        // overrides it with confidence 0.9.
        assert_eq!(findings[0].confidence, 0.9);
        assert_eq!(findings[0].matched_text, "testcipher(");
    }

    #[test]
    fn key_size_comes_from_the_same_line_and_drives_vulnerability() {
        let weak = scan("size = testcipher-128; cipher = testcipher(128)\n");
        assert_eq!(weak[0].key_size_bits, Some(128));
        assert!(weak[0].quantum_vulnerable);

        let strong = scan("size = testcipher-256; cipher = testcipher(256)\n");
        assert_eq!(strong[0].key_size_bits, Some(256));
        assert!(!strong[0].quantum_vulnerable);
    }
}
