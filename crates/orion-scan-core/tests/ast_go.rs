//! AST context classification for Go findings.
//!
//! These tests lock the contract of the optional `ast` feature for the Go
//! grammar: contexts come from tree-sitter, confidence follows the shared
//! policy, and classification never changes the finding set.

#![cfg(feature = "ast")]

use std::fs;
use std::path::{Path, PathBuf};

use orion_scan_core::ast::{Classifier, GoClassifier};
use orion_scan_core::engine::{Prefilter, scan_text};
use orion_scan_core::lang::Language;
use orion_scan_core::model::{Context, Finding};
use orion_scan_core::rules::RuleSet;

fn fixture_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/ast/go")
        .canonicalize()
        .expect("ast/go fixture must exist")
}

fn fixture_source() -> String {
    fs::read_to_string(fixture_root().join("crypto.go")).expect("fixture source must be readable")
}

fn engine_findings(source: &str, language: Language) -> Vec<Finding> {
    let rule_set = RuleSet::embedded().expect("embedded rules must load");
    let prefilter = Prefilter::build(&rule_set);
    scan_text(&rule_set, &prefilter, "crypto.go", language, source)
}

#[test]
fn ast_go_contexts_are_code_comment_string_literal_and_code() {
    let source = fixture_source();
    let classifier = GoClassifier;

    let comment = source
        .find("// rsa.GenerateKey")
        .expect("comment must contain rsa.GenerateKey");
    assert_eq!(classifier.classify(&source, comment), Context::Comment);

    let literal = source
        .find("var note = \"rsa.GenerateKey")
        .and_then(|offset| offset.checked_add("var note = ".len()))
        .expect("standalone string must exist");
    assert_eq!(
        classifier.classify(&source, literal),
        Context::StringLiteral
    );

    let code = source
        .find("\trsa.GenerateKey(rand.Reader, 2048)\n}")
        .and_then(|offset| offset.checked_add(1))
        .expect("code must contain rsa.GenerateKey");
    assert_eq!(classifier.classify(&source, code), Context::Code);

    let argument = source
        .find("logger.Debug(")
        .and_then(|offset| offset.checked_add("logger.Debug(".len()))
        .expect("call expression must exist");
    assert_eq!(
        classifier.classify(&source, argument),
        Context::Code,
        "a call argument is real usage, not documentation"
    );
}

#[test]
fn ast_go_scan_downgrades_only_comments_and_strings() {
    let source = fixture_source();
    let mut findings = engine_findings(&source, Language::Go);

    assert_eq!(findings.len(), 4, "the fixture has four RSA regex findings");

    GoClassifier.classify_findings(&source, &mut findings);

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
fn ast_go_does_not_change_the_finding_set() {
    let source = fixture_source();
    let legacy = engine_findings(&source, Language::Go);
    let mut refined = legacy.clone();

    GoClassifier.classify_findings(&source, &mut refined);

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
    assert!(
        legacy
            .iter()
            .all(|finding| finding.context == Context::Code),
        "the regex engine starts with code context"
    );
}

#[test]
fn ast_go_broken_source_is_unknown() {
    let broken = "package crypto\nfunc makeKey() { rsa.GenerateKey(rand.Reader, 2048)\n";
    let offset = broken.find("rsa.").expect("broken source has a key");
    assert_eq!(GoClassifier.classify(broken, offset), Context::Unknown);
}

#[test]
fn ast_go_raw_string_depends_on_usage() {
    let source = "package crypto\n\nvar note = `rsa.GenerateKey(rand.Reader, 2048)`\n";
    let offset = source
        .find("`rsa.GenerateKey")
        .expect("raw string literal must exist");
    assert_eq!(
        GoClassifier.classify(source, offset),
        Context::StringLiteral
    );
}

#[test]
fn ast_go_import_path_is_code() {
    let source = "package crypto\n\nimport \"crypto/rsa\"\n";
    let offset = source
        .find("\"crypto/rsa\"")
        .expect("import path must exist");
    assert_eq!(
        GoClassifier.classify(source, offset),
        Context::Code,
        "an import path is not a documentation string"
    );
}
