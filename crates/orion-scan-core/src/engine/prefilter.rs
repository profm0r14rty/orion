//! Aho-Corasick prefilter over rule needles.
//!
//! One automaton is built per source language from the needles of every rule
//! that has at least one pattern for that language. Scanning a file runs the
//! automaton once over the whole buffer. Each hit maps back to one or more
//! rules, and only those rules are run, and only on the lines that contained a
//! hit.
//!
//! Needles are validated as lowercase literals by [`crate::rules::RuleSet`],
//! so the automaton is built ASCII case-insensitively and finds `RSA` with the
//! needle `rsa` too.

use std::collections::HashMap;

use aho_corasick::AhoCorasick;

use crate::lang::Language;
use crate::rules::RuleSet;

/// Languages in the fixed order used to index [`Prefilter::filters`].
const LANGUAGES: [Language; 9] = [
    Language::Python,
    Language::JavaScript,
    Language::TypeScript,
    Language::Java,
    Language::Go,
    Language::C,
    Language::Cpp,
    Language::Rust,
    Language::Config,
];

/// A line that contains at least one needle and the rules to run on it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CandidateLine<'a> {
    /// One-based line number.
    pub line_number: u32,
    /// The raw line, without its trailing LF. A trailing CR is retained; the
    /// matcher strips it before running regexes.
    pub line: &'a str,
    /// Indices into [`RuleSet::rules`] of the rules whose needle hit this line,
    /// in rule-set order.
    pub rule_indices: Vec<usize>,
}

/// Per-language Aho-Corasick automata and the rule owners of each needle.
#[derive(Debug)]
pub struct Prefilter {
    filters: Vec<LanguageFilter>,
}

#[derive(Debug)]
struct LanguageFilter {
    /// `None` only if the automaton could not be built. In that case the
    /// prefilter conservatively returns every line for every applicable rule.
    automaton: Option<AhoCorasick>,
    /// Rule indices owning each needle, indexed by Aho-Corasick pattern id.
    needle_rules: Vec<Vec<usize>>,
    /// Every rule with at least one pattern for this language.
    rules: Vec<usize>,
}

impl Prefilter {
    /// Build one automaton per language from the rule set's needles.
    #[must_use]
    pub fn build(rule_set: &RuleSet) -> Self {
        let filters = LANGUAGES
            .into_iter()
            .map(|language| LanguageFilter::build(rule_set, language))
            .collect();
        Self { filters }
    }

    /// Return the lines of `text` that may match, with the rules to run.
    ///
    /// A line is returned exactly once, in ascending line order. When the
    /// language has no rules or no needle occurs, the result is empty and the
    /// caller can return immediately without running any regex.
    #[must_use]
    pub fn candidate_lines<'a>(&self, language: Language, text: &'a str) -> Vec<CandidateLine<'a>> {
        let Some(filter) = self.filters.get(language_index(language)) else {
            return Vec::new();
        };
        if filter.rules.is_empty() {
            return Vec::new();
        }

        let lines: Vec<&str> = text.split('\n').collect();
        let Some(automaton) = &filter.automaton else {
            return all_lines(&lines, &filter.rules);
        };

        let mut line_starts = Vec::with_capacity(lines.len());
        line_starts.push(0);
        for (offset, byte) in text.bytes().enumerate() {
            if byte == b'\n' {
                line_starts.push(offset + 1);
            }
        }

        let mut owners_per_line: Vec<Option<Vec<usize>>> = vec![None; lines.len()];
        for hit in automaton.find_overlapping_iter(text) {
            let line_index = line_starts.partition_point(|start| *start <= hit.start()) - 1;
            let Some(line_owners) = owners_per_line.get_mut(line_index) else {
                continue;
            };
            let Some(needle_owners) = filter.needle_rules.get(hit.pattern().as_usize()) else {
                continue;
            };
            let owners = line_owners.get_or_insert_with(Vec::new);
            for rule_index in needle_owners {
                if !owners.contains(rule_index) {
                    owners.push(*rule_index);
                }
            }
        }

        collect_candidates(lines, owners_per_line)
    }
}

impl LanguageFilter {
    fn build(rule_set: &RuleSet, language: Language) -> Self {
        let mut rules = Vec::new();
        let mut needles: Vec<String> = Vec::new();
        let mut needle_rules: Vec<Vec<usize>> = Vec::new();
        let mut needle_positions: HashMap<String, usize> = HashMap::new();

        for (rule_index, rule) in rule_set.rules().iter().enumerate() {
            if !rule
                .patterns
                .iter()
                .any(|pattern| pattern.language == language)
            {
                continue;
            }
            rules.push(rule_index);

            for needle in &rule.needles {
                let position = if let Some(position) = needle_positions.get(needle) {
                    *position
                } else {
                    let position = needles.len();
                    needles.push(needle.clone());
                    needle_rules.push(Vec::new());
                    needle_positions.insert(needle.clone(), position);
                    position
                };
                let owners = &mut needle_rules[position];
                if !owners.contains(&rule_index) {
                    owners.push(rule_index);
                }
            }
        }

        let automaton = AhoCorasick::builder()
            .ascii_case_insensitive(true)
            .build(needles.iter().map(String::as_bytes))
            .ok();

        Self {
            automaton,
            needle_rules,
            rules,
        }
    }
}

/// Conservative fallback used only when the automaton could not be built.
fn all_lines<'a>(lines: &[&'a str], rules: &[usize]) -> Vec<CandidateLine<'a>> {
    lines
        .iter()
        .enumerate()
        .map(|(index, line)| CandidateLine {
            line_number: line_number(index),
            line,
            rule_indices: rules.to_vec(),
        })
        .collect()
}

fn collect_candidates<'a>(
    lines: Vec<&'a str>,
    owners_per_line: Vec<Option<Vec<usize>>>,
) -> Vec<CandidateLine<'a>> {
    lines
        .into_iter()
        .zip(owners_per_line)
        .enumerate()
        .filter_map(|(index, (line, owners))| {
            owners.map(|mut rule_indices| {
                rule_indices.sort_unstable();
                CandidateLine {
                    line_number: line_number(index),
                    line,
                    rule_indices,
                }
            })
        })
        .collect()
}

fn line_number(index: usize) -> u32 {
    u32::try_from(index).map_or(u32::MAX, |value| value.saturating_add(1))
}

const fn language_index(language: Language) -> usize {
    match language {
        Language::Python => 0,
        Language::JavaScript => 1,
        Language::TypeScript => 2,
        Language::Java => 3,
        Language::Go => 4,
        Language::C => 5,
        Language::Cpp => 6,
        Language::Rust => 7,
        Language::Config => 8,
    }
}

#[cfg(test)]
mod tests {
    use super::{CandidateLine, Prefilter};
    use crate::lang::Language;
    use crate::rules::RuleSet;

    const RULE: &str = r#"
[[rule]]
id = "ORION-TEST-001"
name = "Test cipher"
family = "TEST"
asset_type = "algorithm"
quantum_vulnerable = true
classically_broken = false
threat_horizon_years = 15
needles = ["testcipher", "tc"]
[[rule.pattern]]
language = "python"
regex = '\btestcipher\b'
[rule.recommendation]
algorithm = "ML-KEM (FIPS 203)"
fips_reference = "FIPS 203"
rationale = "Quantum-resistant."
latency_note = "Comparable."
migration_note = "Hybrid rollout."
[[rule.test]]
language = "python"
code = "cipher = testcipher()"
expect = [{ line = 1 }]
[[rule.test]]
language = "python"
code = "cipher = other()"
expect_none = true
"#;

    fn rule_set() -> RuleSet {
        RuleSet::from_toml_strs(&[("inline.toml", RULE)]).expect("test rule must load")
    }

    fn lines<'a>(candidates: &'a [CandidateLine<'a>]) -> Vec<(u32, &'a str, Vec<usize>)> {
        candidates
            .iter()
            .map(|candidate| {
                (
                    candidate.line_number,
                    candidate.line,
                    candidate.rule_indices.clone(),
                )
            })
            .collect()
    }

    #[test]
    fn returns_only_lines_with_needle_hits() {
        let set = rule_set();
        let prefilter = Prefilter::build(&set);
        let text = "nothing\nx = TestCipher()\ny = other\ntc here\n";

        let candidates = prefilter.candidate_lines(Language::Python, text);

        assert_eq!(
            lines(&candidates),
            vec![(2, "x = TestCipher()", vec![0]), (4, "tc here", vec![0]),]
        );
    }

    #[test]
    fn no_needle_returns_no_candidates() {
        let set = rule_set();
        let prefilter = Prefilter::build(&set);

        assert!(
            prefilter
                .candidate_lines(Language::Python, "x = other()\n")
                .is_empty()
        );
        assert!(
            prefilter
                .candidate_lines(Language::JavaScript, "x = testcipher()\n")
                .is_empty(),
            "the rule has no javascript pattern"
        );
    }

    #[test]
    fn crlf_lines_keep_their_cr_and_line_numbers() {
        let set = rule_set();
        let prefilter = Prefilter::build(&set);
        let candidates = prefilter.candidate_lines(Language::Python, "a\r\nb\r\ntestcipher()\r\n");

        assert_eq!(lines(&candidates), vec![(3, "testcipher()\r", vec![0])]);
    }

    #[test]
    fn overlapping_needles_all_contribute_their_rules() {
        let source = RULE.replace(
            "needles = [\"testcipher\", \"tc\"]",
            "needles = [\"testcipher\"]",
        );
        let second = source
            .replace("ORION-TEST-001", "ORION-TEST-002")
            .replace("needles = [\"testcipher\"]", "needles = [\"estcipher\"]");
        let set = RuleSet::from_toml_strs(&[("inline.toml", &format!("{source}\n{second}"))])
            .expect("overlapping test rules must load");
        let prefilter = Prefilter::build(&set);

        let candidates = prefilter.candidate_lines(Language::Python, "testcipher()\n");

        assert_eq!(candidates.len(), 1);
        assert_eq!(candidates[0].rule_indices, vec![0, 1]);
    }
}
