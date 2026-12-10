//! Helpers shared by the snapshot tests.
//!
//! Payload snapshots must never depend on the crate version: a release bump
//! would rewrite every export snapshot. The exporters still print the real
//! version; tests redact it to a stable placeholder before snapshotting.

/// Replace the running crate version with `[VERSION]`.
pub fn redact_version(text: &str) -> String {
    text.replace(env!("CARGO_PKG_VERSION"), "[VERSION]")
}
