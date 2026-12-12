//! Python source-context classifier backed by tree-sitter.
//!
//! Parsing is cached per thread: the first classification on a worker thread
//! builds a [`Parser`] once and reuses it for every later file on that
//! thread. A parse failure or a tree containing error nodes yields
//! [`Context::Unknown`], which leaves the regex confidence untouched.

use std::cell::RefCell;

use tree_sitter::{Parser, Tree};

use crate::ast::context::{Classifier, adjust_confidence};
use crate::model::{Context, Finding};

thread_local! {
    static PARSER: RefCell<Option<Parser>> = const { RefCell::new(None) };
}

/// Stateless Python classifier. Parser state lives in a per-thread cache.
#[derive(Debug, Default, Clone, Copy)]
pub struct PythonClassifier;

impl PythonClassifier {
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

impl Classifier for PythonClassifier {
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
            "string" => {
                return if node
                    .parent()
                    .is_some_and(|parent| parent.kind() == "expression_statement")
                {
                    // A module/function docstring or a bare string statement:
                    // documentation, not executable crypto.
                    Context::StringLiteral
                } else {
                    // A string used as a call argument or inside another
                    // expression is real usage, for example
                    // `Cipher.getInstance("RSA")`.
                    Context::Code
                };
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
                .set_language(&tree_sitter_python::LANGUAGE.into())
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

    use super::{PythonClassifier, byte_offset};

    const SOURCE: &str = r#"# RSA.generate(2048) in a comment
"""Module docstring mentioning RSA.generate(2048)."""

import hashlib

key = RSA.generate(2048)
digest = hashlib.new("md5", b"payload")
"#;

    fn classify_at(needle: &str) -> Context {
        let offset = SOURCE.find(needle).expect("needle must exist in fixture");
        PythonClassifier.classify(SOURCE, offset)
    }

    #[test]
    fn ast_python_classifies_code_comment_docstring_and_argument() {
        // The module docstring is the first string statement in the file.
        let docstring = SOURCE
            .find("Module docstring mentioning RSA.generate")
            .expect("docstring needle");
        assert_eq!(
            PythonClassifier.classify(SOURCE, docstring),
            Context::StringLiteral
        );

        let comment = SOURCE.find("# RSA.generate(2048)").expect("comment needle");
        assert_eq!(PythonClassifier.classify(SOURCE, comment), Context::Comment);

        let code = SOURCE.find("key = RSA.generate").expect("code needle");
        assert_eq!(PythonClassifier.classify(SOURCE, code), Context::Code);

        let argument = SOURCE.find("\"md5\"").expect("argument needle");
        assert_eq!(
            PythonClassifier.classify(SOURCE, argument),
            Context::Code,
            "a call argument is real usage and must stay code"
        );

        assert_eq!(
            classify_at("RSA.generate(2048) in a comment"),
            Context::Comment
        );
    }

    #[test]
    fn ast_python_classify_findings_parses_once_for_the_whole_file() {
        let mut findings = vec![
            finding(2, 1, "docstring"),
            finding(1, 1, "comment"),
            finding(6, 7, "code"),
        ];

        PythonClassifier.classify_findings(SOURCE, &mut findings);

        let contexts: Vec<Context> = findings.iter().map(|finding| finding.context).collect();
        assert_eq!(
            contexts,
            vec![Context::StringLiteral, Context::Comment, Context::Code]
        );
        assert!((findings[0].confidence - 0.3).abs() < 0.000_001);
        assert!((findings[1].confidence - 0.3).abs() < 0.000_001);
        assert!((findings[2].confidence - 1.0).abs() < f32::EPSILON);
    }

    fn finding(line: u32, column: u32, matched_text: &str) -> Finding {
        Finding::new(FindingSpec {
            rule_id: "ORION-TEST-001".to_owned(),
            path: "crypto.py".to_owned(),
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
            language: "python".to_owned(),
            method: Method::Regex,
            context: Context::Code,
        })
        .expect("test finding is valid")
    }

    #[test]
    fn ast_python_broken_source_is_unknown() {
        let broken = "key = RSA.generate(1024)\ndef broken(:\n";
        let offset = broken.find("RSA").expect("broken source has RSA");
        assert_eq!(PythonClassifier.classify(broken, offset), Context::Unknown);
    }

    #[test]
    fn ast_python_out_of_range_offset_is_unknown() {
        assert_eq!(
            PythonClassifier.classify(SOURCE, SOURCE.len()),
            Context::Unknown
        );
        assert_eq!(
            PythonClassifier.classify(SOURCE, SOURCE.len() + 10),
            Context::Unknown
        );
    }

    #[test]
    fn ast_python_byte_offset_uses_one_based_unicode_columns() {
        let source = "ab\néRSA\nlast";
        assert_eq!(byte_offset(source, 1, 1), Some(0));
        assert_eq!(byte_offset(source, 1, 2), Some(1));
        assert_eq!(byte_offset(source, 1, 3), None);
        // `é` is two bytes, so the third scalar on line 2 starts at byte 6.
        assert_eq!(byte_offset(source, 2, 1), Some(3));
        assert_eq!(byte_offset(source, 2, 3), Some(6));
        assert_eq!(byte_offset(source, 3, 1), Some(9));
        assert_eq!(byte_offset(source, 0, 1), None);
        assert_eq!(byte_offset(source, 1, 0), None);
        assert_eq!(byte_offset(source, 9, 1), None);
    }
}
