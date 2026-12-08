//! Rule packs: the TOML schema, loading and validation.
//!
//! Rule packs are data. The loader validates every rule before it is exposed
//! to the matching engine, and the embedded set is generated at build time
//! from the crate's own `rules/` directory.

pub mod library;
pub mod loader;
pub mod schema;

pub use library::{Ecosystem, LibraryEntry, LibraryMap};
pub use loader::{ExpectedMatch, Pattern, Rule, RuleSet, RuleTest};
pub use schema::Language;
