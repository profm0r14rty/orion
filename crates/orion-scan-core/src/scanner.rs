//! Scanner extension point and the built-in regex scanner.
//!
//! [`Scanner`] is the public extension point other products implement. There
//! are no feature flags, license checks or capability gates in this crate:
//! every scanner supplied through [`crate::scan::ScanRequest`] runs the same
//! way.
//!
//! Scanners receive one file at a time and append findings to the supplied
//! sink. They must not print: the caller owns output and reporting.

use std::path::Path;

use crate::engine::{Prefilter, scan_text};
use crate::error::Result;
use crate::model::Finding;
use crate::rules::{Language, RuleSet};

/// Everything a [`Scanner`] may inspect about one file.
#[derive(Debug, Clone, Copy)]
pub struct FileContext<'a> {
    /// Scan-root-relative path using forward slashes.
    ///
    /// Treat this as untrusted: it comes from the scanned tree.
    pub rel_path: &'a str,
    /// Absolute path to the file on disk.
    ///
    /// Treat this as untrusted: it comes from the scanned tree.
    pub abs_path: &'a Path,
    /// Detected source language, or `None` when no rule target applies.
    pub language: Option<Language>,
    /// UTF-8 file contents. Non-UTF-8 bytes are replaced lossily by the
    /// caller before the file reaches a scanner.
    pub text: &'a str,
}

/// A source scanner that inspects one file at a time.
///
/// This trait is the extension point for additional detectors. Implementations
/// must be safe to call concurrently and must never print to stdout or stderr;
/// findings belong in `sink`.
///
/// A panic inside [`Scanner::scan_file`] is caught by the scan driver and
/// recorded as a skipped file. It never aborts the scan.
pub trait Scanner: Send + Sync {
    /// Stable, short identifier for this scanner, for example `regex`.
    ///
    /// The value is recorded in skip diagnostics and may be used by callers to
    /// distinguish scanner results. It must not change between releases.
    fn id(&self) -> &'static str;

    /// Scan one file and append every finding to `sink`.
    ///
    /// Returning an error skips this scanner for the current file; other
    /// scanners and other files continue. Implementations should append
    /// findings only for data they fully validated.
    fn scan_file(&self, ctx: &FileContext<'_>, sink: &mut Vec<Finding>) -> Result<()>;
}

/// Built-in scanner backed by the line-oriented regex engine.
///
/// This wraps the Phase 4.2 matching engine over the embedded rule set. Files
/// whose language could not be detected are ignored by this scanner; custom
/// scanners may still inspect them.
#[derive(Debug)]
pub struct RegexScanner {
    rule_set: RuleSet,
    prefilter: Prefilter,
}

impl RegexScanner {
    /// Build a regex scanner over an already-loaded rule set.
    #[must_use]
    pub fn new(rule_set: RuleSet) -> Self {
        let prefilter = Prefilter::build(&rule_set);
        Self {
            rule_set,
            prefilter,
        }
    }

    /// Build a regex scanner over the rules embedded at build time.
    ///
    /// # Errors
    ///
    /// Returns [`crate::OrionError::Rule`] when an embedded rule fails
    /// validation.
    pub fn embedded() -> Result<Self> {
        Ok(Self::new(RuleSet::embedded()?))
    }

    /// The rule set this scanner matches against.
    #[must_use]
    pub fn rule_set(&self) -> &RuleSet {
        &self.rule_set
    }
}

impl Scanner for RegexScanner {
    fn id(&self) -> &'static str {
        "regex"
    }

    fn scan_file(&self, ctx: &FileContext<'_>, sink: &mut Vec<Finding>) -> Result<()> {
        let Some(language) = ctx.language else {
            return Ok(());
        };
        sink.extend(scan_text(
            &self.rule_set,
            &self.prefilter,
            ctx.rel_path,
            language,
            ctx.text,
        ));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use crate::lang::Language;

    use super::{FileContext, RegexScanner, Scanner};

    #[test]
    fn regex_scanner_skips_files_without_a_language() {
        let scanner = RegexScanner::embedded().expect("embedded rules must load");
        let mut sink = Vec::new();
        let context = FileContext {
            rel_path: "notes.txt",
            abs_path: Path::new("notes.txt"),
            language: None,
            text: "RSA.generate(1024)",
        };

        scanner
            .scan_file(&context, &mut sink)
            .expect("unsupported language is not an error");

        assert!(sink.is_empty());
    }

    #[test]
    fn regex_scanner_finds_rsa_in_python() {
        let scanner = RegexScanner::embedded().expect("embedded rules must load");
        let mut sink = Vec::new();
        let context = FileContext {
            rel_path: "auth.py",
            abs_path: Path::new("auth.py"),
            language: Some(Language::Python),
            text: "key = RSA.generate(1024)\n",
        };

        scanner
            .scan_file(&context, &mut sink)
            .expect("python scan succeeds");

        assert_eq!(sink.len(), 1);
        assert_eq!(sink[0].path, "auth.py");
        assert_eq!(sink[0].key_size_bits, Some(1024));
    }
}
