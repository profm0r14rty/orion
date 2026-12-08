//! Serde schema for the rule TOML format.
//!
//! These types mirror the on-disk format one-to-one. They deliberately keep
//! languages as strings so the loader can report an unknown language together
//! with the rule id and field that contains it. The loader converts a
//! [`RuleDef`] into a validated [`crate::rules::loader::Rule`].

use serde::Deserialize;

use crate::model::AssetType;

/// Source languages a rule pattern or test may target.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    /// Python source.
    Python,
    /// JavaScript source.
    JavaScript,
    /// TypeScript source.
    TypeScript,
    /// Java source.
    Java,
    /// Go source.
    Go,
    /// C source.
    C,
    /// C++ source.
    Cpp,
    /// Rust source.
    Rust,
}

impl Language {
    /// Every supported language name, in the order used in error messages.
    pub const NAMES: &str = "python, javascript, typescript, java, go, c, cpp, rust";

    /// Parse a language name exactly as it appears in a rule file.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "python" => Some(Self::Python),
            "javascript" => Some(Self::JavaScript),
            "typescript" => Some(Self::TypeScript),
            "java" => Some(Self::Java),
            "go" => Some(Self::Go),
            "c" => Some(Self::C),
            "cpp" => Some(Self::Cpp),
            "rust" => Some(Self::Rust),
            _ => None,
        }
    }

    /// Canonical name for this language.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Python => "python",
            Self::JavaScript => "javascript",
            Self::TypeScript => "typescript",
            Self::Java => "java",
            Self::Go => "go",
            Self::C => "c",
            Self::Cpp => "cpp",
            Self::Rust => "rust",
        }
    }
}

impl std::fmt::Display for Language {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// A complete rule file: a top-level array of `[[rule]]` tables.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuleFile {
    /// The rules declared by this file.
    #[serde(default, rename = "rule")]
    pub rules: Vec<RuleDef>,
}

/// One `[[rule]]` table.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuleDef {
    /// Stable identifier, `ORION-<FAMILY>-<NNN>`.
    pub id: String,
    /// Human-readable rule name.
    pub name: String,
    /// Broad algorithm family, for example `RSA`.
    pub family: String,
    /// CycloneDX asset classification.
    pub asset_type: AssetType,
    /// Whether Shor or Grover breaks the asset.
    pub quantum_vulnerable: bool,
    /// Whether the asset is already broken by classical attacks.
    pub classically_broken: bool,
    /// Estimated years until a cryptographically relevant quantum computer.
    pub threat_horizon_years: u32,
    /// Minimum key size that remains safe under Grover's algorithm.
    #[serde(default)]
    pub min_quantum_safe_key_bits: Option<u32>,
    /// Lowercase literal strings used by the Aho-Corasick prefilter.
    pub needles: Vec<String>,
    /// Reject a match when the next character is in this set.
    #[serde(default)]
    pub exclude_if_followed_by: Option<String>,
    /// Optional regex that extracts the key size from a matched line.
    #[serde(default)]
    pub key_size_regex: Option<String>,
    /// Language-specific regex patterns.
    #[serde(default, rename = "pattern")]
    pub patterns: Vec<PatternDef>,
    /// Post-quantum migration recommendation.
    pub recommendation: RecommendationDef,
    /// Self-tests carried by the rule.
    #[serde(default, rename = "test")]
    pub tests: Vec<TestDef>,
}

/// One `[[rule.pattern]]` table.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PatternDef {
    /// Source language this pattern applies to.
    pub language: String,
    /// Regular expression, using the `regex` crate syntax.
    pub regex: String,
    /// Optional confidence override for this pattern.
    #[serde(default)]
    pub confidence: Option<f32>,
}

/// The `[rule.recommendation]` table.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecommendationDef {
    /// Recommended replacement algorithm.
    pub algorithm: String,
    /// FIPS standard or other normative reference.
    pub fips_reference: String,
    /// Why this algorithm is recommended.
    pub rationale: String,
    /// Advisory about latency or performance impact.
    pub latency_note: String,
    /// Advisory about migration complexity.
    pub migration_note: String,
}

/// One `[[rule.test]]` table.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TestDef {
    /// Source language of the test snippet.
    pub language: String,
    /// Snippet the rule is tested against.
    pub code: String,
    /// Lines the rule must match, with an optional key size.
    #[serde(default)]
    pub expect: Vec<ExpectedDef>,
    /// Set to `true` when the rule must not match the snippet.
    #[serde(default)]
    pub expect_none: bool,
}

/// One expected match inside a `[[rule.test]]` table.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExpectedDef {
    /// One-based line number the rule must match.
    pub line: u32,
    /// Key size in bits the match must report, when relevant.
    #[serde(default)]
    pub key_size_bits: Option<u32>,
}
