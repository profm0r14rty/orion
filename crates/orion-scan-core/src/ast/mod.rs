//! Optional abstract-syntax-tree analysis.
//!
//! The regex engine is the source of truth for *which* cryptographic
//! artefacts are reported. This module only refines the context and
//! confidence of those existing findings; it never adds or removes one.

pub mod context;
pub mod python;

pub use context::{Classifier, DOWNGRADE_FACTOR, adjust_confidence};
pub use python::{PythonClassifier, byte_offset};
