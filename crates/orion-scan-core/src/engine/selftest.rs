//! Rule self-tests: run every `[[rule.test]]` through the real matcher.
//!
//! This is the executable form of "rules are data". Each positive test must
//! produce exactly the declared lines and key sizes for its own rule; each
//! negative test must produce none. Failures name the rule id and include a
//! sanitised, escaped snippet so hostile test content cannot reach a terminal
//! unchanged.

use crate::engine::matcher::scan_text;
use crate::engine::prefilter::Prefilter;
use crate::error::{OrionError, Result};
use crate::rules::{ExpectedMatch, RuleSet, RuleTest};

/// Maximum snippet characters embedded in a failure message.
const MAX_SNIPPET_CHARS: usize = 120;

/// Run every embedded test of every rule in `rule_set`.
///
/// # Errors
///
/// Returns [`OrionError::Rule`] for the first failing test. The message names
/// the rule id and the test index and carries an escaped snippet preview.
pub fn run(rule_set: &RuleSet) -> Result<()> {
    let prefilter = Prefilter::build(rule_set);

    for rule in rule_set.rules() {
        for (index, test) in rule.tests.iter().enumerate() {
            let findings = scan_text(
                rule_set,
                &prefilter,
                "<selftest>",
                test.language,
                &test.code,
            );
            let actual: Vec<ExpectedMatch> = findings
                .iter()
                .filter(|finding| finding.rule_id == rule.id)
                .map(|finding| ExpectedMatch {
                    line: finding.line,
                    key_size_bits: finding.key_size_bits,
                })
                .collect();

            if test.expect_none {
                if !actual.is_empty() {
                    return Err(failure(
                        &rule.id,
                        index,
                        test,
                        "expected no matches",
                        &actual,
                    ));
                }
            } else if actual != test.expect {
                return Err(failure(&rule.id, index, test, "expected matches", &actual));
            }
        }
    }

    Ok(())
}

fn failure(
    rule_id: &str,
    index: usize,
    test: &RuleTest,
    expectation: &str,
    actual: &[ExpectedMatch],
) -> OrionError {
    OrionError::Rule(format!(
        "rule {rule_id} selftest #{} failed for snippet {}: {expectation} {:?}, got {actual:?}",
        index + 1,
        sanitise_snippet(&test.code),
        test.expect,
    ))
}

/// Escape control characters and truncate a snippet for safe diagnostics.
fn sanitise_snippet(code: &str) -> String {
    let truncated: String = code.chars().take(MAX_SNIPPET_CHARS).collect();
    let mut escaped = String::with_capacity(truncated.len());
    for character in truncated.chars() {
        if character.is_control() || character == '"' || character == '\\' {
            escaped.extend(character.escape_default());
        } else {
            escaped.push(character);
        }
    }
    if code.chars().count() > MAX_SNIPPET_CHARS {
        escaped.push_str("...");
    }
    format!("\"{escaped}\"")
}

#[cfg(test)]
mod tests {
    use crate::error::OrionError;
    use crate::rules::RuleSet;

    use super::{run, sanitise_snippet};

    #[test]
    fn all_embedded_rule_tests_pass() {
        let set = RuleSet::embedded().expect("embedded rules must load");

        run(&set).expect("every embedded rule self-test must pass");
        set.selftest().expect("RuleSet::selftest must agree");
    }

    #[test]
    fn a_failure_names_the_rule_and_escapes_control_characters() {
        let source = r#"
[[rule]]
id = "ORION-TEST-001"
name = "Test cipher"
family = "TEST"
asset_type = "algorithm"
quantum_vulnerable = true
classically_broken = false
threat_horizon_years = 15
needles = ["testcipher"]
[[rule.pattern]]
language = "python"
regex = 'testcipher\s*\('
[rule.recommendation]
algorithm = "ML-KEM (FIPS 203)"
fips_reference = "FIPS 203"
rationale = "Quantum-resistant."
latency_note = "Comparable."
migration_note = "Hybrid rollout."
[[rule.test]]
language = "python"
code = "before"
expect = [{ line = 1 }]
[[rule.test]]
language = "python"
code = "cipher = testcipher()"
expect_none = true
"#;
        let set = RuleSet::from_toml_strs(&[("inline.toml", source)]).expect("rule must load");

        let error = run(&set).expect_err("the first test has no match");
        let OrionError::Rule(message) = error else {
            panic!("expected a rule error");
        };
        assert!(message.contains("ORION-TEST-001"), "{message}");
        assert!(message.contains("selftest #1"), "{message}");
        assert!(message.contains("\"before\""), "{message}");
    }

    #[test]
    fn snippets_never_contain_raw_escape_bytes() {
        let sanitised = sanitise_snippet("x\u{1b}[31m y\n");

        assert!(!sanitised.contains('\u{1b}'));
        assert!(!sanitised.contains('\n'));
        assert!(sanitised.contains("\\u{1b}"), "{sanitised}");
    }
}
