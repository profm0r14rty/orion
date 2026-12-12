//! Mosca's inequality risk engine, ported from the legacy ECDAT.
//!
//! The engine evaluates post-quantum risk for detected cryptographic
//! artefacts by computing Mosca's inequality, `X + Y > Z`:
//!
//! - **X** ([`Risk::migration_time_years`]) is the estimated time to migrate
//!   away from the asset.
//! - **Y** ([`Risk::shelf_life_years`]) is how long the protected data must
//!   remain confidential.
//! - **Z** ([`Risk::threat_horizon_years`]) is the estimated time until a
//!   cryptographically relevant quantum computer exists.
//!
//! The urgency ratio `(X + Y) / Z` classifies the finding: `>= 1.0` is
//! critical, `>= 0.8` high, `>= 0.5` medium and everything else low.
//!
//! The port keeps the legacy branch order and every numeric quirk. See
//! `docs/CBOM-CONTRACT.md`, "Deliberate parity notes: Mosca risk and
//! recommendation", for the complete list.

use crate::model::{AssetType, Finding, Recommendation, Risk, RiskLevel, ScoredFinding};
use crate::recommend::recommend;
use crate::rules::{Rule, RuleSet};

/// Path substrings that imply long-lived sensitive data (Y = 10 years).
///
/// Matching is a plain case-insensitive substring test, exactly like the
/// legacy `_SENSITIVE_PATH_KEYWORDS` list. That deliberately means `monkey.py`
/// contains `key` and gets the long shelf life.
const SENSITIVE_PATH_KEYWORDS: [&str; 5] = ["payment", "auth", "pii", "secret", "key"];

/// Default shelf life (Y, in years) when no path keyword matches.
const DEFAULT_SHELF_LIFE_YEARS: f64 = 5.0;

/// Shelf life (Y, in years) for paths containing a sensitive keyword.
const SENSITIVE_SHELF_LIFE_YEARS: f64 = 10.0;

/// Overrides applied to every finding.
///
/// Both fields are optional. When present and valid they bypass the legacy
/// heuristic for that variable; Z is still adjusted from the rule's threat
/// horizon, exactly like the legacy function's keyword arguments. The
/// quantum-safe short-circuit is unaffected: it returns zeros without
/// consulting either override, matching legacy.
///
/// A value that is negative, NaN or infinite is ignored so that
/// [`assess`] can never construct a [`Risk`] that violates its own
/// invariants. The CLI validates its flags before building these options.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct RiskOptions {
    /// Explicit shelf life (Y) in years.
    pub shelf_life: Option<f64>,
    /// Explicit migration time (X) in years.
    pub migration_time: Option<f64>,
}

/// The rule metadata that risk assessment and recommendations need.
///
/// This is a borrowed subset of [`Rule`] so the risk and recommendation
/// modules do not depend on compiled regexes. Build one with
/// `RuleMeta::from(&rule)`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RuleMeta<'a> {
    /// Stable rule identifier, for example `ORION-ASYM-001`.
    pub id: &'a str,
    /// Broad rule family, for example `signature` or `pqc-kem`.
    pub family: &'a str,
    /// Estimated years until a cryptographically relevant quantum computer.
    pub threat_horizon_years: u32,
    /// Post-quantum migration recommendation carried by the rule.
    pub recommendation: &'a Recommendation,
}

impl<'a> From<&'a Rule> for RuleMeta<'a> {
    fn from(rule: &'a Rule) -> Self {
        Self {
            id: &rule.id,
            family: &rule.family,
            threat_horizon_years: rule.threat_horizon_years,
            recommendation: &rule.recommendation,
        }
    }
}

/// Assess one finding with Mosca's inequality.
///
/// The branch order and every numeric rule match
/// `legacy/ecdat_core/risk_engine.py`:
///
/// 1. A classically broken asset is critical unconditionally, with
///    `mosca_violation = true` and an urgency ratio floored at `1.0`. X, Y
///    and Z are still computed so the numbers stay visible.
/// 2. A non-quantum-vulnerable asset short-circuits to `quantum-safe` with
///    `X = Y = Z = urgency_ratio = 0.0` and `mosca_violation = false`.
/// 3. Otherwise X, Y and Z are resolved and classified normally.
///
/// X comes from [`Finding::asset_type`], Y from the lowercased
/// [`Finding::path`] keyword heuristic, and Z from the rule's threat horizon
/// adjusted by the uppercased [`Finding::algorithm`] name and
/// [`Finding::key_size_bits`].
#[must_use]
pub fn assess(finding: &Finding, rule: &RuleMeta<'_>, options: &RiskOptions) -> Risk {
    let threat_horizon_years = adjusted_threat_horizon(finding, rule.threat_horizon_years);

    if finding.classically_broken {
        let shelf_life_years = options
            .shelf_life
            .filter(|value| is_usable_override(*value))
            .unwrap_or_else(|| default_shelf_life(&finding.path));
        let migration_time_years = options
            .migration_time
            .filter(|value| is_usable_override(*value))
            .unwrap_or_else(|| default_migration_time(finding.asset_type));
        let urgency_ratio =
            urgency_ratio(migration_time_years, shelf_life_years, threat_horizon_years).max(1.0);

        return Risk {
            migration_time_years,
            shelf_life_years,
            threat_horizon_years,
            urgency_ratio,
            level: RiskLevel::Critical,
            mosca_violation: true,
        };
    }

    if !finding.quantum_vulnerable {
        return Risk {
            migration_time_years: 0.0,
            shelf_life_years: 0.0,
            threat_horizon_years: 0.0,
            urgency_ratio: 0.0,
            level: RiskLevel::QuantumSafe,
            mosca_violation: false,
        };
    }

    let shelf_life_years = options
        .shelf_life
        .filter(|value| is_usable_override(*value))
        .unwrap_or_else(|| default_shelf_life(&finding.path));
    let migration_time_years = options
        .migration_time
        .filter(|value| is_usable_override(*value))
        .unwrap_or_else(|| default_migration_time(finding.asset_type));
    let urgency_ratio = urgency_ratio(migration_time_years, shelf_life_years, threat_horizon_years);

    Risk {
        migration_time_years,
        shelf_life_years,
        threat_horizon_years,
        urgency_ratio,
        level: classify_urgency(urgency_ratio),
        mosca_violation: urgency_ratio >= 1.0,
    }
}

/// Classify an urgency ratio with the legacy thresholds.
///
/// `>= 1.0` is critical, `>= 0.8` high, `>= 0.5` medium and anything else
/// low. NaN is not produced by [`assess`]; if passed in, it falls through to
/// low because every comparison is false.
#[must_use]
pub fn classify_urgency(urgency_ratio: f64) -> RiskLevel {
    if urgency_ratio >= 1.0 {
        RiskLevel::Critical
    } else if urgency_ratio >= 0.8 {
        RiskLevel::High
    } else if urgency_ratio >= 0.5 {
        RiskLevel::Medium
    } else {
        RiskLevel::Low
    }
}

/// Score findings against the rules and options.
///
/// The input order is preserved. A finding whose `rule_id` is absent from
/// `rules` is skipped, mirroring the legacy CLI's `signatures.get(...)` guard:
/// there is no threat horizon or recommendation to apply without rule
/// metadata. The built-in manifest and certificate scanners emit their own
/// rule ids; their scoring is deliberately not part of this parity phase.
#[must_use]
pub fn score(findings: &[Finding], rules: &RuleSet, options: &RiskOptions) -> Vec<ScoredFinding> {
    findings
        .iter()
        .filter_map(|finding| {
            let rule = rules.get(&finding.rule_id)?;
            let rule = RuleMeta::from(rule);
            Some(ScoredFinding {
                finding: finding.clone(),
                risk: assess(finding, &rule, options),
                recommendation: recommend(finding, &rule),
            })
        })
        .collect()
}

/// Z before division: the rule's threat horizon adjusted for key size.
fn adjusted_threat_horizon(finding: &Finding, threat_horizon_years: u32) -> f64 {
    let mut z = f64::from(threat_horizon_years);
    let Some(key_size_bits) = finding.key_size_bits else {
        return z;
    };
    let algorithm = finding.algorithm.to_uppercase();

    if algorithm.contains("RSA") {
        if key_size_bits <= 1024 {
            z *= 0.3;
        } else if key_size_bits < 2048 {
            z *= 0.5;
        } else if key_size_bits >= 4096 {
            z *= 1.2;
        }
        // 2048 <= key_size_bits < 4096: no adjustment.
    } else if algorithm.contains("EC") {
        // ECDSA and ECDH take this branch: both contain "EC", so the DSA
        // branch below is never reached for them.
        if key_size_bits < 256 {
            z *= 0.5;
        }
    } else if algorithm.contains("DSA") && key_size_bits < 2048 {
        z *= 0.5;
    }

    z
}

/// Y from the lowercased path keyword heuristic.
fn default_shelf_life(path: &str) -> f64 {
    let path = path.to_lowercase();
    if SENSITIVE_PATH_KEYWORDS
        .iter()
        .any(|keyword| path.contains(keyword))
    {
        SENSITIVE_SHELF_LIFE_YEARS
    } else {
        DEFAULT_SHELF_LIFE_YEARS
    }
}

/// X from the CycloneDX asset type.
fn default_migration_time(asset_type: AssetType) -> f64 {
    match asset_type {
        AssetType::Algorithm => 0.5,
        AssetType::Protocol => 2.0,
        AssetType::Certificate => 1.0,
        AssetType::RelatedCryptoMaterial => 5.0,
    }
}

/// `(X + Y) / Z`, with a defined result when Z is zero.
///
/// Legacy rule data only gives Z = 0 to quantum-safe short-circuit findings,
/// but a custom rule must not make the ratio NaN. A zero horizon with any
/// migration or shelf life is treated as infinite urgency; a zero total stays
/// at zero.
fn urgency_ratio(
    migration_time_years: f64,
    shelf_life_years: f64,
    threat_horizon_years: f64,
) -> f64 {
    let total = migration_time_years + shelf_life_years;
    if threat_horizon_years > 0.0 {
        total / threat_horizon_years
    } else if total > 0.0 {
        f64::INFINITY
    } else {
        0.0
    }
}

fn is_usable_override(value: f64) -> bool {
    value.is_finite() && value >= 0.0
}

#[cfg(test)]
mod tests {
    use crate::model::{
        AssetType, Context, Finding, FindingSpec, Method, Recommendation, RiskLevel, ScoredFinding,
    };
    use crate::rules::RuleSet;

    use super::{RiskOptions, RuleMeta, assess, classify_urgency, score};

    fn recommendation() -> Recommendation {
        Recommendation {
            algorithm: "ML-KEM (FIPS 203)".to_owned(),
            fips_reference: "FIPS 203".to_owned(),
            rationale: "Quantum-resistant key encapsulation.".to_owned(),
            latency_note: "Comparable to RSA key exchange.".to_owned(),
            migration_note: "Requires a hybrid rollout.".to_owned(),
        }
    }

    fn finding(algorithm: &str, key_size_bits: Option<u32>, path: &str) -> Finding {
        Finding::new(FindingSpec {
            rule_id: "ORION-TEST-001".to_owned(),
            path: path.to_owned(),
            line: 1,
            column: 1,
            matched_text: algorithm.to_owned(),
            asset_type: AssetType::Algorithm,
            algorithm: algorithm.to_owned(),
            family: "test-family".to_owned(),
            key_size_bits,
            quantum_vulnerable: true,
            classically_broken: false,
            confidence: 1.0,
            language: "python".to_owned(),
            method: Method::Regex,
            context: Context::Code,
        })
        .expect("test finding must be valid")
    }

    fn meta<'a>(family: &'a str, rec: &'a Recommendation) -> RuleMeta<'a> {
        RuleMeta {
            id: "ORION-TEST-001",
            family,
            threat_horizon_years: 15,
            recommendation: rec,
        }
    }

    fn horizon(algorithm: &str, key_size_bits: Option<u32>) -> f64 {
        let rec = recommendation();
        let meta = meta("test-family", &rec);
        assess(
            &finding(algorithm, key_size_bits, "src/plain.py"),
            &meta,
            &RiskOptions::default(),
        )
        .threat_horizon_years
    }

    #[test]
    fn rsa_key_sizes_adjust_the_threat_horizon() {
        assert_eq!(horizon("RSA", Some(1024)), 4.5);
        assert_eq!(horizon("RSA", Some(1536)), 7.5);
        assert_eq!(horizon("RSA", Some(2048)), 15.0);
        assert_eq!(horizon("RSA", Some(4096)), 18.0);
        assert_eq!(horizon("RSA", Some(4095)), 15.0);
        assert_eq!(horizon("RSA", None), 15.0);
    }

    #[test]
    fn ec_key_sizes_take_the_ec_branch() {
        assert_eq!(horizon("EC", Some(128)), 7.5);
        assert_eq!(horizon("EC", Some(256)), 15.0);
        // ECDSA contains both "EC" and "DSA". The EC branch runs first and has
        // no rule below 256 bits, so 1024 bits stays at the default. The DSA
        // branch would have halved it.
        assert_eq!(horizon("ECDSA", Some(1024)), 15.0);
        assert_eq!(horizon("ECDSA", Some(256)), 15.0);
        assert_eq!(horizon("ECDSA", Some(128)), 7.5);
    }

    #[test]
    fn dsa_key_sizes_halve_below_the_nist_minimum() {
        assert_eq!(horizon("DSA", Some(1024)), 7.5);
        assert_eq!(horizon("DSA", Some(2048)), 15.0);
        assert_eq!(horizon("DSA", Some(3072)), 15.0);
    }

    #[test]
    fn every_sensitive_path_keyword_sets_the_long_shelf_life() {
        for path in [
            "payments/payment.py",
            "auth/login.py",
            "PII/customer.csv",
            "config/secrets.yaml",
            "keyexchange/channel.go",
            "deep/dir/monkey.py",
        ] {
            let rec = recommendation();
            let meta = meta("test-family", &rec);
            let risk = assess(&finding("RSA", None, path), &meta, &RiskOptions::default());
            assert_eq!(risk.shelf_life_years, 10.0, "path {path}");
        }

        let rec = recommendation();
        let meta = meta("test-family", &rec);
        let risk = assess(
            &finding("RSA", None, "src/plain.py"),
            &meta,
            &RiskOptions::default(),
        );
        assert_eq!(risk.shelf_life_years, 5.0);
    }

    #[test]
    fn asset_type_sets_the_migration_time() {
        let expected = [
            (AssetType::Algorithm, 0.5),
            (AssetType::Protocol, 2.0),
            (AssetType::Certificate, 1.0),
            (AssetType::RelatedCryptoMaterial, 5.0),
        ];
        let rec = recommendation();
        let meta = meta("test-family", &rec);

        for (asset_type, migration_time) in expected {
            let mut item = finding("RSA", None, "src/plain.py");
            item.asset_type = asset_type;
            let risk = assess(&item, &meta, &RiskOptions::default());
            assert_eq!(risk.migration_time_years, migration_time);
        }
    }

    #[test]
    fn classically_broken_is_critical_and_floors_the_urgency() {
        let rec = recommendation();
        let meta = meta("hash", &rec);
        let mut item = finding("MD5", None, "src/plain.py");
        item.classically_broken = true;
        item.quantum_vulnerable = false;

        let risk = assess(&item, &meta, &RiskOptions::default());
        assert_eq!(risk.level, RiskLevel::Critical);
        assert!(risk.mosca_violation);
        assert_eq!(risk.migration_time_years, 0.5);
        assert_eq!(risk.shelf_life_years, 5.0);
        assert_eq!(risk.threat_horizon_years, 15.0);
        // Naive (0.5 + 5.0) / 15.0 is below one; the floor raises it.
        assert_eq!(risk.urgency_ratio, 1.0);
    }

    #[test]
    fn classically_broken_keeps_an_urgency_above_the_floor() {
        let rec = recommendation();
        let mut meta = meta("hash", &rec);
        meta.threat_horizon_years = 1;
        let mut item = finding("MD5", None, "src/plain.py");
        item.classically_broken = true;
        item.quantum_vulnerable = false;

        let risk = assess(&item, &meta, &RiskOptions::default());
        assert_eq!(risk.urgency_ratio, 5.5);
        assert_eq!(risk.level, RiskLevel::Critical);
        assert!(risk.mosca_violation);
    }

    #[test]
    fn quantum_safe_short_circuits_with_zero_numbers() {
        let rec = recommendation();
        let meta = meta("pqc-kem", &rec);
        let mut item = finding("ML-KEM", None, "payments/payment.py");
        item.quantum_vulnerable = false;
        item.key_size_bits = Some(1024);

        let risk = assess(&item, &meta, &RiskOptions::default());
        assert_eq!(risk.migration_time_years, 0.0);
        assert_eq!(risk.shelf_life_years, 0.0);
        assert_eq!(risk.threat_horizon_years, 0.0);
        assert_eq!(risk.urgency_ratio, 0.0);
        assert_eq!(risk.level, RiskLevel::QuantumSafe);
        assert!(!risk.mosca_violation);
    }

    #[test]
    fn quantum_safe_ignores_overrides_like_the_legacy_short_circuit() {
        let rec = recommendation();
        let meta = meta("pqc-kem", &rec);
        let mut item = finding("ML-KEM", None, "payments/payment.py");
        item.quantum_vulnerable = false;
        let options = RiskOptions {
            shelf_life: Some(42.0),
            migration_time: Some(7.0),
        };

        let risk = assess(&item, &meta, &options);
        assert_eq!(risk.migration_time_years, 0.0);
        assert_eq!(risk.shelf_life_years, 0.0);
        assert_eq!(risk.threat_horizon_years, 0.0);
        assert_eq!(risk.urgency_ratio, 0.0);
    }

    #[test]
    fn overrides_replace_the_heuristics_but_not_the_z_adjustment() {
        let rec = recommendation();
        let meta = meta("test-family", &rec);
        let options = RiskOptions {
            shelf_life: Some(42.0),
            migration_time: Some(7.0),
        };

        let risk = assess(
            &finding("RSA", Some(1024), "payments/payment.py"),
            &meta,
            &options,
        );
        assert_eq!(risk.shelf_life_years, 42.0);
        assert_eq!(risk.migration_time_years, 7.0);
        assert_eq!(risk.threat_horizon_years, 4.5);
        assert_eq!(risk.urgency_ratio, 49.0 / 4.5);
        assert_eq!(risk.level, RiskLevel::Critical);
    }

    #[test]
    fn inert_overrides_fall_back_to_the_heuristics() {
        let rec = recommendation();
        let meta = meta("test-family", &rec);
        for value in [-1.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let options = RiskOptions {
                shelf_life: Some(value),
                migration_time: Some(value),
            };
            let risk = assess(&finding("RSA", None, "src/plain.py"), &meta, &options);
            assert_eq!(risk.shelf_life_years, 5.0);
            assert_eq!(risk.migration_time_years, 0.5);
            assert!(risk.urgency_ratio.is_finite());
        }
    }

    #[test]
    fn normal_branch_mosca_violation_follows_the_urgency_ratio() {
        let rec = recommendation();
        let meta = meta("test-family", &rec);

        let critical = assess(
            &finding("RSA", Some(1024), "src/plain.py"),
            &meta,
            &RiskOptions::default(),
        );
        assert_eq!(critical.urgency_ratio, (0.5 + 5.0) / 4.5);
        assert!(critical.mosca_violation);
        assert_eq!(critical.level, RiskLevel::Critical);

        let low = assess(
            &finding("RSA", Some(4096), "src/plain.py"),
            &meta,
            &RiskOptions::default(),
        );
        assert_eq!(low.urgency_ratio, (0.5 + 5.0) / 18.0);
        assert!(!low.mosca_violation);
        assert_eq!(low.level, RiskLevel::Low);
    }

    #[test]
    fn zero_threat_horizon_is_total() {
        let rec = recommendation();
        let mut meta = meta("test-family", &rec);
        meta.threat_horizon_years = 0;

        // A positive X + Y over a zero horizon is infinite urgency.
        let positive = assess(
            &finding("RSA", None, "src/plain.py"),
            &meta,
            &RiskOptions::default(),
        );
        assert!(positive.urgency_ratio.is_infinite());
        assert_eq!(positive.level, RiskLevel::Critical);
        assert!(positive.mosca_violation);

        // A zero X + Y over a zero horizon stays at zero, not NaN.
        let options = RiskOptions {
            shelf_life: Some(0.0),
            migration_time: Some(0.0),
        };
        let zero = assess(&finding("RSA", None, "src/plain.py"), &meta, &options);
        assert_eq!(zero.urgency_ratio, 0.0);
        assert_eq!(zero.level, RiskLevel::Low);
        assert!(!zero.mosca_violation);
    }

    #[test]
    fn urgency_thresholds_are_inclusive_at_each_boundary() {
        assert_eq!(classify_urgency(1.0), RiskLevel::Critical);
        assert_eq!(classify_urgency(0.999_9), RiskLevel::High);
        assert_eq!(classify_urgency(0.8), RiskLevel::High);
        assert_eq!(classify_urgency(0.799_9), RiskLevel::Medium);
        assert_eq!(classify_urgency(0.5), RiskLevel::Medium);
        assert_eq!(classify_urgency(0.499_9), RiskLevel::Low);
        assert_eq!(classify_urgency(0.0), RiskLevel::Low);
    }

    #[test]
    fn score_skips_findings_without_rule_metadata() {
        let rules = RuleSet::embedded().expect("embedded rules must load");
        let mut item = finding("RSA", Some(2048), "src/plain.py");
        item.rule_id = "ORION-ASYM-001".to_owned();
        let unknown = finding("UNKNOWN", None, "src/plain.py");
        let scored: Vec<ScoredFinding> = score(&[item, unknown], &rules, &RiskOptions::default());
        assert_eq!(scored.len(), 1);
        assert_eq!(scored[0].finding.rule_id, "ORION-ASYM-001");
    }

    #[test]
    fn score_uses_the_rule_metadata_for_pqc_findings() {
        let rules = RuleSet::embedded().expect("embedded rules must load");
        let mut item = finding("ML-KEM", None, "src/quantum.py");
        item.rule_id = "ORION-PQC-001".to_owned();
        item.quantum_vulnerable = false;
        item.family = "pqc-kem".to_owned();

        let scored = score(&[item], &rules, &RiskOptions::default());
        assert_eq!(scored.len(), 1);
        assert_eq!(scored[0].recommendation.algorithm, "ML-KEM");
        assert_eq!(scored[0].recommendation.fips_reference, "FIPS 203");
        assert_eq!(scored[0].risk.level, RiskLevel::QuantumSafe);
    }
}
