//! Integration tests for dependency-manifest parsing and the manifest scanner.

use std::path::Path;
use std::sync::Arc;

use orion_scan_core::{
    Finding, LIBRARY_CONFIDENCE, LIBRARY_RULE_ID, ManifestScanner, Method, ScanFindings,
    ScanRequest, scan,
};

fn write(path: &Path, contents: &[u8]) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("create parent directory");
    }
    std::fs::write(path, contents).expect("write fixture file");
}

fn scan_manifest(root: &Path) -> ScanFindings {
    let mut request = ScanRequest::new(root).expect("embedded rules must load");
    request.scanners = vec![Arc::new(
        ManifestScanner::embedded().expect("embedded libraries must load"),
    )];
    scan(&request).expect("manifest scan succeeds")
}

fn finding<'a>(result: &'a ScanFindings, label: &str) -> &'a Finding {
    result
        .findings
        .iter()
        .find(|finding| finding.algorithm == label)
        .unwrap_or_else(|| panic!("missing manifest finding for {label}"))
}

fn assert_manifest_shape(finding: &Finding) {
    assert_eq!(finding.rule_id, LIBRARY_RULE_ID);
    assert_eq!(finding.method, Method::Manifest);
    assert_eq!(finding.language, "manifest");
    assert!(
        (finding.confidence - LIBRARY_CONFIDENCE).abs() < f32::EPSILON,
        "manifest findings carry confidence {LIBRARY_CONFIDENCE}"
    );
    assert!(finding.line > 0);
    assert!(!finding.matched_text.is_empty());
}

#[test]
fn manifest_requirements_txt_reports_libraries_at_their_lines() {
    let directory = tempfile::tempdir().expect("temp dir");
    write(
        &directory.path().join("requirements.txt"),
        b"# crypto dependencies\ncryptography==42.0.0\nliboqs-python>=0.10.0\nrequests==2.31.0\nrsa\n",
    );

    let result = scan_manifest(directory.path());

    assert_eq!(result.findings.len(), 3);
    assert_eq!(result.findings[0].line, 2);
    assert_eq!(result.findings[1].line, 3);
    assert_eq!(result.findings[2].line, 5);

    let cryptography = finding(&result, "cryptography (Python)");
    assert_manifest_shape(cryptography);
    assert!(cryptography.quantum_vulnerable);
    assert_eq!(cryptography.family, "crypto-library");

    let liboqs = finding(&result, "liboqs-python");
    assert_manifest_shape(liboqs);
    assert!(
        !liboqs.quantum_vulnerable,
        "post-quantum libraries must be reported as quantum-safe"
    );

    let rsa = finding(&result, "Python rsa");
    assert!(rsa.quantum_vulnerable);
    assert_eq!(rsa.matched_text, "rsa");
}

#[test]
fn manifest_package_json_reads_dependencies_and_dev_dependencies() {
    let directory = tempfile::tempdir().expect("temp dir");
    write(
        &directory.path().join("package.json"),
        br#"{
  "name": "demo",
  "dependencies": {
    "node-forge": "^1.3.1",
    "left-pad": "1.3.0"
  },
  "devDependencies": {
    "jsonwebtoken": "^9.0.2"
  }
}
"#,
    );

    let result = scan_manifest(directory.path());

    assert_eq!(result.findings.len(), 2);
    let forge = finding(&result, "node-forge");
    assert_manifest_shape(forge);
    assert_eq!(forge.line, 4);
    assert!(forge.quantum_vulnerable);

    let jwt = finding(&result, "jsonwebtoken");
    assert_eq!(jwt.line, 8);
    assert!(jwt.quantum_vulnerable);
}

#[test]
fn manifest_go_mod_reads_require_blocks_and_single_line_requires() {
    let directory = tempfile::tempdir().expect("temp dir");
    write(
        &directory.path().join("go.mod"),
        b"module example.com/app\n\ngo 1.22\n\nrequire (\n\tgolang.org/x/crypto v0.31.0\n\tgithub.com/open-quantum-safe/liboqs-go v0.0.0\n)\n\nrequire github.com/cloudflare/circl v1.5.0\n",
    );

    let result = scan_manifest(directory.path());

    assert_eq!(result.findings.len(), 3);
    let x_crypto = finding(&result, "Go x/crypto");
    assert_eq!(x_crypto.line, 6);
    assert!(x_crypto.quantum_vulnerable);

    let liboqs = finding(&result, "liboqs-go");
    assert!(!liboqs.quantum_vulnerable);

    let circl = finding(&result, "Cloudflare CIRCL");
    assert_eq!(circl.line, 10);
    assert!(!circl.quantum_vulnerable);
}

#[test]
fn manifest_pom_xml_reads_group_and_artifact_ids() {
    let directory = tempfile::tempdir().expect("temp dir");
    write(
        &directory.path().join("pom.xml"),
        br#"<project>
  <dependencies>
    <dependency>
      <groupId>org.bouncycastle</groupId>
      <artifactId>bcprov-jdk18on</artifactId>
      <version>1.78</version>
    </dependency>
  </dependencies>
</project>
"#,
    );

    let result = scan_manifest(directory.path());

    assert_eq!(result.findings.len(), 1);
    let bouncy_castle = finding(&result, "Bouncy Castle bcprov (JDK 1.8+)");
    assert_manifest_shape(bouncy_castle);
    assert_eq!(bouncy_castle.line, 3);
    assert!(bouncy_castle.quantum_vulnerable);
    assert_eq!(bouncy_castle.matched_text, "<dependency>");
}

#[test]
fn manifest_cargo_toml_reads_dependency_tables_without_package_metadata() {
    let directory = tempfile::tempdir().expect("temp dir");
    write(
        &directory.path().join("Cargo.toml"),
        br#"[package]
name = "demo"

[dependencies]
rsa = "0.9"
ring = { version = "0.17", features = ["aws_lc_rs"] }
pqcrypto = "0.15"

[dev-dependencies]
ml-kem = "0.2"
"#,
    );

    let result = scan_manifest(directory.path());

    assert_eq!(result.findings.len(), 4);
    let rsa = finding(&result, "Rust rsa");
    assert_eq!(rsa.line, 5);
    assert!(rsa.quantum_vulnerable);

    let ring = finding(&result, "ring");
    assert_eq!(ring.line, 6);
    assert!(ring.quantum_vulnerable);

    let pqcrypto = finding(&result, "pqcrypto");
    assert_eq!(pqcrypto.line, 7);
    assert!(!pqcrypto.quantum_vulnerable);

    let ml_kem = finding(&result, "Rust ml-kem");
    assert_eq!(ml_kem.line, 10);
    assert!(!ml_kem.quantum_vulnerable);
}

#[test]
fn manifest_cargo_lock_reads_package_names() {
    let directory = tempfile::tempdir().expect("temp dir");
    write(
        &directory.path().join("Cargo.lock"),
        br#"# This file is automatically @generated by Cargo.

[[package]]
name = "demo"
version = "0.1.0"

[[package]]
name = "ml-kem"
version = "0.2.1"

[[package]]
name = "rsa"
version = "0.9.6"
"#,
    );

    let result = scan_manifest(directory.path());

    assert_eq!(result.findings.len(), 2);
    let ml_kem = finding(&result, "Rust ml-kem");
    assert_eq!(ml_kem.line, 8);
    assert!(!ml_kem.quantum_vulnerable);

    let rsa = finding(&result, "Rust rsa");
    assert_eq!(rsa.line, 12);
    assert!(rsa.quantum_vulnerable);
}

#[test]
fn manifest_malformed_files_do_not_panic_or_emit_findings() {
    let directory = tempfile::tempdir().expect("temp dir");
    write(
        &directory.path().join("package.json"),
        b"{\"dependencies\": {\"node-forge\":",
    );
    write(
        &directory.path().join("pom.xml"),
        b"<project><dependencies><dependency>",
    );
    write(&directory.path().join("go.mod"), b"require ((\n");
    write(
        &directory.path().join("Cargo.toml"),
        b"[dependencies\nrsa = \"0.9\"\n",
    );

    let result = scan_manifest(directory.path());

    assert_eq!(result.files_scanned, 4);
    assert_eq!(result.skipped_failed, 0);
    assert!(result.findings.is_empty());
}

#[test]
fn manifest_oversized_file_is_skipped_by_the_size_cap() {
    let directory = tempfile::tempdir().expect("temp dir");
    let mut contents = b"cryptography==42.0.0\n".to_vec();
    while contents.len() < 5 * 1024 * 1024 {
        contents.extend_from_slice(b"# padding\n");
    }
    write(&directory.path().join("requirements.txt"), &contents);

    let result = scan_manifest(directory.path());

    assert_eq!(result.skipped_large, 1);
    assert_eq!(result.files_scanned, 0);
    assert!(result.findings.is_empty());
}

#[test]
fn manifest_builtin_scanners_include_the_library_scanner() {
    let directory = tempfile::tempdir().expect("temp dir");
    write(
        &directory.path().join("requirements.txt"),
        b"cryptography==42.0.0\n",
    );

    let request = ScanRequest::new(directory.path()).expect("embedded data must load");
    let result = scan(&request).expect("default scan succeeds");

    assert!(
        result
            .findings
            .iter()
            .any(|finding| finding.rule_id == LIBRARY_RULE_ID
                && finding.method == Method::Manifest),
        "the default scanner set must include manifest findings"
    );
}
