//! CycloneDX 1.6 CBOM exporter.
//!
//! [`to_cbom`] renders a [`ScanReport`] as a CycloneDX 1.6 BOM whose components
//! are exactly the scored findings. The output shape is specified by
//! `docs/CBOM-CONTRACT.md`: one `cryptographic-asset` component per finding,
//! `orion:` properties always present, and optional `ecdat:` mirrors for
//! legacy parity during 0.x.
//!
//! The exporter is deterministic. Components are sorted by
//! `(path, line, rule id)`, `bom-ref` is the finding's stable id, and
//! `serialNumber` is a UUIDv5 over the sorted finding ids. Only
//! `metadata.timestamp` varies between runs unless `SOURCE_DATE_EPOCH` or
//! [`CbomOptions::timestamp`] fixes it.

use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;
use uuid::Uuid;

use crate::error::{OrionError, Result};
use crate::model::{AssetType, RiskLevel, ScanReport, ScoredFinding};

/// Frozen namespace for the CBOM serial-number UUIDv5.
///
/// Changing this constant changes every serial number, so it must never be
/// altered without an explicit output-contract revision.
const CBOM_SERIAL_NAMESPACE: Uuid = Uuid::from_u128(0x0e6f_7269_6f6e_4f52_894f_4e2d_4342_4f4d);

/// Seconds in one civil day.
const SECONDS_PER_DAY: i64 = 86_400;

/// Keyword-to-primitive table, in legacy classification order.
///
/// Matching is a case-insensitive substring test against the finding's
/// algorithm name. The first match wins. Every value is a member of the
/// official CycloneDX 1.6 `algorithmProperties.primitive` enum.
const PRIMITIVE_RULES: [(&str, &str); 20] = [
    ("sign", "signature"),
    ("dsa", "signature"),
    ("ecdsa", "signature"),
    ("sha", "hash"),
    ("md5", "hash"),
    ("hash", "hash"),
    ("aes", "block-cipher"),
    ("des", "block-cipher"),
    ("blowfish", "block-cipher"),
    ("cast", "block-cipher"),
    ("idea", "block-cipher"),
    ("rc4", "block-cipher"),
    ("chacha", "block-cipher"),
    ("salsa", "block-cipher"),
    ("rsa", "pke"),
    ("dh", "key-agree"),
    ("ecdh", "key-agree"),
    ("key-agreement", "key-agree"),
    ("key-exchange", "key-agree"),
    ("kem", "kem"),
];

/// Inputs that are not carried by a [`ScanReport`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CbomOptions {
    /// Also emit the six `ecdat:` properties with the same values as their
    /// `orion:` counterparts.
    ///
    /// Legacy ECDAT parity during 0.x; defaults to `true`.
    pub compat_ecdat: bool,
    /// Explicit `metadata.timestamp` value.
    ///
    /// When set it is used verbatim, overriding `SOURCE_DATE_EPOCH` and the
    /// wall clock. The value must be an RFC 3339 `date-time` string; callers
    /// providing one are responsible for its validity.
    pub timestamp: Option<String>,
}

impl Default for CbomOptions {
    fn default() -> Self {
        Self {
            compat_ecdat: true,
            timestamp: None,
        }
    }
}

/// Render `report` as a pretty-printed CycloneDX 1.6 CBOM JSON document.
///
/// # Errors
///
/// Returns [`OrionError::InvalidInput`] when `SOURCE_DATE_EPOCH` is set but
/// cannot be parsed, and [`OrionError::Export`] when the document cannot be
/// serialised.
pub fn to_cbom(report: &ScanReport, options: &CbomOptions) -> Result<String> {
    let timestamp = resolve_timestamp(options)?;
    let serial_number = serial_number(report);
    let metadata = Metadata {
        timestamp,
        tools: Tools {
            components: vec![ToolComponent {
                component_type: "application",
                name: "orion".to_owned(),
                version: report.orion_version.clone(),
            }],
        },
        component: MetadataComponent {
            component_type: "application",
            name: report.target.clone(),
        },
    };

    let components = sorted_findings(report)
        .into_iter()
        .map(|scored| build_component(scored, options.compat_ecdat))
        .collect();

    let bom = Bom {
        bom_format: "CycloneDX",
        spec_version: "1.6",
        serial_number,
        version: 1,
        metadata,
        components,
    };

    serde_json::to_string_pretty(&bom)
        .map_err(|error| OrionError::Export(format!("cannot serialise CBOM: {error}")))
}

/// Findings in contract order: `(path, line, rule id)`, then the stable id as
/// a tie-breaker.
fn sorted_findings(report: &ScanReport) -> Vec<&ScoredFinding> {
    let mut findings: Vec<&ScoredFinding> = report.findings.iter().collect();
    findings.sort_by(|left, right| {
        left.finding
            .path
            .cmp(&right.finding.path)
            .then_with(|| left.finding.line.cmp(&right.finding.line))
            .then_with(|| left.finding.rule_id.cmp(&right.finding.rule_id))
            .then_with(|| left.finding.id.cmp(&right.finding.id))
    });
    findings
}

/// `urn:uuid:<UUIDv5>` over the sorted finding ids.
///
/// The name is the sorted ids joined by a single NUL byte, making the serial
/// independent of component order while remaining unambiguous.
fn serial_number(report: &ScanReport) -> String {
    let mut ids: Vec<&str> = report
        .findings
        .iter()
        .map(|scored| scored.finding.id.as_str())
        .collect();
    ids.sort_unstable();

    let mut name = Vec::new();
    for (index, id) in ids.iter().enumerate() {
        if index > 0 {
            name.push(0);
        }
        name.extend_from_slice(id.as_bytes());
    }

    format!("urn:uuid:{}", Uuid::new_v5(&CBOM_SERIAL_NAMESPACE, &name))
}

fn build_component(scored: &ScoredFinding, compat_ecdat: bool) -> Component {
    let finding = &scored.finding;
    let asset_type = asset_type_name(finding.asset_type);
    let algorithm_properties =
        (finding.asset_type == AssetType::Algorithm).then(|| AlgorithmProperties {
            primitive: classify_primitive(&finding.algorithm),
            parameter_set_identifier: finding.key_size_bits.map(|bits| bits.to_string()),
        });

    let values = PropertyValues {
        risk_level: risk_level_name(scored.risk.level),
        quantum_vulnerable: bool_string(finding.quantum_vulnerable),
        classically_broken: bool_string(finding.classically_broken),
        confidence: confidence_string(finding.confidence),
        recommended_algorithm: scored.recommendation.algorithm.clone(),
        fips_reference: scored.recommendation.fips_reference.clone(),
    };

    Component {
        component_type: "cryptographic-asset",
        bom_ref: finding.id.clone(),
        name: finding.algorithm.clone(),
        crypto_properties: CryptoProperties {
            asset_type,
            algorithm_properties,
        },
        evidence: Evidence {
            occurrences: vec![Occurrence {
                location: finding.path.clone(),
                line: finding.line,
            }],
        },
        properties: properties(&values, compat_ecdat),
    }
}

/// The six property name/value pairs, in the contract's canonical order.
struct PropertyValues {
    risk_level: &'static str,
    quantum_vulnerable: &'static str,
    classically_broken: &'static str,
    confidence: String,
    recommended_algorithm: String,
    fips_reference: String,
}

impl PropertyValues {
    fn entries(&self) -> [(&'static str, &str); 6] {
        [
            ("riskLevel", self.risk_level),
            ("quantumVulnerable", self.quantum_vulnerable),
            ("classicallyBroken", self.classically_broken),
            ("confidence", &self.confidence),
            ("recommendedAlgorithm", &self.recommended_algorithm),
            ("fipsReference", &self.fips_reference),
        ]
    }
}

fn properties(values: &PropertyValues, compat_ecdat: bool) -> Vec<Property> {
    let entries = values.entries();
    let capacity = if compat_ecdat { 12 } else { 6 };
    let mut properties = Vec::with_capacity(capacity);

    for (name, value) in entries {
        properties.push(Property {
            name: format!("orion:{name}"),
            value: value.to_owned(),
        });
    }
    if compat_ecdat {
        for (name, value) in entries {
            properties.push(Property {
                name: format!("ecdat:{name}"),
                value: value.to_owned(),
            });
        }
    }

    properties
}

fn bool_string(value: bool) -> &'static str {
    if value { "true" } else { "false" }
}

fn asset_type_name(asset_type: AssetType) -> &'static str {
    match asset_type {
        AssetType::Algorithm => "algorithm",
        AssetType::Certificate => "certificate",
        AssetType::Protocol => "protocol",
        AssetType::RelatedCryptoMaterial => "related-crypto-material",
    }
}

fn risk_level_name(level: RiskLevel) -> &'static str {
    match level {
        RiskLevel::Critical => "critical",
        RiskLevel::High => "high",
        RiskLevel::Medium => "medium",
        RiskLevel::Low => "low",
        RiskLevel::QuantumSafe => "quantum-safe",
    }
}

/// Render `confidence` the way Python's `str(float)` rendered it in legacy
/// output: whole numbers keep a `.0` suffix (`"1.0"`, not `"1"`).
fn confidence_string(confidence: f32) -> String {
    let mut rendered = confidence.to_string();
    if !rendered.contains('.') && !rendered.contains('e') && !rendered.contains('E') {
        rendered.push_str(".0");
    }
    rendered
}

/// Legacy keyword classifier for `algorithmProperties.primitive`.
fn classify_primitive(algorithm: &str) -> &'static str {
    let algorithm = algorithm.to_ascii_lowercase();
    for (keyword, primitive) in PRIMITIVE_RULES {
        if algorithm.contains(keyword) {
            return primitive;
        }
    }
    "unknown"
}

/// Resolve `metadata.timestamp`: explicit option, then `SOURCE_DATE_EPOCH`,
/// then the current wall clock.
fn resolve_timestamp(options: &CbomOptions) -> Result<String> {
    if let Some(timestamp) = &options.timestamp {
        return Ok(timestamp.clone());
    }

    if let Some(value) = std::env::var_os("SOURCE_DATE_EPOCH") {
        let value = value.to_str().ok_or_else(|| {
            OrionError::InvalidInput("SOURCE_DATE_EPOCH must be valid UTF-8".to_owned())
        })?;
        let seconds = value.trim().parse::<i64>().map_err(|_| {
            OrionError::InvalidInput(format!(
                "SOURCE_DATE_EPOCH must be an integer number of seconds, got {value:?}"
            ))
        })?;
        return Ok(format_utc_timestamp(seconds));
    }

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| {
            OrionError::Export(format!("system clock is before the Unix epoch: {error}"))
        })?;
    let seconds = i64::try_from(now.as_secs())
        .map_err(|_| OrionError::Export("system clock is out of range".to_owned()))?;
    Ok(format_utc_timestamp(seconds))
}

/// Format Unix `seconds` as `YYYY-MM-DDTHH:MM:SSZ`.
fn format_utc_timestamp(seconds: i64) -> String {
    let days = seconds.div_euclid(SECONDS_PER_DAY);
    let seconds_of_day = seconds.rem_euclid(SECONDS_PER_DAY);
    let (year, month, day) = civil_from_days(days);
    let hour = seconds_of_day / 3_600;
    let minute = (seconds_of_day % 3_600) / 60;
    let second = seconds_of_day % 60;
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

/// Convert a count of days since 1970-01-01 to a proleptic Gregorian date.
///
/// Howard Hinnant's `civil_from_days`, which is exact for every representable
/// day count.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let days = days + 719_468;
    let era = if days >= 0 { days } else { days - 146_096 } / 146_097;
    let day_of_era = days - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = if month_prime < 10 {
        month_prime + 3
    } else {
        month_prime - 9
    };
    let year = year + if month <= 2 { 1 } else { 0 };

    (year, month as u32, day as u32)
}

// ---------------------------------------------------------------------------
// Serialisation types. Field order mirrors the legacy exporter where it is
// meaningful; `Option` fields are omitted rather than serialised as `null`.
// ---------------------------------------------------------------------------

#[derive(Serialize)]
struct Bom<'a> {
    #[serde(rename = "bomFormat")]
    bom_format: &'a str,
    #[serde(rename = "specVersion")]
    spec_version: &'a str,
    #[serde(rename = "serialNumber")]
    serial_number: String,
    version: u32,
    metadata: Metadata,
    components: Vec<Component>,
}

#[derive(Serialize)]
struct Metadata {
    timestamp: String,
    tools: Tools,
    component: MetadataComponent,
}

#[derive(Serialize)]
struct Tools {
    components: Vec<ToolComponent>,
}

#[derive(Serialize)]
struct ToolComponent {
    #[serde(rename = "type")]
    component_type: &'static str,
    name: String,
    version: String,
}

#[derive(Serialize)]
struct MetadataComponent {
    #[serde(rename = "type")]
    component_type: &'static str,
    name: String,
}

#[derive(Serialize)]
struct Component {
    #[serde(rename = "type")]
    component_type: &'static str,
    #[serde(rename = "bom-ref")]
    bom_ref: String,
    name: String,
    #[serde(rename = "cryptoProperties")]
    crypto_properties: CryptoProperties,
    evidence: Evidence,
    properties: Vec<Property>,
}

#[derive(Serialize)]
struct CryptoProperties {
    #[serde(rename = "assetType")]
    asset_type: &'static str,
    #[serde(
        rename = "algorithmProperties",
        skip_serializing_if = "Option::is_none"
    )]
    algorithm_properties: Option<AlgorithmProperties>,
}

#[derive(Serialize)]
struct AlgorithmProperties {
    primitive: &'static str,
    #[serde(
        rename = "parameterSetIdentifier",
        skip_serializing_if = "Option::is_none"
    )]
    parameter_set_identifier: Option<String>,
}

#[derive(Serialize)]
struct Evidence {
    occurrences: Vec<Occurrence>,
}

#[derive(Serialize)]
struct Occurrence {
    location: String,
    line: u32,
}

#[derive(Serialize)]
struct Property {
    name: String,
    value: String,
}

#[cfg(test)]
mod tests {
    use super::{civil_from_days, classify_primitive, confidence_string, format_utc_timestamp};

    #[test]
    fn primitive_classifier_matches_legacy_keyword_order() {
        assert_eq!(classify_primitive("RSA"), "pke");
        assert_eq!(classify_primitive("AES"), "block-cipher");
        assert_eq!(classify_primitive("ML-KEM"), "kem");
        assert_eq!(classify_primitive("ML-DSA"), "signature");
        assert_eq!(classify_primitive("ECDH"), "key-agree");
        assert_eq!(classify_primitive("SHA-256"), "hash");
        assert_eq!(classify_primitive("Argon2"), "unknown");
    }

    #[test]
    fn confidence_keeps_the_legacy_whole_number_suffix() {
        assert_eq!(confidence_string(1.0), "1.0");
        assert_eq!(confidence_string(0.6), "0.6");
        assert_eq!(confidence_string(0.95), "0.95");
    }

    #[test]
    fn unix_epoch_renders_as_rfc3339_utc() {
        assert_eq!(format_utc_timestamp(0), "1970-01-01T00:00:00Z");
        assert_eq!(format_utc_timestamp(1_700_000_000), "2023-11-14T22:13:20Z");
        assert_eq!(format_utc_timestamp(951_782_400), "2000-02-29T00:00:00Z");
    }

    #[test]
    fn days_convert_across_epoch_boundaries() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(-1), (1969, 12, 31));
        assert_eq!(civil_from_days(19_782), (2024, 2, 29));
    }
}
