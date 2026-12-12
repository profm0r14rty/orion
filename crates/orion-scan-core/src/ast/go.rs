//! Go source-context classifier backed by tree-sitter.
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

/// Stateless Go classifier. Parser state lives in a per-thread cache.
#[derive(Debug, Default, Clone, Copy)]
pub struct GoClassifier;

impl GoClassifier {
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

impl Classifier for GoClassifier {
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
            // Go has a single comment kind covering `//` and `/* */`.
            "comment" => return Context::Comment,
            "interpreted_string_literal" | "raw_string_literal" => {
                return classify_string(node);
            }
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
/// A string passed to a call or constructor (`rsa.GenerateKey(rand.Reader, 2048)`,
/// `[]byte("RSA")`) is real usage and stays [`Context::Code`]. An import path
/// (`import "crypto/rsa"`) is also code. Every other string — a variable
/// initializer, a field value, a return value — is a string literal.
fn classify_string(node: Node<'_>) -> Context {
    let Some(parent) = node.parent() else {
        return Context::StringLiteral;
    };

    // `argument_list` is only produced for calls, conversions and builtins.
    let is_argument = parent.kind() == "argument_list";
    let is_import_path = parent.kind() == "import_spec" && is_field(parent, node, "path");

    if is_argument || is_import_path {
        Context::Code
    } else {
        Context::StringLiteral
    }
}

fn is_field(parent: Node<'_>, child: Node<'_>, field: &str) -> bool {
    parent
        .child_by_field_name(field)
        .is_some_and(|node| node.id() == child.id())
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
            parser.set_language(&tree_sitter_go::LANGUAGE.into()).ok()?;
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

    use super::GoClassifier;

    const SOURCE: &str = r#"// rsa.GenerateKey(rand.Reader, 2048) in a comment
package crypto

var note = "rsa.GenerateKey(rand.Reader, 2048)"

func makeKey() {
	rsa.GenerateKey(rand.Reader, 2048)
}

func logKey() {
	logger.Debug("rsa.GenerateKey(rand.Reader, 2048)")
}
"#;

    #[test]
    fn ast_go_classifies_code_comment_string_and_argument() {
        let comment = SOURCE.find("// rsa.GenerateKey").expect("comment needle");
        assert_eq!(GoClassifier.classify(SOURCE, comment), Context::Comment);

        let literal = SOURCE
            .find("\"rsa.GenerateKey(rand.Reader, 2048)\"")
            .expect("standalone string needle");
        assert_eq!(
            GoClassifier.classify(SOURCE, literal),
            Context::StringLiteral
        );

        let code = SOURCE.find("func makeKey").expect("code needle");
        assert_eq!(GoClassifier.classify(SOURCE, code), Context::Code);

        let argument = SOURCE
            .find("logger.Debug(")
            .and_then(|offset| offset.checked_add("logger.Debug(".len()))
            .expect("argument needle");
        assert_eq!(
            GoClassifier.classify(SOURCE, argument),
            Context::Code,
            "a call argument is real usage and must stay code"
        );
    }

    #[test]
    fn ast_go_classifies_block_comments() {
        let source = r#"package crypto

/* rsa.GenerateKey(rand.Reader, 2048) in a block comment */
var value = 1
"#;
        let comment = source.find("/* rsa.GenerateKey").expect("block comment");
        assert_eq!(GoClassifier.classify(source, comment), Context::Comment);
    }

    #[test]
    fn ast_go_raw_string_depends_on_usage() {
        let source = r#"package crypto

var note = `rsa.GenerateKey(rand.Reader, 2048)`
func logKey() {
	logger.Debug(`rsa.GenerateKey(rand.Reader, 2048)`)
}
"#;

        let literal = source
            .find("`rsa.GenerateKey(rand.Reader, 2048)`")
            .expect("raw string needle");
        assert_eq!(
            GoClassifier.classify(source, literal),
            Context::StringLiteral
        );

        let argument = source
            .find("logger.Debug(`")
            .and_then(|offset| offset.checked_add("logger.Debug(".len()))
            .expect("raw argument needle");
        assert_eq!(GoClassifier.classify(source, argument), Context::Code);
    }

    #[test]
    fn ast_go_import_path_is_code() {
        let source = "package crypto\n\nimport \"crypto/rsa\"\n";
        let path = source.find("\"crypto/rsa\"").expect("import path needle");
        assert_eq!(
            GoClassifier.classify(source, path),
            Context::Code,
            "an import path is not a documentation string"
        );
    }

    #[test]
    fn ast_go_classify_findings_parses_once_for_the_whole_file() {
        let mut findings = vec![
            finding(1, 4, "comment"),
            finding(4, 13, "literal"),
            finding(7, 2, "code"),
        ];

        GoClassifier.classify_findings(SOURCE, &mut findings);

        let contexts: Vec<Context> = findings.iter().map(|finding| finding.context).collect();
        assert_eq!(
            contexts,
            vec![Context::Comment, Context::StringLiteral, Context::Code]
        );
        assert!((findings[0].confidence - 0.3).abs() < 0.000_001);
        assert!((findings[1].confidence - 0.3).abs() < 0.000_001);
        assert!((findings[2].confidence - 1.0).abs() < f32::EPSILON);
    }

    fn finding(line: u32, column: u32, matched_text: &str) -> Finding {
        Finding::new(FindingSpec {
            rule_id: "ORION-TEST-001".to_owned(),
            path: "crypto.go".to_owned(),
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
            language: "go".to_owned(),
            method: Method::Regex,
            context: Context::Code,
        })
        .expect("test finding is valid")
    }

    #[test]
    fn ast_go_broken_source_is_unknown() {
        let broken = "package crypto\nfunc makeKey() { rsa.GenerateKey(rand.Reader, 2048)\n";
        let offset = broken.find("rsa.").expect("broken source has rsa");
        assert_eq!(GoClassifier.classify(broken, offset), Context::Unknown);
    }

    #[test]
    fn ast_go_out_of_range_offset_is_unknown() {
        assert_eq!(
            GoClassifier.classify(SOURCE, SOURCE.len()),
            Context::Unknown
        );
        assert_eq!(
            GoClassifier.classify(SOURCE, SOURCE.len() + 10),
            Context::Unknown
        );
    }
}
