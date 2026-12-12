//! Line-oriented matching engine.
//!
//! This module ports the legacy ECDAT `scan_file_content` semantics and adds an
//! Aho-Corasick prefilter. The prefilter is an optimisation only: whenever it
//! cannot rule a line out, the matcher runs the same regexes on the same lines
//! and produces byte-identical findings.

pub mod keysize;
pub mod matcher;
pub mod prefilter;
pub mod selftest;

pub use keysize::extract_key_size;
pub use matcher::scan_text;
pub use prefilter::{CandidateLine, Prefilter};
