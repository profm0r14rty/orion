//! `orion rules`: browse and test the embedded detection rule packs.

use orion_scan_core::engine::{Prefilter, scan_text};
use orion_scan_core::model::AssetType;
use orion_scan_core::rules::{Rule, RuleSet};

use crate::cli::{RulesArgs, RulesCommand, RulesListArgs, RulesShowArgs, RulesTestArgs};
use crate::commands::{Failure, MAX_SUGGESTION_DISTANCE, finish, suggestions};
use crate::exit::ExitStatus;
use crate::ui::console::Out;
use crate::ui::sanitize::safe_display;

/// Run `orion rules` and return its exit status.
pub fn run(args: &RulesArgs) -> ExitStatus {
    match &args.command {
        RulesCommand::List(list) => run_list(list),
        RulesCommand::Show(show) => run_show(show),
        RulesCommand::Test(test) => run_test(test),
    }
}

/// Load the embedded rule set, mapping a load failure to exit 3.
fn load_rules() -> Result<RuleSet, Failure> {
    RuleSet::embedded().map_err(|error| Failure::runtime(error.to_string()))
}

// ---------------------------------------------------------------------------
// rules list
// ---------------------------------------------------------------------------

fn run_list(args: &RulesListArgs) -> ExitStatus {
    let rules = match load_rules() {
        Ok(rules) => rules,
        Err(failure) => return finish(failure),
    };
    let selected: Vec<&Rule> = rules
        .rules()
        .iter()
        .filter(|rule| matches_filter(rule, args))
        .collect();

    if args.json {
        return list_json(&selected);
    }

    let mut out = String::new();
    out.push_str(&format!("{} of {} rules\n\n", selected.len(), rules.len()));
    out.push_str(&format!(
        "{:<18} {:<30} {:<22} {:>3}  {}\n",
        "ID", "NAME", "FAMILY", "Z", "STATUS"
    ));
    for rule in &selected {
        out.push_str(&format!(
            "{:<18} {:<30} {:<22} {:>3}  {}\n",
            safe_display(&rule.id),
            safe_display(&rule.name),
            safe_display(&rule.family),
            rule.threat_horizon_years,
            status_label(rule),
        ));
    }
    Out::payload(&out);
    ExitStatus::Ok
}

fn matches_filter(rule: &Rule, args: &RulesListArgs) -> bool {
    if let Some(family) = &args.family
        && !rule
            .family
            .to_lowercase()
            .contains(&family.trim().to_lowercase())
    {
        return false;
    }

    if let Some(language) = &args.language
        && !rule.patterns.iter().any(|pattern| {
            pattern
                .language
                .as_str()
                .eq_ignore_ascii_case(language.trim())
        })
    {
        return false;
    }

    if let Some(query) = &args.query {
        let needle = query.trim().to_lowercase();
        let in_name = rule.name.to_lowercase().contains(&needle);
        let in_id = rule.id.to_lowercase().contains(&needle);
        let in_family = rule.family.to_lowercase().contains(&needle);
        if !in_name && !in_id && !in_family {
            return false;
        }
    }

    true
}

fn status_label(rule: &Rule) -> &'static str {
    if rule.classically_broken {
        "classically broken"
    } else if rule.min_quantum_safe_key_bits.is_some() {
        "Grover-weakened"
    } else if rule.quantum_vulnerable {
        "vulnerable"
    } else {
        "quantum-safe"
    }
}

fn list_json(selected: &[&Rule]) -> ExitStatus {
    let payload: Vec<serde_json::Value> = selected.iter().map(|rule| rule_json(rule)).collect();
    match serde_json::to_string_pretty(&payload) {
        Ok(mut json) => {
            json.push('\n');
            Out::payload(&json);
            ExitStatus::Ok
        }
        Err(error) => finish(Failure::runtime(format!(
            "could not serialise the rule list: {error}"
        ))),
    }
}

/// The JSON shape emitted by `rules list --json`.
fn rule_json(rule: &Rule) -> serde_json::Value {
    let mut languages: Vec<&str> = rule
        .patterns
        .iter()
        .map(|pattern| pattern.language.as_str())
        .collect();
    languages.sort_unstable();
    languages.dedup();

    serde_json::json!({
        "id": rule.id,
        "name": rule.name,
        "family": rule.family,
        "asset_type": rule.asset_type,
        "quantum_vulnerable": rule.quantum_vulnerable,
        "classically_broken": rule.classically_broken,
        "threat_horizon_years": rule.threat_horizon_years,
        "min_quantum_safe_key_bits": rule.min_quantum_safe_key_bits,
        "languages": languages,
        "recommended_algorithm": rule.recommendation.algorithm,
        "fips_reference": rule.recommendation.fips_reference,
    })
}

// ---------------------------------------------------------------------------
// rules show
// ---------------------------------------------------------------------------

fn run_show(args: &RulesShowArgs) -> ExitStatus {
    let rules = match load_rules() {
        Ok(rules) => rules,
        Err(failure) => return finish(failure),
    };

    let needle = args.rule_id.trim();
    let found = rules
        .rules()
        .iter()
        .find(|rule| rule.id.eq_ignore_ascii_case(needle));

    let Some(rule) = found else {
        return unknown_rule(&rules, needle);
    };

    Out::payload(&render_rule(rule));
    ExitStatus::Ok
}

fn unknown_rule(rules: &RuleSet, needle: &str) -> ExitStatus {
    let candidates: Vec<String> = rules
        .rules()
        .iter()
        .flat_map(|rule| [rule.id.clone(), rule.name.clone()])
        .collect();
    let close = suggestions(needle, &candidates, MAX_SUGGESTION_DISTANCE);

    if close.is_empty() {
        return finish(Failure::usage(format!(
            "no rule with id '{}'",
            safe_display(needle)
        )));
    }

    Out::error(&format!(
        "error: no rule with id '{}'. Did you mean:",
        safe_display(needle)
    ));
    for candidate in close {
        Out::error(&format!("  {}", safe_display(&candidate)));
    }
    ExitStatus::Usage
}

fn render_rule(rule: &Rule) -> String {
    let mut languages: Vec<&str> = rule
        .patterns
        .iter()
        .map(|pattern| pattern.language.as_str())
        .collect();
    languages.sort_unstable();
    languages.dedup();

    let mut out = String::new();
    out.push_str(&format!(
        "{}  {}\n",
        safe_display(&rule.id),
        safe_display(&rule.name)
    ));
    push_field(&mut out, "Family", &rule.family);
    push_field(&mut out, "Asset type", asset_type_name(rule.asset_type));
    push_field(
        &mut out,
        "Quantum-vulnerable",
        yes_no(rule.quantum_vulnerable),
    );
    push_field(
        &mut out,
        "Classically broken",
        yes_no(rule.classically_broken),
    );
    push_field(
        &mut out,
        "Threat horizon",
        &format!("{} years", rule.threat_horizon_years),
    );
    push_field(
        &mut out,
        "Min PQC key size",
        &rule
            .min_quantum_safe_key_bits
            .map_or_else(|| "n/a".to_owned(), |bits| format!("{bits} bits")),
    );
    push_field(&mut out, "Languages", &languages.join(", "));
    push_field(&mut out, "Recommendation", &rule.recommendation.algorithm);
    push_field(
        &mut out,
        "FIPS reference",
        &rule.recommendation.fips_reference,
    );
    push_field(&mut out, "Rationale", &rule.recommendation.rationale);
    push_field(&mut out, "Latency note", &rule.recommendation.latency_note);
    push_field(
        &mut out,
        "Migration note",
        &rule.recommendation.migration_note,
    );
    push_field(&mut out, "Self-tests", &rule.tests.len().to_string());
    out
}

fn push_field(out: &mut String, label: &str, value: &str) {
    out.push_str(&format!("  {label:<18} {}\n", safe_display(value)));
}

fn yes_no(value: bool) -> &'static str {
    if value { "yes" } else { "no" }
}

fn asset_type_name(asset_type: AssetType) -> &'static str {
    match asset_type {
        AssetType::Algorithm => "algorithm",
        AssetType::Certificate => "certificate",
        AssetType::Protocol => "protocol",
        AssetType::RelatedCryptoMaterial => "related-crypto-material",
    }
}

// ---------------------------------------------------------------------------
// rules test
// ---------------------------------------------------------------------------

/// Outcome of running every embedded test of one rule.
struct RuleOutcome {
    id: String,
    name: String,
    passed: bool,
    detail: Option<String>,
}

fn run_test(args: &RulesTestArgs) -> ExitStatus {
    let rules = match load_rules() {
        Ok(rules) => rules,
        Err(failure) => return finish(failure),
    };

    let selected: Vec<&Rule> = match args.rule_id.as_deref() {
        Some(id) => {
            let needle = id.trim();
            let Some(rule) = rules
                .rules()
                .iter()
                .find(|rule| rule.id.eq_ignore_ascii_case(needle))
            else {
                return unknown_rule(&rules, needle);
            };
            vec![rule]
        }
        None => rules.rules().iter().collect(),
    };

    let prefilter = Prefilter::build(&rules);
    let outcomes: Vec<RuleOutcome> = selected
        .iter()
        .map(|rule| test_rule(&rules, &prefilter, rule))
        .collect();

    // `RuleSet::selftest` is the canonical aggregate check. Run it for the
    // unfiltered command so the headline result comes from the public API.
    let aggregate = args.rule_id.is_none().then(|| rules.selftest());
    let mut failed = outcomes.iter().any(|outcome| !outcome.passed);
    if let Some(Err(error)) = &aggregate {
        failed = true;
        if outcomes.iter().all(|outcome| outcome.passed) {
            Out::error(&format!(
                "error: rule self-test reported a failure: {error}"
            ));
        }
    }

    if args.json {
        test_json(&outcomes, failed)
    } else {
        test_human(&outcomes, failed)
    }
}

fn test_rule(rules: &RuleSet, prefilter: &Prefilter, rule: &Rule) -> RuleOutcome {
    for (index, test) in rule.tests.iter().enumerate() {
        let findings = scan_text(rules, prefilter, "<selftest>", test.language, &test.code);
        let actual: Vec<orion_scan_core::ExpectedMatch> = findings
            .iter()
            .filter(|finding| finding.rule_id == rule.id)
            .map(|finding| orion_scan_core::ExpectedMatch {
                line: finding.line,
                key_size_bits: finding.key_size_bits,
            })
            .collect();

        let passed = if test.expect_none {
            actual.is_empty()
        } else {
            actual == test.expect
        };
        if !passed {
            return RuleOutcome {
                id: rule.id.clone(),
                name: rule.name.clone(),
                passed: false,
                detail: Some(format!(
                    "test #{} expected {:?}, got {:?}",
                    index + 1,
                    test.expect,
                    actual
                )),
            };
        }
    }

    RuleOutcome {
        id: rule.id.clone(),
        name: rule.name.clone(),
        passed: true,
        detail: None,
    }
}

fn test_human(outcomes: &[RuleOutcome], failed: bool) -> ExitStatus {
    let mut out = String::new();
    let mut passed = 0usize;
    for outcome in outcomes {
        if outcome.passed {
            passed += 1;
            out.push_str(&format!(
                "PASS  {:<18} {}\n",
                safe_display(&outcome.id),
                safe_display(&outcome.name)
            ));
        } else {
            out.push_str(&format!(
                "FAIL  {:<18} {}\n",
                safe_display(&outcome.id),
                safe_display(&outcome.name)
            ));
            if let Some(detail) = &outcome.detail {
                out.push_str(&format!("      {}\n", safe_display(detail)));
            }
        }
    }
    out.push_str(&format!(
        "\n{} passed, {} failed of {} rules\n",
        passed,
        outcomes.len() - passed,
        outcomes.len()
    ));
    Out::payload(&out);

    if failed {
        ExitStatus::Findings
    } else {
        ExitStatus::Ok
    }
}

fn test_json(outcomes: &[RuleOutcome], failed: bool) -> ExitStatus {
    let payload: Vec<serde_json::Value> = outcomes
        .iter()
        .map(|outcome| {
            serde_json::json!({
                "id": outcome.id,
                "name": outcome.name,
                "passed": outcome.passed,
                "detail": outcome.detail,
            })
        })
        .collect();

    match serde_json::to_string_pretty(&payload) {
        Ok(mut json) => {
            json.push('\n');
            Out::payload(&json);
            if failed {
                ExitStatus::Findings
            } else {
                ExitStatus::Ok
            }
        }
        Err(error) => finish(Failure::runtime(format!(
            "could not serialise the rule self-test results: {error}"
        ))),
    }
}
