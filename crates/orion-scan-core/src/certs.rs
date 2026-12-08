//! Certificate and private-key detection.
//!
//! PEM blocks are located line by line and decoded with the [`pem`] crate;
//! X.509 structures are parsed with [`x509_parser`]. Certificate findings carry
//! metadata only: the public-key algorithm with its key size and the signature
//! algorithm. Private-key blocks are validated but their contents are dropped
//! immediately: only the PEM label is recorded, never key material.
//!
//! Malformed input is never an error. A block that does not decode, or a
//! certificate that does not parse, simply produces no finding.

use std::fs;
use std::path::Path;

use x509_parser::certificate::X509Certificate;
use x509_parser::parse_x509_certificate;
use x509_parser::prelude::FromDer;
use x509_parser::public_key::{PublicKey, RSAPublicKey};
use x509_parser::x509::SubjectPublicKeyInfo;

use crate::error::{OrionError, Result};
use crate::model::{AssetType, Context, Finding, FindingSpec, Method};
use crate::scanner::{FileContext, Scanner};

/// Stable rule id shared by every certificate and private-key finding.
pub const CERT_RULE_ID: &str = "ORION-CERT-001";

/// Confidence assigned to a successfully parsed certificate or key block.
pub const CERT_CONFIDENCE: f32 = 1.0;

/// PEM labels whose contents are X.509 certificates.
const CERTIFICATE_LABELS: &[&str] = &["CERTIFICATE", "X509 CERTIFICATE", "TRUSTED CERTIFICATE"];

/// File extensions whose contents may be binary DER. The walker lets these
/// through even when their leading bytes look binary.
const CERTIFICATE_EXTENSIONS: &[&str] = &["cer", "crt", "der", "p12", "pem", "pfx"];

const PEM_BEGIN: &str = "-----BEGIN ";
const PEM_END: &str = "-----END ";
const PEM_DASHES: &str = "-----";
const PRIVATE_KEY_MARKER: &str = "PRIVATE KEY";

/// One certificate or private-key artefact discovered in a file.
///
/// Path-free on purpose: [`CertScanner`] attaches the path, language and
/// method. Private-key assets never carry anything derived from the key body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CertAsset {
    /// One-based line of the opening PEM label, or 1 for DER input.
    pub line: u32,
    /// Safe, human-readable description: a PEM label plus algorithm name.
    pub matched_text: String,
    /// CycloneDX asset classification.
    pub asset_type: AssetType,
    /// Specific algorithm name, for example `RSA` or `ECDSA`.
    pub algorithm: String,
    /// Broad algorithm family, for example `RSA`.
    pub family: String,
    /// Key size in bits when the certificate exposes it.
    pub key_size_bits: Option<u32>,
    /// Whether Shor or Grover breaks the asset.
    pub quantum_vulnerable: bool,
    /// Whether the asset is already broken by classical attacks.
    pub classically_broken: bool,
}

/// Parse every PEM block in `text`.
///
/// Certificate blocks yield two assets each: the public-key algorithm and the
/// signature algorithm. Blocks labelled `*PRIVATE KEY` yield one
/// [`AssetType::RelatedCryptoMaterial`] asset whose `matched_text` is the
/// label only. Unsupported labels and malformed blocks are ignored.
#[must_use]
pub fn parse_pem(text: &str) -> Vec<CertAsset> {
    let mut assets = Vec::new();

    for block in pem_blocks(text) {
        // Decode only to validate the envelope. For private keys the decoded
        // bytes are dropped at the end of this statement and never copied.
        let Ok(decoded) = pem::parse(&block.encoded) else {
            continue;
        };
        let tag = decoded.tag();
        if tag != block.label || !is_safe_label(tag) {
            continue;
        }

        if tag.contains(PRIVATE_KEY_MARKER) {
            assets.push(private_key_asset(tag, block.line));
            continue;
        }

        if !CERTIFICATE_LABELS.contains(&tag) {
            continue;
        }

        let Ok((_, certificate)) = parse_x509_certificate(decoded.contents()) else {
            continue;
        };
        assets.extend(certificate_assets(&certificate, block.line, "CERTIFICATE"));
    }

    assets
}

/// Parse a DER-encoded X.509 certificate.
///
/// Returns an empty list when `bytes` is not a certificate; malformed input is
/// never an error.
#[must_use]
pub fn parse_der_certificate(bytes: &[u8]) -> Vec<CertAsset> {
    let Ok((_, certificate)) = parse_x509_certificate(bytes) else {
        return Vec::new();
    };
    certificate_assets(&certificate, 1, "DER CERTIFICATE")
}

/// Whether `path` has an extension that may hold binary DER data.
#[must_use]
pub(crate) fn is_certificate_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            CERTIFICATE_EXTENSIONS
                .iter()
                .any(|known| extension.eq_ignore_ascii_case(known))
        })
}

/// Scanner that reports certificates and private keys embedded in files.
///
/// PEM blocks are detected in any text file, including source-code string
/// literals. Files whose extension can hold DER are re-read as bytes and parsed
/// as a single certificate.
#[derive(Debug, Clone, Copy, Default)]
pub struct CertScanner;

impl CertScanner {
    /// Build the certificate scanner.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }
}

impl Scanner for CertScanner {
    fn id(&self) -> &'static str {
        "certs"
    }

    fn scan_file(&self, ctx: &FileContext<'_>, sink: &mut Vec<Finding>) -> Result<()> {
        let mut assets = parse_pem(ctx.text);

        // DER is binary, so it cannot be recovered from the lossy UTF-8 text.
        // Only re-read files that could be DER; every other file is skipped
        // after the cheap PEM scan above.
        if assets.is_empty() && is_certificate_extension(Path::new(ctx.rel_path)) {
            let bytes =
                fs::read(ctx.abs_path).map_err(|error| OrionError::io(ctx.abs_path, error))?;
            assets = parse_der_certificate(&bytes);
        }

        for asset in assets {
            sink.push(Finding::new(FindingSpec {
                rule_id: CERT_RULE_ID.to_owned(),
                path: ctx.rel_path.to_owned(),
                line: asset.line,
                column: 1,
                matched_text: asset.matched_text,
                asset_type: asset.asset_type,
                algorithm: asset.algorithm,
                family: asset.family,
                key_size_bits: asset.key_size_bits,
                quantum_vulnerable: asset.quantum_vulnerable,
                classically_broken: asset.classically_broken,
                confidence: CERT_CONFIDENCE,
                language: match asset.asset_type {
                    AssetType::RelatedCryptoMaterial => "pem".to_owned(),
                    _ => "certificate".to_owned(),
                },
                method: Method::Certificate,
                context: Context::Unknown,
            })?);
        }

        Ok(())
    }
}

/// A PEM block located in the source text.
struct PemBlock<'a> {
    /// Label between `BEGIN` and the closing dashes, trimmed.
    label: &'a str,
    /// One-based line of the `BEGIN` marker.
    line: u32,
    /// Normalised block text handed to [`pem::parse`].
    encoded: String,
}

/// Collect well-formed PEM blocks, preserving their opening line numbers.
///
/// A block without a matching `END` label is discarded. Only the first `END`
/// after a `BEGIN` is considered, so nested or interleaved blocks cannot
/// extend a block past its terminator.
fn pem_blocks(text: &str) -> Vec<PemBlock<'_>> {
    let mut blocks = Vec::new();
    let mut lines = text.lines().enumerate();

    while let Some((index, line)) = lines.next() {
        let Some(label) = pem_label(line.trim(), PEM_BEGIN) else {
            continue;
        };
        if label.is_empty() {
            continue;
        }

        let mut body = String::new();
        let mut closed = false;
        for (_, body_line) in lines.by_ref() {
            if let Some(end_label) = pem_label(body_line.trim(), PEM_END) {
                closed = end_label == label;
                break;
            }
            if !body.is_empty() {
                body.push('\n');
            }
            body.push_str(body_line.trim());
        }
        if !closed {
            continue;
        }

        let encoded =
            format!("{PEM_BEGIN}{label}{PEM_DASHES}\n{body}\n{PEM_END}{label}{PEM_DASHES}\n");
        blocks.push(PemBlock {
            label,
            line: u32::try_from(index.saturating_add(1)).unwrap_or(u32::MAX),
            encoded,
        });
    }

    blocks
}

/// Return the label of a `-----BEGIN <label>-----` or `-----END <label>-----` line.
fn pem_label<'a>(line: &'a str, marker: &str) -> Option<&'a str> {
    line.strip_prefix(marker)?
        .strip_suffix(PEM_DASHES)
        .map(str::trim)
}

/// Whether a PEM label is safe to record verbatim.
///
/// Labels come from untrusted files, so only printable ASCII letters, digits,
/// spaces and hyphens are accepted. This keeps control characters and markup
/// out of findings.
fn is_safe_label(label: &str) -> bool {
    !label.is_empty()
        && label
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b' ' || byte == b'-')
}

/// Build the single finding emitted for a private-key block.
fn private_key_asset(label: &str, line: u32) -> CertAsset {
    let (algorithm, family) = if label.contains("RSA") {
        ("RSA", "RSA")
    } else if label.contains("EC") {
        ("ECDSA", "ECDSA")
    } else if label.contains("ED25519") {
        ("Ed25519", "Ed25519")
    } else {
        // PKCS#8 labels hide the algorithm; the key body is never inspected.
        ("UNKNOWN", "PRIVATE KEY")
    };

    CertAsset {
        line,
        matched_text: label.to_owned(),
        asset_type: AssetType::RelatedCryptoMaterial,
        algorithm: algorithm.to_owned(),
        family: family.to_owned(),
        key_size_bits: None,
        quantum_vulnerable: true,
        classically_broken: false,
    }
}

/// Build the public-key and signature findings for one certificate.
fn certificate_assets(
    certificate: &X509Certificate<'_>,
    line: u32,
    prefix: &str,
) -> Vec<CertAsset> {
    let public = public_key_asset(certificate.public_key());
    let signature = signature_asset(&certificate.signature_algorithm.algorithm.to_id_string());

    vec![
        CertAsset {
            line,
            matched_text: format!("{prefix} public-key {}", public.algorithm),
            asset_type: AssetType::Certificate,
            algorithm: public.algorithm.to_owned(),
            family: public.family.to_owned(),
            key_size_bits: public.key_size_bits,
            quantum_vulnerable: public.quantum_vulnerable,
            classically_broken: false,
        },
        CertAsset {
            line,
            matched_text: format!("{prefix} signature {}", signature.name),
            asset_type: AssetType::Certificate,
            algorithm: signature.family.to_owned(),
            family: signature.family.to_owned(),
            key_size_bits: None,
            // Every signature algorithm recognised here is a pre-quantum
            // scheme: RSA, (EC)DSA and EdDSA are all broken by Shor.
            quantum_vulnerable: true,
            classically_broken: signature.classically_broken,
        },
    ]
}

/// Algorithm metadata for a certificate public key.
struct PublicKeyAsset {
    algorithm: &'static str,
    family: &'static str,
    key_size_bits: Option<u32>,
    quantum_vulnerable: bool,
}

/// Classify a `SubjectPublicKeyInfo` by its algorithm OID.
///
/// Unknown algorithms are reported as `UNKNOWN` and treated as
/// quantum-vulnerable, the conservative choice for risk reporting.
fn public_key_asset(spki: &SubjectPublicKeyInfo<'_>) -> PublicKeyAsset {
    let oid = spki.algorithm.algorithm.to_id_string();

    match oid.as_str() {
        // rsaEncryption and RSASSA-PSS both carry an RSAPublicKey.
        "1.2.840.113549.1.1.1" | "1.2.840.113549.1.1.10" => PublicKeyAsset {
            algorithm: "RSA",
            family: "RSA",
            key_size_bits: rsa_modulus_bits(spki),
            quantum_vulnerable: true,
        },
        // id-ecPublicKey. Certificates use this for ECDSA and ECDH keys; the
        // finding names the signature family Orion reports elsewhere.
        "1.2.840.10045.2.1" => PublicKeyAsset {
            algorithm: "ECDSA",
            family: "ECDSA",
            key_size_bits: ec_key_bits(spki),
            quantum_vulnerable: true,
        },
        "1.3.101.112" => PublicKeyAsset {
            algorithm: "Ed25519",
            family: "Ed25519",
            key_size_bits: None,
            quantum_vulnerable: true,
        },
        "1.3.101.113" => PublicKeyAsset {
            algorithm: "Ed448",
            family: "Ed448",
            key_size_bits: None,
            quantum_vulnerable: true,
        },
        "1.2.840.10040.4.1" => PublicKeyAsset {
            algorithm: "DSA",
            family: "DSA",
            key_size_bits: None,
            quantum_vulnerable: true,
        },
        _ => PublicKeyAsset {
            algorithm: "UNKNOWN",
            family: "UNKNOWN",
            key_size_bits: None,
            quantum_vulnerable: true,
        },
    }
}

/// Signature algorithm metadata.
struct SignatureAsset {
    /// Display name used in `matched_text`, for example `sha1WithRSAEncryption`.
    name: &'static str,
    /// Algorithm family reported in the finding, for example `RSA`.
    family: &'static str,
    classically_broken: bool,
}

/// Classify a signature algorithm by its dotted OID.
///
/// SHA-1, MD5 and MD4 signatures are classically broken because collisions are
/// practical. Unknown OIDs are reported as `unknown` and are not claimed to be
/// classically broken.
fn signature_asset(oid: &str) -> SignatureAsset {
    match oid {
        "1.2.840.113549.1.1.2" => signature("md2WithRSAEncryption", "RSA", true),
        "1.2.840.113549.1.1.3" => signature("md4WithRSAEncryption", "RSA", true),
        "1.2.840.113549.1.1.4" => signature("md5WithRSAEncryption", "RSA", true),
        "1.2.840.113549.1.1.5" => signature("sha1WithRSAEncryption", "RSA", true),
        "1.2.840.113549.1.1.11" => signature("sha256WithRSAEncryption", "RSA", false),
        "1.2.840.113549.1.1.12" => signature("sha384WithRSAEncryption", "RSA", false),
        "1.2.840.113549.1.1.13" => signature("sha512WithRSAEncryption", "RSA", false),
        "1.2.840.113549.1.1.14" => signature("sha224WithRSAEncryption", "RSA", false),
        "1.2.840.113549.1.1.10" => signature("RSASSA-PSS", "RSA", false),
        "1.2.840.10040.4.3" => signature("dsa-with-SHA1", "DSA", true),
        "2.16.840.1.101.3.4.3.1" => signature("dsa-with-SHA224", "DSA", false),
        "2.16.840.1.101.3.4.3.2" => signature("dsa-with-SHA256", "DSA", false),
        "1.2.840.10045.4.1" => signature("ecdsa-with-SHA1", "ECDSA", true),
        "1.2.840.10045.4.3.1" => signature("ecdsa-with-SHA224", "ECDSA", false),
        "1.2.840.10045.4.3.2" => signature("ecdsa-with-SHA256", "ECDSA", false),
        "1.2.840.10045.4.3.3" => signature("ecdsa-with-SHA384", "ECDSA", false),
        "1.2.840.10045.4.3.4" => signature("ecdsa-with-SHA512", "ECDSA", false),
        "1.3.101.112" => signature("Ed25519", "Ed25519", false),
        "1.3.101.113" => signature("Ed448", "Ed448", false),
        _ => signature("unknown", "UNKNOWN", false),
    }
}

const fn signature(
    name: &'static str,
    family: &'static str,
    classically_broken: bool,
) -> SignatureAsset {
    SignatureAsset {
        name,
        family,
        classically_broken,
    }
}

/// Return the RSA modulus size in bits.
fn rsa_modulus_bits(spki: &SubjectPublicKeyInfo<'_>) -> Option<u32> {
    if let Ok(PublicKey::RSA(key)) = spki.parsed() {
        return modulus_bits(key.modulus);
    }

    // RSASSA-PSS keys are not recognised by `parsed`; the BIT STRING still
    // contains a plain `RSAPublicKey`.
    let (_, key) = RSAPublicKey::from_der(&spki.subject_public_key.data).ok()?;
    modulus_bits(key.modulus)
}

/// Return the bit length of a big-endian RSA modulus, ignoring sign padding.
fn modulus_bits(modulus: &[u8]) -> Option<u32> {
    let first_significant = modulus.iter().position(|byte| *byte != 0)?;
    let significant = modulus.get(first_significant..)?;
    let leading = significant.first()?.leading_zeros();
    let remaining_bytes = u32::try_from(significant.len().saturating_sub(1)).ok()?;
    Some(remaining_bytes * 8 + (8 - leading))
}

/// Return the elliptic-curve size in bits.
///
/// Named curves are authoritative because a P-521 point encodes 528 bits of
/// coordinates; the point itself is only a fallback for unnamed curves.
fn ec_key_bits(spki: &SubjectPublicKeyInfo<'_>) -> Option<u32> {
    if let Some(bits) = curve_bits(spki) {
        return Some(bits);
    }

    if let Ok(PublicKey::EC(point)) = spki.parsed()
        && let Ok(bits) = u32::try_from(point.key_size())
        && bits > 0
    {
        return Some(bits);
    }

    None
}

/// Map a named curve OID to its size when the point itself is unhelpful.
fn curve_bits(spki: &SubjectPublicKeyInfo<'_>) -> Option<u32> {
    let parameters = spki.algorithm.parameters.as_ref()?;
    let oid = parameters.as_oid().ok()?;
    match oid.to_id_string().as_str() {
        "1.2.840.10045.3.1.7" | "1.3.132.0.10" => Some(256),
        "1.3.132.0.34" => Some(384),
        "1.3.132.0.35" => Some(521),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{AssetType, parse_pem};

    #[test]
    fn private_key_blocks_report_only_their_label() {
        let text =
            "prefix\n-----BEGIN RSA PRIVATE KEY-----\nc2VjcmV0\n-----END RSA PRIVATE KEY-----\n";
        let assets = parse_pem(text);

        assert_eq!(assets.len(), 1);
        let asset = &assets[0];
        assert_eq!(asset.line, 2);
        assert_eq!(asset.matched_text, "RSA PRIVATE KEY");
        assert_eq!(asset.asset_type, AssetType::RelatedCryptoMaterial);
        assert_eq!(asset.algorithm, "RSA");
        assert!(!asset.matched_text.contains("c2VjcmV0"));
    }

    #[test]
    fn malformed_or_unterminated_blocks_produce_nothing() {
        assert!(
            parse_pem("-----BEGIN PRIVATE KEY-----\nnot base64!\n-----END PRIVATE KEY-----\n")
                .is_empty()
        );
        assert!(parse_pem("-----BEGIN PRIVATE KEY-----\nc2VjcmV0\n").is_empty());
        assert!(
            parse_pem("-----BEGIN PRIVATE KEY-----\nc2VjcmV0\n-----END CERTIFICATE-----\n")
                .is_empty()
        );
    }

    #[test]
    fn unsupported_labels_and_untrusted_characters_are_ignored() {
        assert!(
            parse_pem("-----BEGIN PUBLIC KEY-----\nc2VjcmV0\n-----END PUBLIC KEY-----\n")
                .is_empty()
        );
        assert!(
            parse_pem(
                "-----BEGIN PRIVATE\u{1b}KEY-----\nc2VjcmV0\n-----END PRIVATE\u{1b}KEY-----\n"
            )
            .is_empty()
        );
    }

    #[test]
    fn every_block_keeps_its_own_line() {
        let text = "\n\n-----BEGIN PRIVATE KEY-----\nc2VjcmV0\n-----END PRIVATE KEY-----\n\
                    \n-----BEGIN EC PRIVATE KEY-----\nc2VjcmV0\n-----END EC PRIVATE KEY-----\n";
        let assets = parse_pem(text);

        assert_eq!(assets.len(), 2);
        assert_eq!(assets[0].line, 3);
        assert_eq!(assets[0].algorithm, "UNKNOWN");
        assert_eq!(assets[1].line, 7);
        assert_eq!(assets[1].algorithm, "ECDSA");
    }
}
