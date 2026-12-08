//! AST context classification for Rust findings.
//!
//! These tests lock the contract of the optional `ast` feature for the Rust
//! grammar: contexts come from tree-sitter, confidence follows the shared
//! policy, and classification never changes the finding set.

#![cfg(feature = "ast")]

use std::fs;
use std::path::{Path, PathBuf};

use orion_scan_core::ast::{Classifier, RustClassifier};
use orion_scan_core::model::{AssetType, Context, Finding, FindingSpec, Method};

fn fixture_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/ast/rust")
        .canonicalize()
        .expect("ast/rust fixture must exist")
}

fn fixture_source() -> String {
    fs::read_to_string(fixture_root().join("crypto.rs")).expect("fixture source must be readable")
}

fn finding(line: u32, column: u32, matched_text: &str) -> Finding {
    Finding::new(FindingSpec {
        rule_id: "ORION-TEST-001".to_owned(),
        path: "crypto.rs".to_owned(),
        line,
        column,
        matched_text: matched_text.to_owned(),
        asset_type: AssetType::Algorithm,
        algorithm: "TEST".to_owned(),
        family: "test".to_owned(),
        key_size_bits: None,
        quantum_vulnerable: true,
        classically_broken: false,
        confidence: 1.0,
        language: "rust".to_owned(),
        method: Method::Regex,
        context: Context::Code,
    })
    .expect("test finding is valid")
}

#[test]
fn ast_rust_contexts_are_code_comment_string_literal_and_code() {
    let source = fixture_source();
    let classifier = RustClassifier;

    let comment = source
        .find("// rsa::Rsa::generate")
        .expect("comment must contain rsa::Rsa::generate");
    assert_eq!(classifier.classify(&source, comment), Context::Comment);

    let literal = source
        .find("const NOTE: &str = \"rsa::Rsa::generate")
        .and_then(|offset| offset.checked_add("const NOTE: &str = ".len()))
        .expect("standalone string must exist");
    assert_eq!(
        classifier.classify(&source, literal),
        Context::StringLiteral
    );

    let code = source
        .find("    Rsa::generate(2048)\n}")
        .and_then(|offset| offset.checked_add(4))
        .expect("code must contain rsa::Rsa::generate");
    assert_eq!(classifier.classify(&source, code), Context::Code);

    let argument = source
        .find("record(")
        .and_then(|offset| offset.checked_add("record(".len()))
        .expect("call expression must exist");
    assert_eq!(
        classifier.classify(&source, argument),
        Context::Code,
        "a call argument is real usage, not documentation"
    );
}

#[test]
fn ast_rust_classify_findings_downgrades_only_comments_and_strings() {
    let source = fixture_source();
    let mut findings = vec![
        finding(1, 4, "comment"),
        finding(4, 20, "literal"),
        finding(7, 5, "code"),
        finding(11, 12, "argument"),
    ];

    RustClassifier.classify_findings(&source, &mut findings);

    let contexts: Vec<Context> = findings.iter().map(|finding| finding.context).collect();
    assert_eq!(
        contexts,
        vec![
            Context::Comment,
            Context::StringLiteral,
            Context::Code,
            Context::Code
        ]
    );

    let confidences: Vec<f32> = findings.iter().map(|finding| finding.confidence).collect();
    assert!((confidences[0] - 0.3).abs() < 0.000_001, "comment is 0.3x");
    assert!(
        (confidences[1] - 0.3).abs() < 0.000_001,
        "standalone string is 0.3x"
    );
    assert!(
        (confidences[2] - 1.0).abs() < f32::EPSILON,
        "code is unchanged"
    );
    assert!(
        (confidences[3] - 1.0).abs() < f32::EPSILON,
        "call argument stays code"
    );
}

#[test]
fn ast_rust_does_not_change_the_finding_set() {
    let source = fixture_source();
    let legacy = vec![
        finding(1, 4, "comment"),
        finding(4, 20, "literal"),
        finding(7, 5, "code"),
        finding(11, 12, "argument"),
    ];
    let mut refined = legacy.clone();

    RustClassifier.classify_findings(&source, &mut refined);

    let identity = |finding: &Finding| {
        (
            finding.id.clone(),
            finding.rule_id.clone(),
            finding.path.clone(),
            finding.line,
            finding.column,
            finding.matched_text.clone(),
        )
    };
    let legacy_ids: Vec<_> = legacy.iter().map(identity).collect();
    let refined_ids: Vec<_> = refined.iter().map(identity).collect();
    assert_eq!(legacy_ids, refined_ids);
}

#[test]
fn ast_rust_broken_source_is_unknown() {
    let broken = "fn make_key() {\n    Rsa::generate(2048)\n";
    let offset = broken.find("Rsa::").expect("broken source has a key");
    assert_eq!(RustClassifier.classify(broken, offset), Context::Unknown);
}

#[test]
fn ast_rust_raw_string_depends_on_usage() {
    let source = r##"const NOTE: &str = r#"rsa::Rsa::generate(2048)"#;
fn log_key() {
    record(r#"rsa::Rsa::generate(2048)"#);
}
"##;

    let literal = source
        .find("r#\"rsa::Rsa::generate")
        .expect("raw string literal must exist");
    assert_eq!(
        RustClassifier.classify(source, literal),
        Context::StringLiteral
    );

    let argument = source
        .find("record(r#\"")
        .and_then(|offset| offset.checked_add("record(".len()))
        .expect("raw argument must exist");
    assert_eq!(RustClassifier.classify(source, argument), Context::Code);
}

#[test]
fn ast_rust_struct_constructor_argument_is_code() {
    let source = r#"fn make_config() -> Config {
    Config { algorithm: "rsa::Rsa::generate(2048)" }
}
"#;
    let offset = source
        .find("\"rsa::Rsa::generate(2048)\"")
        .expect("constructor argument must exist");
    assert_eq!(
        RustClassifier.classify(source, offset),
        Context::Code,
        "a struct constructor argument is not a documentation string"
    );
}
