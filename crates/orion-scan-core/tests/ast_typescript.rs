//! AST context classification for TypeScript findings.
//!
//! These tests lock the contract of the optional `ast` feature for both
//! TypeScript grammars: contexts come from tree-sitter, confidence follows the
//! shared policy, and classification never changes the finding set.

#![cfg(feature = "ast")]

use std::fs;
use std::path::{Path, PathBuf};

use orion_scan_core::ast::{Classifier, TsxClassifier, TypeScriptClassifier};
use orion_scan_core::engine::{Prefilter, scan_text};
use orion_scan_core::lang::Language;
use orion_scan_core::model::{Context, Finding};
use orion_scan_core::rules::RuleSet;

fn fixture_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/ast/typescript")
        .canonicalize()
        .expect("ast/typescript fixture must exist")
}

fn fixture_source() -> String {
    fs::read_to_string(fixture_root().join("crypto.ts")).expect("fixture source must be readable")
}

fn engine_findings(source: &str) -> Vec<Finding> {
    let rule_set = RuleSet::embedded().expect("embedded rules must load");
    let prefilter = Prefilter::build(&rule_set);
    scan_text(
        &rule_set,
        &prefilter,
        "crypto.ts",
        Language::TypeScript,
        source,
    )
}

#[test]
fn ast_typescript_contexts_are_code_comment_string_literal_and_code() {
    let source = fixture_source();
    let classifier = TypeScriptClassifier;

    let comment = source
        .find("// crypto.generateKeyPairSync")
        .expect("comment must contain crypto.generateKeyPairSync");
    assert_eq!(classifier.classify(&source, comment), Context::Comment);

    let literal = source
        .find("\"crypto.generateKeyPairSync('rsa')\"")
        .expect("standalone string must exist");
    assert_eq!(
        classifier.classify(&source, literal),
        Context::StringLiteral
    );

    let code = source
        .find("return crypto.generateKeyPairSync")
        .expect("code must contain crypto.generateKeyPairSync");
    assert_eq!(classifier.classify(&source, code), Context::Code);

    let argument = source
        .find("logger.debug(")
        .expect("call expression must exist");
    assert_eq!(
        classifier.classify(&source, argument),
        Context::Code,
        "a call argument is real usage, not documentation"
    );
}

#[test]
fn ast_typescript_scan_downgrades_only_comments_and_strings() {
    let source = fixture_source();
    let mut findings = engine_findings(&source);

    assert_eq!(findings.len(), 4, "the fixture has four RSA regex findings");

    TypeScriptClassifier.classify_findings(&source, &mut findings);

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
fn ast_typescript_does_not_change_the_finding_set() {
    let source = fixture_source();
    let legacy = engine_findings(&source);
    let mut refined = legacy.clone();

    TypeScriptClassifier.classify_findings(&source, &mut refined);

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
fn ast_typescript_broken_source_is_unknown() {
    let broken = "const key = crypto.generateKeyPairSync(\"rsa\");\nfunction broken( {\n";
    let offset = broken.find("crypto").expect("broken source has crypto");
    assert_eq!(
        TypeScriptClassifier.classify(broken, offset),
        Context::Unknown
    );
}

#[test]
fn ast_typescript_tsx_grammar_classifies_jsx_that_typescript_rejects() {
    let source = r#"// crypto.generateKeyPairSync("rsa") in a comment
const view = <p>{crypto.generateKeyPairSync("rsa").publicKey}</p>;
"#;

    let comment = source
        .find("// crypto.generateKeyPairSync")
        .expect("comment must exist");
    assert_eq!(TsxClassifier.classify(source, comment), Context::Comment);

    let code = source
        .find("{crypto")
        .and_then(|offset| offset.checked_add(1))
        .expect("jsx expression must exist");
    assert_eq!(TsxClassifier.classify(source, code), Context::Code);

    assert_eq!(
        TypeScriptClassifier.classify(source, code),
        Context::Unknown,
        "the plain TypeScript grammar must reject JSX"
    );
}
