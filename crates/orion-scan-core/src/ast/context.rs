//! Source-context classification and the confidence policy built on it.
//!
//! A classifier answers one question about an existing regex match: was it
//! found in executable code, in a comment, or in a string literal? The answer
//! is expressed as the shared [`Context`] enum. Confidence is derived from the
//! context in exactly one place, [`adjust_confidence`], so every language
//! backend applies the same policy.

use crate::model::Context;

/// Multiplier applied to matches that are not executable code.
pub const DOWNGRADE_FACTOR: f32 = 0.3;

/// Classifies one byte offset in a source file.
///
/// Implementations must be deterministic, must never panic on malformed
/// input, and must return [`Context::Unknown`] when the source cannot be
/// parsed or the offset cannot be mapped to a node.
pub trait Classifier {
    /// Return the source context that contains `byte_offset` in `source`.
    fn classify(&self, source: &str, byte_offset: usize) -> Context;
}

/// Apply the shared context policy to a regex confidence.
///
/// Comments and standalone/docstring strings are weak evidence and keep 30%
/// of the regex confidence. Code keeps full confidence; a call argument such
/// as `getInstance("RSA")` is classified as code, so it keeps full
/// confidence too. [`Context::Unknown`] (parse failure or an unmappable
/// offset) also keeps the original value.
#[must_use]
pub fn adjust_confidence(confidence: f32, context: Context) -> f32 {
    match context {
        Context::Comment | Context::StringLiteral => confidence * DOWNGRADE_FACTOR,
        Context::Code | Context::Unknown => confidence,
    }
}

#[cfg(test)]
mod tests {
    use crate::model::Context;

    use super::{DOWNGRADE_FACTOR, adjust_confidence};

    #[test]
    fn ast_context_confidence_policy_is_shared() {
        assert!((adjust_confidence(1.0, Context::Code) - 1.0).abs() < f32::EPSILON);
        assert!(
            (adjust_confidence(1.0, Context::Unknown) - 1.0).abs() < f32::EPSILON,
            "an unparseable file must not lose confidence"
        );
        assert!((adjust_confidence(1.0, Context::Comment) - DOWNGRADE_FACTOR).abs() < f32::EPSILON);
        assert!(
            (adjust_confidence(1.0, Context::StringLiteral) - DOWNGRADE_FACTOR).abs()
                < f32::EPSILON
        );
        assert!((adjust_confidence(0.6, Context::Comment) - 0.18).abs() < 0.000_001);
        assert!((adjust_confidence(0.8, Context::StringLiteral) - 0.24).abs() < 0.000_001);
    }
}
