//! Typed domain model shared by every later Orion phase.
//!
//! This module contains data types only. It performs no scanning, matching,
//! risk calculation or export work; it defines and validates the values those
//! later phases exchange.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::error::{OrionError, Result};

/// Maximum number of Unicode scalar values retained in
/// [`Finding::matched_text`].
pub const MAX_MATCHED_TEXT_CHARS: usize = 200;

/// CycloneDX-aligned classification of a cryptographic asset.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AssetType {
    /// A cryptographic algorithm or primitive.
    Algorithm,
    /// A certificate.
    Certificate,
    /// A cryptographic protocol.
    Protocol,
    /// Key material, seeds, nonces or other related cryptographic material.
    RelatedCryptoMaterial,
}

/// Mosca risk classification for a finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RiskLevel {
    /// Immediate action required.
    Critical,
    /// Action required soon.
    High,
    /// Action should be planned.
    Medium,
    /// Monitor and schedule a migration.
    Low,
    /// No quantum-specific risk.
    QuantumSafe,
}

/// How a finding was produced.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Method {
    /// Line-oriented regular-expression matching.
    Regex,
    /// Abstract syntax tree analysis.
    Ast,
    /// Dependency manifest inspection.
    Manifest,
    /// Certificate parsing.
    Certificate,
    /// Configuration-file inspection.
    Config,
}

/// Source context in which a match was observed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Context {
    /// Executable source code.
    Code,
    /// A comment.
    Comment,
    /// A string literal.
    StringLiteral,
    /// The surrounding context could not be classified.
    Unknown,
}

/// Inputs accepted by [`Finding::new`].
///
/// The `id` is deliberately absent: it is always derived from the validated,
/// normalised finding via [`Finding::stable_id`].
#[derive(Debug, Clone, PartialEq)]
pub struct FindingSpec {
    /// Stable rule identifier, for example `ORION-RSA-001`.
    pub rule_id: String,
    /// Scan-root-relative path using forward slashes.
    pub path: String,
    /// One-based line number.
    pub line: u32,
    /// One-based column number, counted in Unicode scalar values.
    pub column: u32,
    /// Text that triggered the match; truncated to
    /// [`MAX_MATCHED_TEXT_CHARS`] characters by [`Finding::new`].
    pub matched_text: String,
    /// CycloneDX asset classification.
    pub asset_type: AssetType,
    /// Specific algorithm name, for example `RSA-2048`.
    pub algorithm: String,
    /// Broad algorithm family, for example `RSA`.
    pub family: String,
    /// Key size in bits when it can be determined.
    pub key_size_bits: Option<u32>,
    /// Whether Shor or Grover breaks the asset.
    pub quantum_vulnerable: bool,
    /// Whether the asset is already broken by classical attacks.
    pub classically_broken: bool,
    /// Detection confidence in the inclusive range `0.0..=1.0`.
    pub confidence: f32,
    /// Language of the source file, for example `python`.
    pub language: String,
    /// Detection method that produced the finding.
    pub method: Method,
    /// Source context of the match.
    pub context: Context,
}

/// A single cryptographic artefact discovered by a scan.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Finding {
    /// Deterministic `orf_`-prefixed identifier derived from the finding's
    /// stable identity.
    pub id: String,
    /// Stable rule identifier that produced this finding.
    pub rule_id: String,
    /// Scan-root-relative path using forward slashes.
    pub path: String,
    /// One-based line number.
    pub line: u32,
    /// One-based column number, counted in Unicode scalar values.
    ///
    /// The column identifies the first byte of the match on its line. It is
    /// deliberately not part of [`Finding::stable_id`], so adding it cannot
    /// change existing identifiers.
    pub column: u32,
    /// Text that triggered the match, at most [`MAX_MATCHED_TEXT_CHARS`]
    /// characters long and always truncated on a character boundary.
    pub matched_text: String,
    /// CycloneDX asset classification.
    pub asset_type: AssetType,
    /// Specific algorithm name.
    pub algorithm: String,
    /// Broad algorithm family.
    pub family: String,
    /// Key size in bits when it can be determined.
    pub key_size_bits: Option<u32>,
    /// Whether Shor or Grover breaks the asset.
    pub quantum_vulnerable: bool,
    /// Whether the asset is already broken by classical attacks.
    pub classically_broken: bool,
    /// Detection confidence in the inclusive range `0.0..=1.0`.
    pub confidence: f32,
    /// Language of the source file.
    pub language: String,
    /// Detection method that produced the finding.
    pub method: Method,
    /// Source context of the match.
    pub context: Context,
}

impl Finding {
    /// Validate `spec`, truncate its matched text and build a finding.
    ///
    /// # Errors
    ///
    /// Returns [`OrionError::InvalidInput`] when `line` or `column` is zero or
    /// when `confidence` is outside the inclusive range `0.0..=1.0` (including
    /// `NaN`).
    pub fn new(spec: FindingSpec) -> Result<Self> {
        if spec.line == 0 {
            return Err(OrionError::InvalidInput(
                "line must be greater than zero".to_owned(),
            ));
        }
        if spec.column == 0 {
            return Err(OrionError::InvalidInput(
                "column must be greater than zero".to_owned(),
            ));
        }
        if !(0.0..=1.0).contains(&spec.confidence) {
            let confidence = spec.confidence;
            return Err(OrionError::InvalidInput(format!(
                "confidence must be within 0.0..=1.0, got {confidence}"
            )));
        }

        let matched_text =
            truncate_on_char_boundary(&spec.matched_text, MAX_MATCHED_TEXT_CHARS).to_owned();
        let id = Self::stable_id(&spec.rule_id, &spec.path, spec.line, &matched_text);

        Ok(Self {
            id,
            rule_id: spec.rule_id,
            path: spec.path,
            line: spec.line,
            column: spec.column,
            matched_text,
            asset_type: spec.asset_type,
            algorithm: spec.algorithm,
            family: spec.family,
            key_size_bits: spec.key_size_bits,
            quantum_vulnerable: spec.quantum_vulnerable,
            classically_broken: spec.classically_broken,
            confidence: spec.confidence,
            language: spec.language,
            method: spec.method,
            context: spec.context,
        })
    }

    /// Derive the deterministic finding identifier.
    ///
    /// The identifier is `orf_` followed by the first 16 hex characters of the
    /// SHA-256 digest over `rule_id`, `path`, `line` (rendered in decimal) and
    /// `matched_text`, each separated by a single NUL byte.
    ///
    /// `column`, `context` and `confidence` are deliberately excluded: adding
    /// or refining them must never renumber existing findings.
    #[must_use]
    pub fn stable_id(rule_id: &str, path: &str, line: u32, matched_text: &str) -> String {
        let mut hasher = Sha256::new();
        hasher.update(rule_id.as_bytes());
        hasher.update([0]);
        hasher.update(path.as_bytes());
        hasher.update([0]);
        hasher.update(line.to_string().as_bytes());
        hasher.update([0]);
        hasher.update(matched_text.as_bytes());

        let mut digest = hex::encode(hasher.finalize());
        digest.truncate(16);
        format!("orf_{digest}")
    }
}

/// Return the first `max_chars` Unicode scalar values of `text`.
///
/// The returned slice always ends on a UTF-8 character boundary.
fn truncate_on_char_boundary(text: &str, max_chars: usize) -> &str {
    text.char_indices()
        .nth(max_chars)
        .map_or(text, |(byte_index, _)| &text[..byte_index])
}

/// A Mosca risk assessment for one finding.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Risk {
    /// Estimated time to migrate away from the asset (X), in years.
    pub migration_time_years: f64,
    /// How long protected data must remain secret (Y), in years.
    pub shelf_life_years: f64,
    /// Estimated time until a cryptographically relevant quantum computer (Z),
    /// in years.
    pub threat_horizon_years: f64,
    /// `(X + Y) / Z`; values greater than or equal to `1.0` violate Mosca's
    /// inequality.
    pub urgency_ratio: f64,
    /// Classified severity.
    pub level: RiskLevel,
    /// Whether `urgency_ratio >= 1.0`.
    pub mosca_violation: bool,
}

impl Risk {
    /// Build a validated risk assessment.
    ///
    /// # Errors
    ///
    /// Returns [`OrionError::InvalidInput`] when `urgency_ratio` is negative or
    /// `NaN`, or when `mosca_violation` disagrees with
    /// `urgency_ratio >= 1.0`. This mirrors the legacy model's consistency
    /// checks.
    pub fn new(
        migration_time_years: f64,
        shelf_life_years: f64,
        threat_horizon_years: f64,
        urgency_ratio: f64,
        level: RiskLevel,
        mosca_violation: bool,
    ) -> Result<Self> {
        if urgency_ratio.is_nan() || urgency_ratio < 0.0 {
            return Err(OrionError::InvalidInput(format!(
                "urgency_ratio must be non-negative, got {urgency_ratio}"
            )));
        }

        let expected_violation = urgency_ratio >= 1.0;
        if mosca_violation != expected_violation {
            return Err(OrionError::InvalidInput(format!(
                "mosca_violation ({mosca_violation}) contradicts urgency_ratio \
                 ({urgency_ratio}); expected {expected_violation}"
            )));
        }

        Ok(Self {
            migration_time_years,
            shelf_life_years,
            threat_horizon_years,
            urgency_ratio,
            level,
            mosca_violation,
        })
    }
}

/// A post-quantum migration recommendation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Recommendation {
    /// Recommended replacement algorithm.
    pub algorithm: String,
    /// FIPS standard or other normative reference.
    pub fips_reference: String,
    /// Why this algorithm is recommended.
    pub rationale: String,
    /// Advisory about latency or performance impact.
    pub latency_note: String,
    /// Advisory about migration complexity.
    pub migration_note: String,
}

/// A finding joined with its risk assessment and recommendation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScoredFinding {
    /// The detected cryptographic artefact.
    pub finding: Finding,
    /// Risk assessment for the finding.
    pub risk: Risk,
    /// Migration recommendation for the finding.
    pub recommendation: Recommendation,
}

/// Complete result of a scan.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScanReport {
    /// Orion version that produced the report.
    pub orion_version: String,
    /// Path or URL that was scanned.
    pub target: String,
    /// Number of files examined.
    pub files_scanned: u64,
    /// Scored findings in scan order until [`ScanReport::sort_findings`] is
    /// called.
    pub findings: Vec<ScoredFinding>,
}

impl ScanReport {
    /// Create an empty report for `target`.
    #[must_use]
    pub fn new(orion_version: impl Into<String>, target: impl Into<String>) -> Self {
        Self {
            orion_version: orion_version.into(),
            target: target.into(),
            files_scanned: 0,
            findings: Vec::new(),
        }
    }

    /// Sort findings by `(path, line, rule_id)` in ascending order.
    pub fn sort_findings(&mut self) {
        self.findings.sort_by(|left, right| {
            left.finding
                .path
                .cmp(&right.finding.path)
                .then_with(|| left.finding.line.cmp(&right.finding.line))
                .then_with(|| left.finding.rule_id.cmp(&right.finding.rule_id))
        });
    }
}

#[cfg(test)]
mod tests {
    use super::{
        AssetType, Context, Finding, FindingSpec, MAX_MATCHED_TEXT_CHARS, Method, Recommendation,
        Risk, RiskLevel, ScanReport, ScoredFinding,
    };
    use crate::error::OrionError;

    fn sample_spec() -> FindingSpec {
        FindingSpec {
            rule_id: "ORION-RSA-001".to_owned(),
            path: "src/crypto.py".to_owned(),
            line: 12,
            column: 18,
            matched_text: "RSA.generate(".to_owned(),
            asset_type: AssetType::Algorithm,
            algorithm: "RSA-2048".to_owned(),
            family: "RSA".to_owned(),
            key_size_bits: Some(2048),
            quantum_vulnerable: true,
            classically_broken: false,
            confidence: 0.95,
            language: "python".to_owned(),
            method: Method::Regex,
            context: Context::Code,
        }
    }

    fn sample_finding() -> Finding {
        Finding::new(sample_spec()).expect("sample finding must be valid")
    }

    fn sample_risk() -> Risk {
        Risk::new(
            0.5,
            10.0,
            4.5,
            2.333_333_333_333_333_5,
            RiskLevel::Critical,
            true,
        )
        .expect("sample risk must be valid")
    }

    fn sample_recommendation() -> Recommendation {
        Recommendation {
            algorithm: "ML-KEM (FIPS 203)".to_owned(),
            fips_reference: "FIPS 203".to_owned(),
            rationale: "Quantum-resistant key encapsulation.".to_owned(),
            latency_note: "Comparable to RSA key exchange.".to_owned(),
            migration_note: "Requires a hybrid rollout.".to_owned(),
        }
    }

    fn finding_at(rule_id: &str, path: &str, line: u32) -> Finding {
        let mut spec = sample_spec();
        spec.rule_id = rule_id.to_owned();
        spec.path = path.to_owned();
        spec.line = line;
        spec.matched_text = format!("{rule_id}-text");
        Finding::new(spec).expect("test finding must be valid")
    }

    #[test]
    fn serde_round_trip_preserves_every_model() {
        let finding = sample_finding();
        let risk = sample_risk();
        let recommendation = sample_recommendation();
        let scored = ScoredFinding {
            finding: finding.clone(),
            risk: risk.clone(),
            recommendation: recommendation.clone(),
        };
        let mut report = ScanReport::new("0.1.0-dev", "demo_repo");
        report.files_scanned = 4;
        report.findings.push(scored);

        let finding_json = serde_json::to_string(&finding).expect("finding serialises");
        let risk_json = serde_json::to_string(&risk).expect("risk serialises");
        let recommendation_json =
            serde_json::to_string(&recommendation).expect("recommendation serialises");
        let report_json = serde_json::to_string(&report).expect("report serialises");

        assert_eq!(
            serde_json::from_str::<Finding>(&finding_json).expect("finding deserialises"),
            finding
        );
        assert_eq!(
            serde_json::from_str::<Risk>(&risk_json).expect("risk deserialises"),
            risk
        );
        assert_eq!(
            serde_json::from_str::<Recommendation>(&recommendation_json)
                .expect("recommendation deserialises"),
            recommendation
        );
        assert_eq!(
            serde_json::from_str::<ScanReport>(&report_json).expect("report deserialises"),
            report
        );

        assert_eq!(
            serde_json::to_string(&finding.asset_type).expect("asset type serialises"),
            "\"algorithm\""
        );
        assert_eq!(
            serde_json::to_string(&AssetType::RelatedCryptoMaterial)
                .expect("asset type serialises"),
            "\"related-crypto-material\""
        );
        assert_eq!(
            serde_json::to_string(&risk.level).expect("risk level serialises"),
            "\"critical\""
        );
        assert_eq!(
            serde_json::to_string(&RiskLevel::QuantumSafe).expect("risk level serialises"),
            "\"quantum-safe\""
        );
        assert_eq!(
            serde_json::to_string(&finding.method).expect("method serialises"),
            "\"regex\""
        );
        assert_eq!(
            serde_json::to_string(&Method::Ast).expect("method serialises"),
            "\"ast\""
        );
        assert_eq!(
            serde_json::to_string(&finding.context).expect("context serialises"),
            "\"code\""
        );
        assert_eq!(
            serde_json::to_string(&Context::StringLiteral).expect("context serialises"),
            "\"string-literal\""
        );
    }

    #[test]
    fn stable_id_is_deterministic_and_line_sensitive() {
        let first = Finding::stable_id("ORION-RSA-001", "src/crypto.py", 12, "RSA.generate(");
        let second = Finding::stable_id("ORION-RSA-001", "src/crypto.py", 12, "RSA.generate(");

        assert_eq!(first, second);
        assert!(first.starts_with("orf_"));
        assert_eq!(first.len(), 20);
        assert!(
            first[4..]
                .chars()
                .all(|character| character.is_ascii_hexdigit())
        );

        let other_line = Finding::stable_id("ORION-RSA-001", "src/crypto.py", 13, "RSA.generate(");
        assert_ne!(first, other_line);
    }

    #[test]
    fn matched_text_is_truncated_on_a_multibyte_boundary() {
        let matched_text = "é".repeat(500);
        assert_eq!(matched_text.chars().count(), 500);
        assert_eq!(matched_text.len(), 1_000);

        let mut spec = sample_spec();
        spec.matched_text = matched_text;
        let finding = Finding::new(spec).expect("long matched text must still be valid");

        assert_eq!(finding.matched_text.chars().count(), MAX_MATCHED_TEXT_CHARS);
        assert_eq!(finding.matched_text.len(), 400);
        assert!(
            finding
                .matched_text
                .chars()
                .all(|character| character == 'é')
        );
        assert_eq!(
            finding.id,
            Finding::stable_id(
                &finding.rule_id,
                &finding.path,
                finding.line,
                &finding.matched_text
            )
        );
    }

    #[test]
    fn invalid_confidence_and_line_are_rejected() {
        for confidence in [-0.01, 1.01, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let mut spec = sample_spec();
            spec.confidence = confidence;
            assert!(
                matches!(
                    Finding::new(spec),
                    Err(OrionError::InvalidInput(message))
                        if message.starts_with("confidence must be within")
                ),
                "confidence {confidence} must be rejected"
            );
        }

        let mut spec = sample_spec();
        spec.line = 0;
        assert!(matches!(
            Finding::new(spec),
            Err(OrionError::InvalidInput(message))
                if message == "line must be greater than zero"
        ));

        let mut spec = sample_spec();
        spec.column = 0;
        assert!(matches!(
            Finding::new(spec),
            Err(OrionError::InvalidInput(message))
                if message == "column must be greater than zero"
        ));
    }

    #[test]
    fn column_does_not_change_the_stable_id() {
        let first = sample_finding();

        let mut spec = sample_spec();
        spec.column = 1;
        let second = Finding::new(spec).expect("column change must stay valid");
        assert_ne!(first.column, second.column);
        assert_eq!(first.id, second.id);
    }

    #[test]
    fn mosca_violation_must_match_urgency_ratio() {
        let inconsistent_high = Risk::new(0.5, 10.0, 4.5, 1.2, RiskLevel::Critical, false);
        assert!(matches!(
            inconsistent_high,
            Err(OrionError::InvalidInput(message)) if message.contains("mosca_violation")
        ));

        let inconsistent_low = Risk::new(0.5, 10.0, 4.5, 0.8, RiskLevel::Low, true);
        assert!(matches!(
            inconsistent_low,
            Err(OrionError::InvalidInput(message)) if message.contains("mosca_violation")
        ));

        let boundary = Risk::new(0.5, 10.0, 4.5, 1.0, RiskLevel::Critical, true);
        assert!(boundary.is_ok());

        let negative = Risk::new(0.5, 10.0, 4.5, -0.1, RiskLevel::Low, false);
        assert!(matches!(
            negative,
            Err(OrionError::InvalidInput(message))
                if message.starts_with("urgency_ratio must be non-negative")
        ));
    }

    #[test]
    fn report_sorts_by_path_line_and_rule_id() {
        let scored = |finding: Finding| ScoredFinding {
            finding,
            risk: sample_risk(),
            recommendation: sample_recommendation(),
        };

        let mut report = ScanReport::new("0.1.0-dev", "demo_repo");
        report.findings = vec![
            scored(finding_at("ORION-RSA-001", "src/b.py", 2)),
            scored(finding_at("ORION-AES-001", "src/a.py", 9)),
            scored(finding_at("ORION-RSA-002", "src/a.py", 9)),
            scored(finding_at("ORION-RSA-001", "src/a.py", 9)),
            scored(finding_at("ORION-RSA-001", "src/a.py", 1)),
        ];

        report.sort_findings();

        let order: Vec<(&str, u32, &str)> = report
            .findings
            .iter()
            .map(|item| {
                (
                    item.finding.path.as_str(),
                    item.finding.line,
                    item.finding.rule_id.as_str(),
                )
            })
            .collect();
        assert_eq!(
            order,
            vec![
                ("src/a.py", 1, "ORION-RSA-001"),
                ("src/a.py", 9, "ORION-AES-001"),
                ("src/a.py", 9, "ORION-RSA-001"),
                ("src/a.py", 9, "ORION-RSA-002"),
                ("src/b.py", 2, "ORION-RSA-001"),
            ]
        );
    }
}
