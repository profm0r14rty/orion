//! Integration tests for certificate and private-key detection.
//!
//! Certificates are generated with the `openssl` CLI. When `openssl` is not
//! installed the affected tests return early, so the suite stays hermetic on
//! machines without it; no key material is ever checked in as a fixture.

use std::path::Path;
use std::process::Command;
use std::sync::Arc;

use orion_scan_core::{
    AssetType, CERT_RULE_ID, CertScanner, Finding, Method, ScanFindings, ScanRequest, scan,
};

fn openssl_available() -> bool {
    Command::new("openssl")
        .arg("version")
        .output()
        .is_ok_and(|output| output.status.success())
}

fn run_openssl(directory: &Path, args: &[&str]) {
    let output = Command::new("openssl")
        .args(args)
        .current_dir(directory)
        .output()
        .expect("openssl must be executable");
    assert!(
        output.status.success(),
        "openssl {args:?} failed with {}: {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
}

fn write(path: &Path, contents: &[u8]) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("create parent directory");
    }
    std::fs::write(path, contents).expect("write fixture file");
}

fn scan_with_certs(root: &Path) -> ScanFindings {
    let mut request = ScanRequest::new(root).expect("embedded rules must load");
    request.scanners = vec![Arc::new(CertScanner::new())];
    scan(&request).expect("certificate scan succeeds")
}

fn certificate_finding<'a>(result: &'a ScanFindings, fragment: &str) -> &'a Finding {
    result
        .findings
        .iter()
        .find(|finding| {
            finding.asset_type == AssetType::Certificate && finding.matched_text.contains(fragment)
        })
        .unwrap_or_else(|| panic!("missing certificate finding containing {fragment:?}"))
}

fn generate_rsa_certificate(directory: &Path, extra: &[&str]) {
    let mut args = vec![
        "req",
        "-x509",
        "-newkey",
        "rsa:2048",
        "-nodes",
        "-keyout",
        "key.pem",
        "-out",
        "cert.pem",
        "-days",
        "1",
        "-subj",
        "/CN=orion-test",
    ];
    args.extend_from_slice(extra);
    run_openssl(directory, &args);
}

#[test]
fn certs_rsa2048_certificate_reports_public_key_and_signature() {
    if !openssl_available() {
        return;
    }
    let directory = tempfile::tempdir().expect("temp dir");
    generate_rsa_certificate(directory.path(), &[]);

    let result = scan_with_certs(directory.path());

    assert_eq!(result.skipped_failed, 0);
    assert!(
        result
            .findings
            .iter()
            .any(|finding| finding.path == "cert.pem"),
        "the certificate file must be scanned"
    );

    let public = certificate_finding(&result, "public-key RSA");
    assert_eq!(public.rule_id, CERT_RULE_ID);
    assert_eq!(public.asset_type, AssetType::Certificate);
    assert_eq!(public.method, Method::Certificate);
    assert_eq!(public.family, "RSA");
    assert_eq!(public.key_size_bits, Some(2048));
    assert!(public.quantum_vulnerable);
    assert!(!public.classically_broken);

    let signature = certificate_finding(&result, "signature sha256WithRSAEncryption");
    assert_eq!(signature.rule_id, CERT_RULE_ID);
    assert_eq!(signature.algorithm, "RSA");
    assert_eq!(signature.key_size_bits, None);
    assert!(signature.quantum_vulnerable);
    assert!(!signature.classically_broken);

    assert_ne!(public.id, signature.id);
    assert_eq!(public.line, signature.line);
}

#[test]
fn certs_ec_p256_certificate_reports_the_curve_size() {
    if !openssl_available() {
        return;
    }
    let directory = tempfile::tempdir().expect("temp dir");
    run_openssl(
        directory.path(),
        &[
            "req",
            "-x509",
            "-newkey",
            "ec",
            "-pkeyopt",
            "ec_paramgen_curve:P-256",
            "-nodes",
            "-keyout",
            "key.pem",
            "-out",
            "cert.pem",
            "-days",
            "1",
            "-subj",
            "/CN=orion-ec",
        ],
    );

    let result = scan_with_certs(directory.path());

    let public = certificate_finding(&result, "public-key ECDSA");
    assert_eq!(public.algorithm, "ECDSA");
    assert_eq!(public.key_size_bits, Some(256));
    assert!(public.quantum_vulnerable);
    assert!(!public.classically_broken);

    let signature = certificate_finding(&result, "signature ecdsa-with-SHA256");
    assert_eq!(signature.algorithm, "ECDSA");
    assert!(!signature.classically_broken);
}

#[test]
fn certs_ed25519_certificate_is_reported_as_eddsa() {
    if !openssl_available() {
        return;
    }
    let directory = tempfile::tempdir().expect("temp dir");
    run_openssl(
        directory.path(),
        &[
            "req",
            "-x509",
            "-newkey",
            "ed25519",
            "-nodes",
            "-keyout",
            "key.pem",
            "-out",
            "cert.pem",
            "-days",
            "1",
            "-subj",
            "/CN=orion-ed25519",
        ],
    );

    let result = scan_with_certs(directory.path());

    let public = certificate_finding(&result, "public-key Ed25519");
    assert_eq!(public.algorithm, "Ed25519");
    assert_eq!(public.key_size_bits, None);
    assert!(public.quantum_vulnerable);
    assert!(!public.classically_broken);

    let signature = certificate_finding(&result, "signature Ed25519");
    assert_eq!(signature.algorithm, "Ed25519");
    assert!(!signature.classically_broken);
}

#[test]
fn certs_sha1_signature_is_classically_broken() {
    if !openssl_available() {
        return;
    }
    let directory = tempfile::tempdir().expect("temp dir");
    generate_rsa_certificate(directory.path(), &["-sha1"]);

    let result = scan_with_certs(directory.path());

    let signature = certificate_finding(&result, "signature sha1WithRSAEncryption");
    assert_eq!(signature.algorithm, "RSA");
    assert!(signature.quantum_vulnerable);
    assert!(
        signature.classically_broken,
        "SHA-1 signatures are already broken by collisions"
    );

    let public = certificate_finding(&result, "public-key RSA");
    assert!(
        !public.classically_broken,
        "the RSA-2048 public key itself is not classically broken"
    );
}

#[test]
fn certs_garbage_pem_and_der_produce_no_findings() {
    let directory = tempfile::tempdir().expect("temp dir");
    write(
        &directory.path().join("bad.pem"),
        b"-----BEGIN CERTIFICATE-----\nthis is not a certificate\n-----END CERTIFICATE-----\n",
    );
    // A well-formed PEM envelope whose body is not a certificate.
    write(
        &directory.path().join("not-a-cert.pem"),
        b"-----BEGIN CERTIFICATE-----\naGVsbG8=\n-----END CERTIFICATE-----\n",
    );
    // NUL bytes make this binary, so it also proves the walker passes DER
    // extensions through to the scanner.
    write(
        &directory.path().join("bad.der"),
        b"\x30\x00\x00\x00\x01\x02\x03",
    );

    let result = scan_with_certs(directory.path());

    assert_eq!(result.files_scanned, 3);
    assert_eq!(result.skipped_binary, 0);
    assert_eq!(result.skipped_failed, 0);
    assert!(result.findings.is_empty());
}

#[test]
fn certs_private_key_file_reports_only_its_label() {
    if !openssl_available() {
        return;
    }
    let directory = tempfile::tempdir().expect("temp dir");
    run_openssl(
        directory.path(),
        &[
            "genpkey",
            "-algorithm",
            "RSA",
            "-pkeyopt",
            "rsa_keygen_bits:2048",
            "-out",
            "key.pem",
        ],
    );

    let result = scan_with_certs(directory.path());

    assert_eq!(result.findings.len(), 1);
    let finding = &result.findings[0];
    assert_eq!(finding.asset_type, AssetType::RelatedCryptoMaterial);
    assert_eq!(finding.rule_id, CERT_RULE_ID);
    assert_eq!(finding.method, Method::Certificate);
    assert_eq!(finding.matched_text, "PRIVATE KEY");
    assert!(!finding.matched_text.contains('\n'));

    let key_text =
        std::fs::read_to_string(directory.path().join("key.pem")).expect("read generated key");
    let body_line = key_text
        .lines()
        .find(|line| !line.starts_with("-----"))
        .expect("generated PEM has a body");
    assert!(
        !finding.matched_text.contains(body_line.trim()),
        "findings must never contain key material"
    );
}

#[test]
fn certs_der_certificate_is_detected_as_binary_input() {
    if !openssl_available() {
        return;
    }
    let directory = tempfile::tempdir().expect("temp dir");
    generate_rsa_certificate(directory.path(), &[]);
    run_openssl(
        directory.path(),
        &[
            "x509", "-in", "cert.pem", "-outform", "DER", "-out", "cert.der",
        ],
    );

    let result = scan_with_certs(directory.path());

    let der = result
        .findings
        .iter()
        .find(|finding| finding.path == "cert.der" && finding.asset_type == AssetType::Certificate)
        .expect("the DER certificate must produce findings");
    assert_eq!(der.algorithm, "RSA");
    assert_eq!(der.key_size_bits, Some(2048));
    assert_eq!(der.line, 1);
    assert_eq!(
        result
            .findings
            .iter()
            .filter(|finding| finding.path == "cert.der")
            .count(),
        2,
        "DER certificates also get a signature finding"
    );
    assert!(
        result
            .findings
            .iter()
            .any(|finding| finding.path == "cert.der"
                && finding
                    .matched_text
                    .contains("signature sha256WithRSAEncryption")),
        "the DER signature algorithm must be classified"
    );
}

#[test]
fn certs_pem_embedded_in_source_keeps_the_begin_line() {
    if !openssl_available() {
        return;
    }
    let generated = tempfile::tempdir().expect("temp dir");
    generate_rsa_certificate(generated.path(), &[]);
    let pem = std::fs::read_to_string(generated.path().join("cert.pem")).expect("read certificate");

    let directory = tempfile::tempdir().expect("temp dir");
    let source = format!("header = 1\n\nCERT = \"\"\"\n{pem}\"\"\"\n");
    write(&directory.path().join("embedded.py"), source.as_bytes());

    let result = scan_with_certs(directory.path());

    let certificate_findings: Vec<&Finding> = result
        .findings
        .iter()
        .filter(|finding| finding.path == "embedded.py")
        .collect();
    assert_eq!(certificate_findings.len(), 2);
    assert!(
        certificate_findings.iter().all(|finding| finding.line == 4),
        "findings point at the BEGIN marker line"
    );
}

#[test]
fn certs_builtin_scanners_include_the_certificate_scanner() {
    if !openssl_available() {
        return;
    }
    let directory = tempfile::tempdir().expect("temp dir");
    generate_rsa_certificate(directory.path(), &[]);

    let request = ScanRequest::new(directory.path()).expect("embedded data must load");
    let result = scan(&request).expect("default scan succeeds");

    assert!(
        result
            .findings
            .iter()
            .any(|finding| finding.rule_id == CERT_RULE_ID
                && finding.method == Method::Certificate),
        "the default scanner set must include certificate findings"
    );
}
