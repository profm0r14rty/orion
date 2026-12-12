//! C++ source-context classifier backed by tree-sitter.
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

/// Stateless C++ classifier. Parser state lives in a per-thread cache.
#[derive(Debug, Default, Clone, Copy)]
pub struct CppClassifier;

impl CppClassifier {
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

impl Classifier for CppClassifier {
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
            "comment" => return Context::Comment,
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
/// A string passed to a call or constructor expression
/// (`RSA_generate_key_ex(rsa, 2048, e, NULL)`, `new Widget("RSA")`) is real
/// usage and stays [`Context::Code`]. An include path is also code. Every
/// other string — a variable initializer, a macro body, a return value — is a
/// string literal.
fn classify_string(node: Node<'_>) -> Context {
    // Adjacent literals form a `concatenated_string`; classify the whole
    // group by the context of its outermost literal.
    let mut literal = node;
    while let Some(parent) = literal.parent() {
        if parent.kind() == "concatenated_string" {
            literal = parent;
        } else {
            break;
        }
    }

    let Some(parent) = literal.parent() else {
        return Context::StringLiteral;
    };

    let is_call_argument = parent.kind() == "argument_list";
    let is_import_path = parent.kind() == "preproc_include" && is_field(parent, literal, "path");

    if is_call_argument || is_import_path {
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
            parser
                .set_language(&tree_sitter_cpp::LANGUAGE.into())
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

    use super::CppClassifier;

    const SOURCE: &str = r#"// RSA_generate_key_ex(rsa, 2048, e, NULL) in a comment
#include <openssl/rsa.h>

static const char *note = "RSA_generate_key_ex(rsa, 2048, e, NULL)";

static void make_key(RSA *rsa, BIGNUM *e) {
    RSA_generate_key_ex(rsa, 2048, e, NULL);
}

static void log_key(void) {
    std::printf("%s\n", R"(RSA_generate_key_ex(rsa, 2048, e, NULL))");
}
"#;

    #[test]
    fn ast_cpp_classifies_code_comment_string_and_argument() {
        let comment = SOURCE
            .find("// RSA_generate_key_ex")
            .expect("comment needle");
        assert_eq!(CppClassifier.classify(SOURCE, comment), Context::Comment);

        let literal = SOURCE
            .find("\"RSA_generate_key_ex(rsa, 2048, e, NULL)\"")
            .expect("standalone string needle");
        assert_eq!(
            CppClassifier.classify(SOURCE, literal),
            Context::StringLiteral
        );

        let code = SOURCE.find("    RSA_generate_key_ex").expect("code needle");
        assert_eq!(CppClassifier.classify(SOURCE, code), Context::Code);

        let argument = SOURCE
            .rfind("RSA_generate_key_ex")
            .expect("argument needle");
        assert_eq!(
            CppClassifier.classify(SOURCE, argument),
            Context::Code,
            "a call argument is real usage and must stay code"
        );
    }

    #[test]
    fn ast_cpp_raw_string_initializer_is_string_literal() {
        let source = "const char *note = R\"(RSA_generate_key_ex(rsa, 2048, e, NULL))\";\n";
        let literal = source.find("RSA").expect("raw string needle");
        assert_eq!(
            CppClassifier.classify(source, literal),
            Context::StringLiteral
        );
    }

    #[test]
    fn ast_cpp_include_path_is_code() {
        let source = "#include \"openssl/rsa.h\"\n";
        let path = source.find("openssl").expect("include path");
        assert_eq!(CppClassifier.classify(source, path), Context::Code);
    }

    #[test]
    fn ast_cpp_block_comment_is_comment() {
        let source = "/* RSA_generate_key_ex(rsa, 2048, e, NULL) */\nint value = 1;\n";
        let comment = source.find("/* RSA").expect("block comment");
        assert_eq!(CppClassifier.classify(source, comment), Context::Comment);
    }

    #[test]
    fn ast_cpp_constructor_argument_string_is_code() {
        let source = "Widget *widget = new Widget(\"RSA_generate_key_ex\");\n";
        let argument = source.find("\"RSA_generate_key_ex").expect("argument");
        assert_eq!(CppClassifier.classify(source, argument), Context::Code);
    }

    #[test]
    fn ast_cpp_classify_findings_parses_once_for_the_whole_file() {
        let mut findings = vec![
            finding(1, 4, "comment"),
            finding(4, 28, "literal"),
            finding(7, 5, "code"),
        ];

        CppClassifier.classify_findings(SOURCE, &mut findings);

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
            path: "crypto.cpp".to_owned(),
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
            language: "cpp".to_owned(),
            method: Method::Regex,
            context: Context::Code,
        })
        .expect("test finding is valid")
    }

    #[test]
    fn ast_cpp_broken_source_is_unknown() {
        let broken = "static void broken( {\n    RSA_generate_key_ex(rsa, 2048, e, NULL);\n}\n";
        let offset = broken.find("RSA").expect("broken source has RSA");
        assert_eq!(CppClassifier.classify(broken, offset), Context::Unknown);
    }

    #[test]
    fn ast_cpp_out_of_range_offset_is_unknown() {
        assert_eq!(
            CppClassifier.classify(SOURCE, SOURCE.len()),
            Context::Unknown
        );
        assert_eq!(
            CppClassifier.classify(SOURCE, SOURCE.len() + 10),
            Context::Unknown
        );
    }
}
