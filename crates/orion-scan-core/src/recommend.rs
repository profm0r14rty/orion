//! Post-quantum recommendation engine, ported from the legacy ECDAT.
//!
//! For ordinary algorithms the recommendation is the rule's recommendation
//! passed through verbatim. The one special case is an artefact that already
//! uses a NIST-standardized post-quantum algorithm: those get a "no migration
//! needed" recommendation instead of a migration directive.

use crate::model::{Finding, Recommendation};
use crate::risk::RuleMeta;

/// Rule families that are already NIST-standardized post-quantum schemes.
const PQC_FAMILIES: [&str; 2] = ["pqc-kem", "pqc-signature"];

/// Fixed rationale for the already-quantum-safe recommendation.
const NO_MIGRATION_RATIONALE: &str =
    "Already using a NIST-standardized post-quantum algorithm; no migration needed.";

/// Fixed migration note for the already-quantum-safe recommendation.
const NO_MIGRATION_MIGRATION_NOTE: &str = "Monitor for future FIPS updates.";

/// Build a post-quantum migration recommendation for one finding.
///
/// The normal path copies the rule's recommendation verbatim. The exception is
/// a finding that is not quantum-vulnerable and whose rule family is a PQC KEM
/// or signature scheme. That branch returns the finding's algorithm name as
/// the recommended algorithm (legacy used `detection.algorithm_family`, which
/// maps to [`Finding::algorithm`]), keeps the rule's FIPS reference, uses the
/// fixed no-migration rationale and migration note, and leaves the latency
/// note empty.
#[must_use]
pub fn recommend(finding: &Finding, rule: &RuleMeta<'_>) -> Recommendation {
    let already_pqc = !finding.quantum_vulnerable && PQC_FAMILIES.contains(&rule.family);

    if already_pqc {
        Recommendation {
            algorithm: finding.algorithm.clone(),
            fips_reference: rule.recommendation.fips_reference.clone(),
            rationale: NO_MIGRATION_RATIONALE.to_owned(),
            latency_note: String::new(),
            migration_note: NO_MIGRATION_MIGRATION_NOTE.to_owned(),
        }
    } else {
        rule.recommendation.clone()
    }
}

#[cfg(test)]
mod tests {
    use crate::model::{AssetType, Context, Finding, FindingSpec, Method, Recommendation};
    use crate::risk::RuleMeta;

    use super::recommend;

    fn recommendation() -> Recommendation {
        Recommendation {
            algorithm: "ML-KEM (FIPS 203)".to_owned(),
            fips_reference: "FIPS 203".to_owned(),
            rationale: "Quantum-resistant key encapsulation.".to_owned(),
            latency_note: "Comparable to RSA key exchange.".to_owned(),
            migration_note: "Requires a hybrid rollout.".to_owned(),
        }
    }

    fn finding(algorithm: &str, quantum_vulnerable: bool) -> Finding {
        Finding::new(FindingSpec {
            rule_id: "ORION-TEST-001".to_owned(),
            path: "src/quantum.py".to_owned(),
            line: 1,
            column: 1,
            matched_text: algorithm.to_owned(),
            asset_type: AssetType::Algorithm,
            algorithm: algorithm.to_owned(),
            family: "test-family".to_owned(),
            key_size_bits: None,
            quantum_vulnerable,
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

    #[test]
    fn ordinary_algorithms_pass_the_rule_recommendation_through() {
        let rec = recommendation();
        let item = finding("RSA", true);
        assert_eq!(recommend(&item, &meta("asymmetric-encryption", &rec)), rec);
    }

    #[test]
    fn a_quantum_safe_non_pqc_family_still_passes_through() {
        let rec = recommendation();
        let item = finding("AES-256", false);
        assert_eq!(recommend(&item, &meta("symmetric-encryption", &rec)), rec);
    }

    #[test]
    fn already_pqc_uses_the_no_migration_recommendation() {
        let rec = recommendation();
        let item = finding("ML-KEM", false);
        let result = recommend(&item, &meta("pqc-kem", &rec));

        assert_eq!(result.algorithm, "ML-KEM");
        assert_eq!(result.fips_reference, "FIPS 203");
        assert_eq!(
            result.rationale,
            "Already using a NIST-standardized post-quantum algorithm; no migration needed."
        );
        assert!(result.latency_note.is_empty());
        assert_eq!(result.migration_note, "Monitor for future FIPS updates.");
    }

    #[test]
    fn pqc_signature_family_also_uses_the_no_migration_recommendation() {
        let rec = recommendation();
        let item = finding("ML-DSA", false);
        let result = recommend(&item, &meta("pqc-signature", &rec));

        assert_eq!(result.algorithm, "ML-DSA");
        assert_eq!(
            result.rationale,
            "Already using a NIST-standardized post-quantum algorithm; no migration needed."
        );
    }

    #[test]
    fn a_quantum_vulnerable_pqc_family_does_not_take_the_shortcut() {
        let rec = recommendation();
        let item = finding("ML-KEM", true);
        assert_eq!(recommend(&item, &meta("pqc-kem", &rec)), rec);
    }
}
