//! Error types shared by every Orion component.

use std::path::PathBuf;

/// Errors produced by Orion's core library.
///
/// The variants map to the CLI's exit-code contract: invalid input is a usage
/// error, while I/O, rule, export and scan failures are runtime errors.
#[derive(Debug, thiserror::Error)]
pub enum OrionError {
    /// The caller supplied a value that violates a model invariant.
    #[error("invalid input: {0}")]
    InvalidInput(String),

    /// A filesystem operation failed while reading or writing `path`.
    #[error("I/O error at {path}: {source}")]
    Io {
        /// Path involved in the failed operation.
        path: PathBuf,
        /// Underlying I/O error.
        #[source]
        source: std::io::Error,
    },

    /// A rule pack could not be loaded, parsed or validated.
    #[error("rule error: {0}")]
    Rule(String),

    /// An exporter could not serialise or write its payload.
    #[error("export error: {0}")]
    Export(String),

    /// A scan failed for a reason other than direct I/O.
    #[error("scan error: {0}")]
    Scan(String),
}

impl OrionError {
    /// Build an [`OrionError::Io`] from a path and an I/O error.
    pub fn io(path: impl Into<PathBuf>, source: std::io::Error) -> Self {
        Self::Io {
            path: path.into(),
            source,
        }
    }
}

/// Convenience alias for results returned by the core library.
pub type Result<T> = std::result::Result<T, OrionError>;

#[cfg(test)]
mod tests {
    use super::OrionError;

    #[test]
    fn io_helper_preserves_path_and_source() {
        let error = OrionError::io(
            "src/lib.rs",
            std::io::Error::new(std::io::ErrorKind::NotFound, "missing"),
        );
        match error {
            OrionError::Io { path, source } => {
                assert_eq!(path, std::path::Path::new("src/lib.rs"));
                assert_eq!(source.kind(), std::io::ErrorKind::NotFound);
            }
            other => panic!("expected Io variant, got {other:?}"),
        }
    }

    #[test]
    fn display_does_not_expose_a_backtrace() {
        let error = OrionError::InvalidInput("confidence out of range".to_owned());
        assert_eq!(error.to_string(), "invalid input: confidence out of range");
    }
}
