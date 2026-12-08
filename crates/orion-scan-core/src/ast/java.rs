//! Java source-context classifier backed by tree-sitter.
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

/// Stateless Java classifier. Parser state lives in a per-thread cache.
#[derive(Debug, Default, Clone, Copy)]
pub struct JavaClassifier;

impl JavaClassifier {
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

impl Classifier for JavaClassifier {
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
            // Java has two comment node kinds; both are documentation.
            "line_comment" | "block_comment" => return Context::Comment,
            "string_literal" => return classify_string(node),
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
/// A string passed to a call or constructor (`getInstance("RSA")`,
/// `new String("RSA")`) is real usage and stays [`Context::Code`]. Every other
/// string — a field or variable initializer, an annotation value, a return
/// value — is a string literal.
///
/// Java import declarations are identifier-based (`import java.security.KeyPairGenerator;`),
/// so the grammar has no string node to exempt there.
fn classify_string(node: Node<'_>) -> Context {
    let Some(parent) = node.parent() else {
        return Context::StringLiteral;
    };

    // `argument_list` is only produced for method invocations, object creation
    // and `this(...)`/`super(...)` constructor invocations.
    if parent.kind() == "argument_list" {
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
                .set_language(&tree_sitter_java::LANGUAGE.into())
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

    use super::JavaClassifier;

    const SOURCE: &str = r#"// KeyPairGenerator.getInstance("RSA") in a comment
class Crypto {
  String note = "KeyPairGenerator.getInstance('RSA')";
  KeyPairGenerator key() { return KeyPairGenerator.getInstance("RSA"); }
  void log() { logger.debug("KeyPairGenerator.getInstance('RSA')"); }
}
"#;

    #[test]
    fn ast_java_classifies_code_comment_string_and_argument() {
        let comment = SOURCE
            .find("// KeyPairGenerator.getInstance")
            .expect("comment needle");
        assert_eq!(JavaClassifier.classify(SOURCE, comment), Context::Comment);

        let literal = SOURCE
            .find("\"KeyPairGenerator.getInstance('RSA')\"")
            .expect("standalone string needle");
        assert_eq!(
            JavaClassifier.classify(SOURCE, literal),
            Context::StringLiteral
        );

        let code = SOURCE.find("KeyPairGenerator key()").expect("code needle");
        assert_eq!(JavaClassifier.classify(SOURCE, code), Context::Code);

        let call_argument = SOURCE
            .find("logger.debug(")
            .and_then(|offset| offset.checked_add("logger.debug(".len()))
            .expect("argument needle");
        assert_eq!(
            JavaClassifier.classify(SOURCE, call_argument),
            Context::Code,
            "a call argument is real usage and must stay code"
        );

        let constructor_argument = SOURCE
            .find("return KeyPairGenerator.getInstance(")
            .and_then(|offset| offset.checked_add("return KeyPairGenerator.getInstance(".len()))
            .expect("constructor argument needle");
        assert_eq!(
            JavaClassifier.classify(SOURCE, constructor_argument),
            Context::Code,
            "a string argument is real usage even at the call site"
        );
    }

    #[test]
    fn ast_java_classifies_block_comments() {
        let source = r#"class Crypto {
  /* KeyPairGenerator.getInstance("RSA") in a block comment */
  int value = 1;
}
"#;
        let comment = source.find("/* KeyPairGenerator").expect("block comment");
        assert_eq!(JavaClassifier.classify(source, comment), Context::Comment);
    }

    #[test]
    fn ast_java_constructor_expression_argument_is_code() {
        let source = "class Crypto { Object name = new String(\"RSA\"); }\n";
        let argument = source
            .find("new String(")
            .and_then(|offset| offset.checked_add("new String(".len()))
            .expect("constructor argument");
        assert_eq!(JavaClassifier.classify(source, argument), Context::Code);
    }

    #[test]
    fn ast_java_classify_findings_parses_once_for_the_whole_file() {
        let mut findings = vec![
            finding(1, 4, "comment"),
            finding(3, 18, "literal"),
            finding(4, 3, "code"),
        ];

        JavaClassifier.classify_findings(SOURCE, &mut findings);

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
            path: "Crypto.java".to_owned(),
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
            language: "java".to_owned(),
            method: Method::Regex,
            context: Context::Code,
        })
        .expect("test finding is valid")
    }

    #[test]
    fn ast_java_broken_source_is_unknown() {
        let broken = "class Crypto { KeyPairGenerator.getInstance(\"RSA\");\n";
        let offset = broken
            .find("KeyPairGenerator")
            .expect("broken source has a key");
        assert_eq!(JavaClassifier.classify(broken, offset), Context::Unknown);
    }

    #[test]
    fn ast_java_out_of_range_offset_is_unknown() {
        assert_eq!(
            JavaClassifier.classify(SOURCE, SOURCE.len()),
            Context::Unknown
        );
        assert_eq!(
            JavaClassifier.classify(SOURCE, SOURCE.len() + 10),
            Context::Unknown
        );
    }
}
