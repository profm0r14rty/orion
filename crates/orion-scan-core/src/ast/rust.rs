//! Rust source-context classifier backed by tree-sitter.
//!
//! Parsing is cached per thread: the first classification on a worker thread
//! builds a [`Parser`] once and reuses it for every later file on that
//! thread. A parse failure or a tree containing error nodes yields
//! [`Context::Unknown`], which leaves the regex confidence untouched.

use std::cell::RefCell;

use tree_sitter::{Node, Parser, Tree};

use crate::ast::context::{Classifier, adjust_confidence};
use crate::model::{Context, Finding};

thread_local! {
    static PARSER: RefCell<Option<Parser>> = const { RefCell::new(None) };
}

/// Stateless Rust classifier. Parser state lives in a per-thread cache.
#[derive(Debug, Default, Clone, Copy)]
pub struct RustClassifier;

impl RustClassifier {
    /// Refine every finding in `findings` against a single parse of `source`.
    ///
    /// The file is parsed once, then each `(line, column)` pair is mapped to a
    /// byte offset and a node. Parse failures, error trees and unmappable
    /// positions classify as [`Context::Unknown`]; the finding is still kept.
    pub fn classify_findings(&self, source: &str, findings: &mut [Finding]) {
        if findings.is_empty() {
            return;
        }

        let tree = parse(source);
        for finding in findings {
            let context = match &tree {
                Some(tree) if !tree.root_node().has_error() => {
                    byte_offset(source, finding.line, finding.column)
                        .map_or(Context::Unknown, |offset| classify_tree(tree, offset))
                }
                _ => Context::Unknown,
            };
            finding.context = context;
            finding.confidence = adjust_confidence(finding.confidence, context);
        }
    }
}

impl Classifier for RustClassifier {
    fn classify(&self, source: &str, byte_offset: usize) -> Context {
        if byte_offset >= source.len() {
            return Context::Unknown;
        }

        let Some(tree) = parse(source) else {
            return Context::Unknown;
        };
        classify_tree(&tree, byte_offset)
    }
}

/// Classify one byte offset against an already-parsed tree.
fn classify_tree(tree: &Tree, byte_offset: usize) -> Context {
    let root = tree.root_node();
    if root.has_error() || byte_offset >= root.end_byte() {
        return Context::Unknown;
    }

    let end = byte_offset.saturating_add(1);
    let Some(mut node) = root.descendant_for_byte_range(byte_offset, end) else {
        return Context::Unknown;
    };

    loop {
        match node.kind() {
            // Rust has two comment node kinds; both are documentation.
            "line_comment" | "block_comment" => return Context::Comment,
            "string_literal" | "raw_string_literal" => return classify_string(node),
            _ => {}
        }

        match node.parent() {
            Some(parent) => node = parent,
            None => break,
        }
    }

    Context::Code
}

/// Classify a string literal by where it is used.
///
/// A string passed to a call (`Rsa::generate("RSA")`, `record("RSA")`) or used
/// as a struct literal field (`Config { algorithm: "RSA" }`) is real usage and
/// stays [`Context::Code`]. Every other string — a variable or constant
/// initializer, an attribute value, a return value — is a string literal.
///
/// Rust import declarations are identifier-based (`use rsa::Rsa;`), so the
/// grammar has no import-path string node to exempt here.
fn classify_string(node: Node<'_>) -> Context {
    let Some(parent) = node.parent() else {
        return Context::StringLiteral;
    };

    // `arguments` is produced for calls, tuple-struct constructors and enum
    // variant constructors. A struct expression stores its values in
    // `field_initializer` nodes.
    if parent.kind() == "arguments" || parent.kind() == "field_initializer" {
        Context::Code
    } else {
        Context::StringLiteral
    }
}

/// Map a one-based `(line, column)` pair to a byte offset in `source`.
///
/// Columns are counted in Unicode scalar values, matching
/// [`crate::model::Finding::column`]. Returns `None` when the line or column
/// does not exist.
#[must_use]
pub fn byte_offset(source: &str, line: u32, column: u32) -> Option<usize> {
    if line == 0 || column == 0 {
        return None;
    }

    let mut line_start = 0_usize;
    for _ in 1..line {
        let relative = source.get(line_start..)?.find('\n')?;
        line_start = line_start.checked_add(relative)?.checked_add(1)?;
    }

    if column == 1 {
        return Some(line_start);
    }

    let rest = source.get(line_start..)?;
    let line_text = rest.split('\n').next().unwrap_or(rest);
    let wanted = usize::try_from(column - 1).ok()?;
    let (relative, _) = line_text.char_indices().nth(wanted)?;
    line_start.checked_add(relative)
}

fn parse(source: &str) -> Option<Tree> {
    PARSER.with(|cell| {
        let mut slot = cell.borrow_mut();
        if slot.is_none() {
            let mut parser = Parser::new();
            parser
                .set_language(&tree_sitter_rust::LANGUAGE.into())
                .ok()?;
            *slot = Some(parser);
        }
        let parser = slot.as_mut()?;
        parser.parse(source, None)
    })
}

#[cfg(test)]
mod tests {
    use crate::ast::context::Classifier;
    use crate::model::{AssetType, Context, Finding, FindingSpec, Method};

    use super::RustClassifier;

    const SOURCE: &str = r#"// rsa::Rsa::generate(2048) in a comment
use rsa::Rsa;

const NOTE: &str = "rsa::Rsa::generate(2048)";

fn make_key() -> Rsa {
    Rsa::generate(2048)
}

fn log_key() {
    record("rsa::Rsa::generate(2048)");
}
"#;

    #[test]
    fn ast_rust_classifies_code_comment_string_and_argument() {
        let comment = SOURCE
            .find("// rsa::Rsa::generate")
            .expect("comment needle");
        assert_eq!(RustClassifier.classify(SOURCE, comment), Context::Comment);

        let literal = SOURCE
            .find("\"rsa::Rsa::generate(2048)\"")
            .expect("standalone string needle");
        assert_eq!(
            RustClassifier.classify(SOURCE, literal),
            Context::StringLiteral
        );

        let code = SOURCE
            .find("    Rsa::generate(2048)\n}")
            .and_then(|offset| offset.checked_add(4))
            .expect("code needle");
        assert_eq!(RustClassifier.classify(SOURCE, code), Context::Code);

        let argument = SOURCE
            .find("record(")
            .and_then(|offset| offset.checked_add("record(".len()))
            .expect("argument needle");
        assert_eq!(
            RustClassifier.classify(SOURCE, argument),
            Context::Code,
            "a call argument is real usage and must stay code"
        );
    }

    #[test]
    fn ast_rust_classifies_block_comments() {
        let source = r#"/* rsa::Rsa::generate(2048) in a block comment */
fn value() -> u32 { 1 }
"#;
        let comment = source.find("/* rsa::Rsa::generate").expect("block comment");
        assert_eq!(RustClassifier.classify(source, comment), Context::Comment);
    }

    #[test]
    fn ast_rust_raw_string_depends_on_usage() {
        let source = r##"const NOTE: &str = r#"rsa::Rsa::generate(2048)"#;
fn log_key() {
    record(r#"rsa::Rsa::generate(2048)"#);
}
"##;

        let literal = source
            .find("r#\"rsa::Rsa::generate(2048)\"#")
            .expect("raw string needle");
        assert_eq!(
            RustClassifier.classify(source, literal),
            Context::StringLiteral
        );

        let argument = source
            .find("record(r#\"")
            .and_then(|offset| offset.checked_add("record(".len()))
            .expect("raw argument needle");
        assert_eq!(RustClassifier.classify(source, argument), Context::Code);
    }

    #[test]
    fn ast_rust_struct_constructor_argument_is_code() {
        let source = r#"fn make_config() -> Config {
    Config { algorithm: "rsa::Rsa::generate(2048)" }
}
"#;
        let argument = source
            .find("\"rsa::Rsa::generate(2048)\"")
            .expect("constructor argument needle");
        assert_eq!(
            RustClassifier.classify(source, argument),
            Context::Code,
            "a struct constructor argument is real usage, not documentation"
        );
    }

    #[test]
    fn ast_rust_classify_findings_parses_once_for_the_whole_file() {
        let mut findings = vec![
            finding(1, 4, "comment"),
            finding(4, 20, "literal"),
            finding(7, 5, "code"),
            finding(11, 12, "argument"),
        ];

        RustClassifier.classify_findings(SOURCE, &mut findings);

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
        assert!((findings[0].confidence - 0.3).abs() < 0.000_001);
        assert!((findings[1].confidence - 0.3).abs() < 0.000_001);
        assert!((findings[2].confidence - 1.0).abs() < f32::EPSILON);
        assert!((findings[3].confidence - 1.0).abs() < f32::EPSILON);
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
    fn ast_rust_broken_source_is_unknown() {
        let broken = "fn make_key() {\n    Rsa::generate(2048)\n";
        let offset = broken.find("Rsa::").expect("broken source has a key");
        assert_eq!(RustClassifier.classify(broken, offset), Context::Unknown);
    }

    #[test]
    fn ast_rust_out_of_range_offset_is_unknown() {
        assert_eq!(
            RustClassifier.classify(SOURCE, SOURCE.len()),
            Context::Unknown
        );
        assert_eq!(
            RustClassifier.classify(SOURCE, SOURCE.len() + 10),
            Context::Unknown
        );
    }
}
