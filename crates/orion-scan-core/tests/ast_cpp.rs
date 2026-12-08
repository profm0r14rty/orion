//! AST context classification for C++ findings.
//!
//! These tests lock the contract of the optional `ast` feature for the C++
//! grammar: contexts come from tree-sitter, confidence follows the shared
//! policy, and classification never changes the finding set.

#![cfg(feature = "ast")]

use std::fs;
use std::path::{Path, PathBuf};

use orion_scan_core::ast::{Classifier, CppClassifier};
use orion_scan_core::engine::{Prefilter, scan_text};
use orion_scan_core::lang::Language;
use orion_scan_core::model::{Context, Finding};
use orion_scan_core::rules::RuleSet;

fn fixture_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/ast/cpp")
        .canonicalize()
        .expect("ast/cpp fixture must exist")
}

fn fixture_source() -> String {
    fs::read_to_string(fixture_root().join("crypto.cpp")).expect("fixture source must be readable")
}

fn engine_findings(source: &str) -> Vec<Finding> {
    let rule_set = RuleSet::embedded().expect("embedded rules must load");
    let prefilter = Prefilter::build(&rule_set);
    scan_text(&rule_set, &prefilter, "crypto.cpp", Language::Cpp, source)
}

#[test]
fn ast_cpp_contexts_are_code_comment_string_literal_and_code() {
    let source = fixture_source();
    let classifier = CppClassifier;

    let comment = source
        .find("// RSA_generate_key_ex")
        .expect("comment must contain RSA_generate_key_ex");
    assert_eq!(classifier.classify(&source, comment), Context::Comment);

    let literal = source
        .find("\"RSA_generate_key_ex(rsa, 2048, e, NULL)\"")
        .expect("standalone string must exist");
    assert_eq!(
        classifier.classify(&source, literal),
        Context::StringLiteral
    );

    let code = source
        .find("    RSA_generate_key_ex")
        .expect("code must contain RSA_generate_key_ex");
    assert_eq!(classifier.classify(&source, code), Context::Code);

    let argument = source
        .rfind("RSA_generate_key_ex")
        .expect("call expression must exist");
    assert_eq!(
        classifier.classify(&source, argument),
        Context::Code,
        "a call argument is real usage, not documentation"
    );
}

#[test]
fn ast_cpp_scan_downgrades_only_comments_and_strings() {
    let source = fixture_source();
    let mut findings = engine_findings(&source);

    assert_eq!(findings.len(), 4, "the fixture has four RSA regex findings");

    CppClassifier.classify_findings(&source, &mut findings);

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
fn ast_cpp_does_not_change_the_finding_set() {
    let source = fixture_source();
    let legacy = engine_findings(&source);
    let mut refined = legacy.clone();

    CppClassifier.classify_findings(&source, &mut refined);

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
fn ast_cpp_broken_source_is_unknown() {
    let broken = "static void broken( {\n    RSA_generate_key_ex(rsa, 2048, e, NULL);\n}\n";
    let offset = broken.find("RSA").expect("broken source has a key");
    assert_eq!(CppClassifier.classify(broken, offset), Context::Unknown);
}

#[test]
fn ast_cpp_include_path_is_code() {
    let source = "#include \"openssl/rsa.h\"\n";
    let offset = source.find("openssl").expect("include path must exist");
    assert_eq!(
        CppClassifier.classify(source, offset),
        Context::Code,
        "an include path is not documentation"
    );
}

#[test]
fn ast_cpp_block_comment_is_comment() {
    let source = "/* RSA_generate_key_ex(rsa, 2048, e, NULL) */\nint value = 1;\n";
    let offset = source.find("/* RSA").expect("block comment");
    assert_eq!(CppClassifier.classify(source, offset), Context::Comment);
}

#[test]
fn ast_cpp_raw_string_initializer_is_string_literal() {
    let source = "const char *note = R\"(RSA_generate_key_ex(rsa, 2048, e, NULL))\";\n";
    let offset = source.find("RSA").expect("raw string must exist");
    assert_eq!(
        CppClassifier.classify(source, offset),
        Context::StringLiteral,
        "a raw string initializer is documentation, not usage"
    );
}

#[test]
fn ast_cpp_constructor_argument_string_is_code() {
    let source = "Widget *widget = new Widget(\"RSA_generate_key_ex\");\n";
    let offset = source
        .find("\"RSA_generate_key_ex")
        .expect("constructor argument must exist");
    assert_eq!(
        CppClassifier.classify(source, offset),
        Context::Code,
        "a constructor argument is not a documentation string"
    );
}
