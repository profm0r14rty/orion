//! TypeScript and TSX source-context classifiers backed by tree-sitter.
//!
//! TypeScript has two grammars: one for `.ts` files and one for `.tsx` files.
//! [`TypeScriptClassifier`] uses the TypeScript grammar; [`TsxClassifier`]
//! uses the TSX grammar, so JSX in a component does not make the whole file
//! unparseable.
//!
//! Parsing is cached per thread: the first classification of each dialect on
//! a worker thread builds a [`Parser`] once and reuses it for every later
//! file on that thread. A parse failure or a tree containing error nodes
//! yields [`Context::Unknown`], which leaves the regex confidence untouched.

use std::cell::RefCell;

use tree_sitter::{Node, Parser, Tree};

use crate::ast::context::{Classifier, adjust_confidence};
use crate::model::{Context, Finding};

thread_local! {
    static PARSERS: RefCell<[Option<Parser>; 2]> = const { RefCell::new([None, None]) };
}

#[derive(Debug, Clone, Copy)]
enum Dialect {
    TypeScript,
    Tsx,
}

impl Dialect {
    const fn index(self) -> usize {
        match self {
            Self::TypeScript => 0,
            Self::Tsx => 1,
        }
    }

    fn language(self) -> tree_sitter::Language {
        match self {
            Self::TypeScript => tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
            Self::Tsx => tree_sitter_typescript::LANGUAGE_TSX.into(),
        }
    }
}

/// Stateless TypeScript classifier for `.ts` files.
#[derive(Debug, Default, Clone, Copy)]
pub struct TypeScriptClassifier;

/// Stateless TSX classifier for `.tsx` files.
#[derive(Debug, Default, Clone, Copy)]
pub struct TsxClassifier;

macro_rules! classifier {
    ($classifier:ident, $dialect:expr) => {
        impl $classifier {
            /// Refine every finding in `findings` against a single parse of
            /// `source`.
            ///
            /// The file is parsed once, then each `(line, column)` pair is
            /// mapped to a byte offset and a node. Parse failures, error
            /// trees and unmappable positions classify as
            /// [`Context::Unknown`]; the finding is still kept.
            pub fn classify_findings(&self, source: &str, findings: &mut [Finding]) {
                classify_findings(source, findings, $dialect);
            }
        }

        impl Classifier for $classifier {
            fn classify(&self, source: &str, byte_offset: usize) -> Context {
                classify(source, byte_offset, $dialect)
            }
        }
    };
}

classifier!(TypeScriptClassifier, Dialect::TypeScript);
classifier!(TsxClassifier, Dialect::Tsx);

fn classify_findings(source: &str, findings: &mut [Finding], dialect: Dialect) {
    if findings.is_empty() {
        return;
    }

    let tree = parse(source, dialect);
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

fn classify(source: &str, byte_offset: usize, dialect: Dialect) -> Context {
    if byte_offset >= source.len() {
        return Context::Unknown;
    }

    let Some(tree) = parse(source, dialect) else {
        return Context::Unknown;
    };
    classify_tree(&tree, byte_offset)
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
            "string" | "template_string" => return classify_string(node),
            _ => {}
        }

        match node.parent() {
            Some(parent) => node = parent,
            None => break,
        }
    }

    Context::Code
}

/// Classify a string or template-string node by where it is used.
///
/// A string passed to a call or constructor (`getInstance("RSA")`,
/// `require("crypto")`) is real usage and stays [`Context::Code`]. An import
/// path is also code. Every other string — a bare string statement, a
/// variable initializer, a documentation template — is a string literal.
fn classify_string(node: Node<'_>) -> Context {
    let Some(parent) = node.parent() else {
        return Context::StringLiteral;
    };

    let is_arguments = parent.kind() == "arguments"
        || (parent.kind() == "call_expression" && is_field(parent, node, "arguments"));
    let is_import_path = matches!(parent.kind(), "import_statement" | "export_statement")
        && is_field(parent, node, "source");

    if is_arguments || is_import_path {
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

fn parse(source: &str, dialect: Dialect) -> Option<Tree> {
    PARSERS.with(|cell| {
        let mut slots = cell.borrow_mut();
        let slot = &mut slots[dialect.index()];
        if slot.is_none() {
            let mut parser = Parser::new();
            parser.set_language(&dialect.language()).ok()?;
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

    use super::{TsxClassifier, TypeScriptClassifier};

    const SOURCE: &str = r#"// crypto.generateKeyPairSync("rsa") in a comment
const note: string = "crypto.generateKeyPairSync('rsa')";
import "crypto";

const key = crypto.generateKeyPairSync("rsa");
logger.debug("crypto.generateKeyPairSync('rsa')");
"#;

    #[test]
    fn ast_typescript_classifies_code_comment_string_and_argument() {
        let comment = SOURCE
            .find("// crypto.generateKeyPairSync")
            .expect("comment needle");
        assert_eq!(
            TypeScriptClassifier.classify(SOURCE, comment),
            Context::Comment
        );

        let literal = SOURCE
            .find("\"crypto.generateKeyPairSync('rsa')\"")
            .expect("standalone string needle");
        assert_eq!(
            TypeScriptClassifier.classify(SOURCE, literal),
            Context::StringLiteral
        );

        let import_path = SOURCE.find("\"crypto\"").expect("import path needle");
        assert_eq!(
            TypeScriptClassifier.classify(SOURCE, import_path),
            Context::Code,
            "an import path is not documentation"
        );

        let code = SOURCE
            .find("const key = crypto")
            .and_then(|offset| offset.checked_add("const key = ".len()))
            .expect("code needle");
        assert_eq!(TypeScriptClassifier.classify(SOURCE, code), Context::Code);

        let argument = SOURCE
            .find("logger.debug(")
            .and_then(|offset| offset.checked_add("logger.debug(".len()))
            .expect("argument needle");
        assert_eq!(
            TypeScriptClassifier.classify(SOURCE, argument),
            Context::Code,
            "a call argument is real usage and must stay code"
        );
    }

    #[test]
    fn ast_typescript_classify_findings_parses_once_for_the_whole_file() {
        let mut findings = vec![
            finding(1, 4, "comment"),
            finding(2, 22, "literal"),
            finding(5, 14, "code"),
        ];

        TypeScriptClassifier.classify_findings(SOURCE, &mut findings);

        let contexts: Vec<Context> = findings.iter().map(|finding| finding.context).collect();
        assert_eq!(
            contexts,
            vec![Context::Comment, Context::StringLiteral, Context::Code]
        );
        assert!((findings[0].confidence - 0.3).abs() < 0.000_001);
        assert!((findings[1].confidence - 0.3).abs() < 0.000_001);
        assert!((findings[2].confidence - 1.0).abs() < f32::EPSILON);
    }

    #[test]
    fn ast_typescript_tsx_grammar_parses_jsx() {
        let source = r#"// crypto.generateKeyPairSync("rsa") in a comment
const view = <p>{crypto.generateKeyPairSync("rsa").publicKey}</p>;
"#;

        let comment = source
            .find("// crypto.generateKeyPairSync")
            .expect("comment");
        assert_eq!(TsxClassifier.classify(source, comment), Context::Comment);

        let code = source
            .find("{crypto")
            .and_then(|offset| offset.checked_add(1))
            .expect("jsx expression");
        assert_eq!(TsxClassifier.classify(source, code), Context::Code);

        assert_eq!(
            TypeScriptClassifier.classify(source, code),
            Context::Unknown,
            "the plain TypeScript grammar must reject JSX"
        );
    }

    fn finding(line: u32, column: u32, matched_text: &str) -> Finding {
        Finding::new(FindingSpec {
            rule_id: "ORION-TEST-001".to_owned(),
            path: "crypto.ts".to_owned(),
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
            language: "typescript".to_owned(),
            method: Method::Regex,
            context: Context::Code,
        })
        .expect("test finding is valid")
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
    fn ast_typescript_out_of_range_offset_is_unknown() {
        assert_eq!(
            TypeScriptClassifier.classify(SOURCE, SOURCE.len()),
            Context::Unknown
        );
        assert_eq!(
            TypeScriptClassifier.classify(SOURCE, SOURCE.len() + 10),
            Context::Unknown
        );
    }
}
