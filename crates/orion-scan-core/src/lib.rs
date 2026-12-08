//! Core library for Orion, an offline cryptographic inventory scanner.
//!
//! The crate currently exposes the shared typed data model and error types
//! used by every later scanning, risk, recommendation and export phase.

pub mod engine;
pub mod error;
pub mod lang;
pub mod model;
pub mod rules;
pub mod walk;

pub use error::{OrionError, Result};
pub use model::{
    AssetType, Context, Finding, FindingSpec, MAX_MATCHED_TEXT_CHARS, Method, Recommendation, Risk,
    RiskLevel, ScanReport, ScoredFinding,
};
pub use rules::{ExpectedMatch, Language, Pattern, Rule, RuleSet, RuleTest};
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
