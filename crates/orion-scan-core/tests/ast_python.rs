//! AST context classification for Python findings.
//!
//! These tests lock the contract of the optional `ast` feature: contexts come
//! from tree-sitter, confidence follows the shared policy, and the set of
//! findings is identical with `ast` enabled or disabled.

#![cfg(feature = "ast")]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use orion_scan_core::engine::{Prefilter, scan_text};
use orion_scan_core::lang::Language;
use orion_scan_core::model::{Context, Finding, FindingSpec, Method};
use orion_scan_core::rules::RuleSet;
use orion_scan_core::{
    Classifier, FileContext, PythonClassifier, RegexScanner, ScanRequest, Scanner, scan,
};

fn fixture_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/ast_python")
        .canonicalize()
        .expect("ast_python fixture must exist")
}

fn fixture_source() -> String {
    fs::read_to_string(fixture_root().join("crypto.py")).expect("fixture source must be readable")
}

fn sorted_findings(mut findings: Vec<Finding>) -> Vec<Finding> {
    findings.sort_by(|left, right| {
        left.path
            .cmp(&right.path)
            .then_with(|| left.line.cmp(&right.line))
            .then_with(|| left.rule_id.cmp(&right.rule_id))
            .then_with(|| left.id.cmp(&right.id))
    });
    findings
}

#[test]
fn ast_python_contexts_are_code_comment_string_literal_and_code() {
    let source = fixture_source();
    let classifier = PythonClassifier;

    let docstring = source
        .find("\"\"\"RSA.generate(2048)")
        .expect("module docstring must contain RSA.generate");
    assert_eq!(
        classifier.classify(&source, docstring),
        Context::StringLiteral
    );

    let comment = source
        .find("# RSA.generate(2048)")
        .expect("comment must contain RSA.generate");
    assert_eq!(classifier.classify(&source, comment), Context::Comment);

    let code = source
        .find("return RSA.generate(2048)")
        .expect("code must contain RSA.generate");
    assert_eq!(classifier.classify(&source, code), Context::Code);

    let argument = source
        .find("\"md5\"")
        .expect("hashlib.new argument must exist");
    assert_eq!(
        classifier.classify(&source, argument),
        Context::Code,
        "the md5 string argument is real usage, not a docstring"
    );
}

#[test]
fn ast_python_scan_downgrades_only_comments_and_docstrings() {
    let mut request = ScanRequest::new(fixture_root()).expect("embedded rules must load");
    request.ast = true;

    let result = scan(&request).expect("scan succeeds");
    let findings = result.findings;

    assert_eq!(
        findings.len(),
        3,
        "the fixture has three RSA regex findings"
    );
    let contexts: Vec<Context> = findings.iter().map(|finding| finding.context).collect();
    assert_eq!(
        contexts,
        vec![Context::StringLiteral, Context::Comment, Context::Code]
    );

    let confidences: Vec<f32> = findings.iter().map(|finding| finding.confidence).collect();
    assert!(
        (confidences[0] - 0.3).abs() < 0.000_001,
        "docstring is 0.3x"
    );
    assert!((confidences[1] - 0.3).abs() < 0.000_001, "comment is 0.3x");
    assert!(
        (confidences[2] - 1.0).abs() < f32::EPSILON,
        "code is unchanged"
    );
    assert_eq!(findings[2].line, 11);
}

#[test]
fn ast_python_does_not_change_the_finding_set() {
    let mut without_ast = ScanRequest::new(fixture_root()).expect("embedded rules must load");
    without_ast.ast = false;
    let legacy = scan(&without_ast).expect("scan succeeds").findings;

    let mut with_ast = ScanRequest::new(fixture_root()).expect("embedded rules must load");
    with_ast.ast = true;
    let refined = scan(&with_ast).expect("scan succeeds").findings;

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
        "with ast disabled the engine keeps its Phase 4.3 contexts"
    );
    assert!(
        legacy.iter().all(|finding| finding.confidence == 1.0),
        "with ast disabled the engine keeps its Phase 4.3 confidence"
    );
}

#[test]
fn ast_python_disabled_output_equals_the_regex_engine() {
    let root = fixture_root();
    let text = fixture_source();
    let rel_path = "crypto.py";

    let mut request = ScanRequest::new(&root).expect("embedded rules must load");
    request.ast = false;
    let from_scan = scan(&request).expect("scan succeeds").findings;

    let rule_set = RuleSet::embedded().expect("embedded rules must load");
    let prefilter = Prefilter::build(&rule_set);
    let from_engine = scan_text(&rule_set, &prefilter, rel_path, Language::Python, &text);

    assert_eq!(sorted_findings(from_scan), sorted_findings(from_engine));
}

#[test]
fn ast_python_broken_source_keeps_findings_as_unknown() {
    let directory = tempfile::tempdir().expect("temp dir");
    let path = directory.path().join("broken.py");
    fs::write(&path, "key = RSA.generate(1024)\ndef broken(:\n").expect("write fixture");

    let mut request = ScanRequest::new(directory.path()).expect("embedded rules must load");
    request.ast = true;
    let result = scan(&request).expect("a syntax error must not fail the scan");

    assert_eq!(result.findings.len(), 1, "the regex finding is retained");
    assert_eq!(result.findings[0].context, Context::Unknown);
    assert_eq!(result.findings[0].confidence, 1.0);
}

/// Emits one finding for the `md5` string argument, which no embedded rule
/// targets on its own. Its context must remain `Code` after classification.
struct HashlibArgumentScanner;

impl Scanner for HashlibArgumentScanner {
    fn id(&self) -> &'static str {
        "hashlib-argument"
    }

    fn scan_file(
        &self,
        ctx: &FileContext<'_>,
        sink: &mut Vec<Finding>,
    ) -> orion_scan_core::Result<()> {
        let Some(offset) = ctx.text.find("\"md5\"").map(|index| index + 1) else {
            return Ok(());
        };
        let prefix = ctx
            .text
            .get(..offset)
            .expect("argument offset is a char boundary");
        let line = u32::try_from(prefix.matches('\n').count() + 1).expect("line fits");
        let column = u32::try_from(
            prefix
                .rsplit_once('\n')
                .map_or(prefix, |(_, rest)| rest)
                .chars()
                .count()
                + 1,
        )
        .expect("column fits");

        sink.push(
            Finding::new(FindingSpec {
                rule_id: "ORION-HASH-ARG-001".to_owned(),
                path: ctx.rel_path.to_owned(),
                line,
                column,
                matched_text: "md5".to_owned(),
                asset_type: orion_scan_core::AssetType::Algorithm,
                algorithm: "MD5".to_owned(),
                family: "hash".to_owned(),
                key_size_bits: None,
                quantum_vulnerable: false,
                classically_broken: true,
                confidence: 0.6,
                language: "python".to_owned(),
                method: Method::Regex,
                context: Context::Code,
            })
            .expect("synthetic finding is valid"),
        );
        Ok(())
    }
}

#[test]
fn ast_python_string_argument_is_code_and_keeps_confidence() {
    let mut request = ScanRequest::new(fixture_root()).expect("embedded rules must load");
    request.ast = true;
    request.scanners = vec![
        Arc::new(RegexScanner::embedded().expect("embedded rules must load")),
        Arc::new(HashlibArgumentScanner),
    ];

    let result = scan(&request).expect("scan succeeds");
    let argument = result
        .findings
        .iter()
        .find(|finding| finding.rule_id == "ORION-HASH-ARG-001")
        .expect("the custom scanner contributes its finding");

    assert_eq!(argument.context, Context::Code);
    assert_eq!(argument.confidence, 0.6);
    assert!(argument.line > 0);
    assert!(argument.column > 0);
}
