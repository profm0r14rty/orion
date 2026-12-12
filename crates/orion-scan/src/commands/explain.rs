//! `orion explain`: describe an algorithm or rule in plain English.
//!
//! The knowledge base is the embedded rule pack. Inputs are matched against a
//! rule's stable identifier and its human-readable name (case-insensitively),
//! then against its family when that is unambiguous. An unknown input exits 2
//! and offers close spellings from `strsim`.

use orion_scan_core::error::OrionError;
use orion_scan_core::rules::{Rule, RuleSet};

use crate::cli::ExplainArgs;
use crate::commands::{Failure, MAX_SUGGESTION_DISTANCE, finish, suggestions};
use crate::exit::ExitStatus;
use crate::ui::console::Out;
use crate::ui::sanitize::safe_display;

/// Run `orion explain` and return its exit status.
pub fn run(args: &ExplainArgs) -> ExitStatus {
    match execute(args) {
        Ok(status) => status,
        Err(failure) => finish(failure),
    }
}

fn execute(args: &ExplainArgs) -> Result<ExitStatus, Failure> {
    let needle = args.name.trim();
    if needle.is_empty() {
        return Err(Failure::usage(
            "name an algorithm or rule id, for example RSA or ORION-ASYM-001",
        ));
    }

    let rules = RuleSet::embedded().map_err(|error| runtime(&error))?;
    let matches = matching_rules(&rules, needle);

    match matches.as_slice() {
        [rule] => {
            Out::payload(&render(rule));
            Ok(ExitStatus::Ok)
        }
        [] => unknown(needle, &rules),
        several => {
            Out::error(&format!(
                "error: {} rules match '{}'; be more specific:",
                several.len(),
                safe_display(needle)
            ));
            for rule in several {
                Out::error(&format!(
                    "  {} — {}",
                    safe_display(&rule.name),
                    safe_display(&rule.id)
                ));
            }
            Ok(ExitStatus::Usage)
        }
    }
}

/// Rules whose id or name exactly matches `needle`, falling back to the family.
fn matching_rules<'a>(rules: &'a RuleSet, needle: &str) -> Vec<&'a Rule> {
    let exact: Vec<&Rule> = rules
        .rules()
        .iter()
        .filter(|rule| {
            rule.id.eq_ignore_ascii_case(needle) || rule.name.eq_ignore_ascii_case(needle)
        })
        .collect();
    if !exact.is_empty() {
        return exact;
    }

    rules
        .rules()
        .iter()
        .filter(|rule| rule.family.eq_ignore_ascii_case(needle))
        .collect()
}

/// Report an unknown input, offering close names and ids when there are any.
fn unknown(needle: &str, rules: &RuleSet) -> Result<ExitStatus, Failure> {
    let candidates: Vec<String> = rules
        .rules()
        .iter()
        .flat_map(|rule| [rule.name.clone(), rule.id.clone()])
        .collect();
    let close = suggestions(needle, &candidates, MAX_SUGGESTION_DISTANCE);

    if close.is_empty() {
        return Err(Failure::usage(format!(
            "no algorithm or rule named '{}'",
            safe_display(needle)
        )));
    }

    Out::error(&format!(
        "error: no algorithm or rule named '{}'. Did you mean:",
        safe_display(needle)
    ));
    for candidate in close {
        Out::error(&format!("  {}", safe_display(&candidate)));
    }
    Ok(ExitStatus::Usage)
}

/// Render the plain-English explanation for one rule.
fn render(rule: &Rule) -> String {
    let mut out = String::new();
    out.push_str(&safe_display(&rule.name));
    out.push('\n');
    push_field(&mut out, "Rule id", &rule.id);
    push_field(&mut out, "Family", &rule.family);
    push_field(&mut out, "Quantum status", &quantum_status(rule));
    push_field(&mut out, "Classical status", &classical_status(rule));
    push_field(
        &mut out,
        "Threat horizon",
        &format!("{} years", rule.threat_horizon_years),
    );
    push_field(&mut out, "Recommendation", &rule.recommendation.algorithm);
    push_field(
        &mut out,
        "FIPS reference",
        &rule.recommendation.fips_reference,
    );
    push_field(&mut out, "Rationale", &rule.recommendation.rationale);
    out
}

fn push_field(out: &mut String, label: &str, value: &str) {
    out.push_str(&format!("  {label:<17} {}\n", safe_display(value)));
}

fn quantum_status(rule: &Rule) -> String {
    if let Some(bits) = rule.min_quantum_safe_key_bits {
        return format!("weakened by Grover's algorithm — needs at least {bits}-bit keys");
    }
    if rule.quantum_vulnerable {
        "broken by Shor's algorithm".to_owned()
    } else {
        "not affected by quantum algorithms (quantum-safe)".to_owned()
    }
}

fn classical_status(rule: &Rule) -> String {
    if rule.classically_broken {
        "already broken by classical attacks".to_owned()
    } else {
        "not broken by classical attacks".to_owned()
    }
}

/// Classify a core error as a runtime failure.
fn runtime(error: &OrionError) -> Failure {
    Failure::runtime(error.to_string())
}
