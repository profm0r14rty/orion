//! Optional abstract-syntax-tree analysis.
//!
//! The regex engine is the source of truth for *which* cryptographic
//! artefacts are reported. This module only refines the context and
//! confidence of those existing findings; it never adds or removes one.

pub mod c;
pub mod context;
pub mod cpp;
pub mod go;
pub mod java;
pub mod javascript;
pub mod python;
pub mod rust;
pub mod typescript;

pub use c::CClassifier;
pub use context::{Classifier, DOWNGRADE_FACTOR, adjust_confidence};
pub use cpp::CppClassifier;
pub use go::GoClassifier;
pub use java::JavaClassifier;
pub use javascript::JavascriptClassifier;
pub use python::{PythonClassifier, byte_offset};
pub use rust::RustClassifier;
pub use typescript::{TsxClassifier, TypeScriptClassifier};
