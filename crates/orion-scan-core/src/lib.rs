//! Core library for Orion, an offline cryptographic inventory scanner.
//!
//! The crate exposes the shared typed data model and error types, rule packs,
//! language detection, the file walker, the matching engine, and the public
//! [`scan`] entry point together with the [`Scanner`] extension trait.
//! Risk assessment, recommendations and exporters build on those results.

#[cfg(feature = "ast")]
pub mod ast;
pub mod cbom;
pub mod certs;
pub mod engine;
pub mod error;
pub mod export;
pub mod git_url;
pub mod lang;
pub mod manifest;
pub mod model;
pub mod recommend;
pub mod risk;
pub mod rules;
pub mod scan;
pub mod scanner;
pub mod walk;

#[cfg(feature = "ast")]
pub use ast::{Classifier, DOWNGRADE_FACTOR, PythonClassifier, adjust_confidence, byte_offset};
pub use cbom::{CbomOptions, to_cbom};
pub use certs::{
    CERT_CONFIDENCE, CERT_RULE_ID, CertAsset, CertScanner, parse_der_certificate, parse_pem,
};
pub use error::{OrionError, Result};
pub use export::{to_html, to_json, to_markdown, to_sarif, to_summary};
pub use git_url::{
    Allowlist, CloneInvocation, CloneOptions, ClonedRepo, Resolver, SystemResolver, ValidatedUrl,
    build_clone_invocation, clone_repository, is_disallowed_address, validate_git_url,
};
pub use manifest::{
    LIBRARY_CONFIDENCE, LIBRARY_RULE_ID, ManifestDependency, ManifestScanner, parse_manifest,
};
pub use model::{
    AssetType, Context, Finding, FindingSpec, MAX_MATCHED_TEXT_CHARS, Method, Recommendation, Risk,
    RiskLevel, ScanReport, ScoredFinding,
};
pub use recommend::recommend;
pub use risk::{RiskOptions, RuleMeta, assess, classify_urgency, score};
pub use rules::{
    Ecosystem, ExpectedMatch, Language, LibraryEntry, LibraryMap, Pattern, Rule, RuleSet, RuleTest,
};
pub use scan::{
    Progress, ScanFindings, ScanRequest, SkipReason, SkippedFile, builtin_scanners, scan,
};
pub use scanner::{FileContext, RegexScanner, Scanner};
pub use walk::{FileEntry, WalkOptions, WalkReport};

/// Crate version taken from Cargo package metadata.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    use super::VERSION;

    #[test]
    fn version_is_not_empty() {
        assert!(!VERSION.is_empty());
    }
}
