//! Optional project configuration from `.orion.toml`.
//!
//! The configuration file lives at the scan root and carries project defaults
//! for a small, fixed set of keys. Command-line flags always win over the
//! file; the merge happens in [`crate::commands::scan`].
//!
//! Parsing is deliberately strict: an unknown key, a value of the wrong type
//! or an unrecognised enum value is an error that names the offending key.
//! Silently ignoring a misspelled setting would hide a security decision.
//! Malformed TOML is reported by the TOML parser with its line and column.

use std::fs;
use std::path::{Path, PathBuf};

use crate::cli::{Compat, FailOn};

/// File name looked up at the scan root.
pub const FILE_NAME: &str = ".orion.toml";

/// Values read from `.orion.toml`.
///
/// Every field is optional so that "absent" is distinguishable from an
/// explicit value; the command layer then applies the CLI-over-file
/// precedence. `max_file_size` is in mebibytes, matching `--max-file-size`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FileConfig {
    /// Exit-code threshold when `--fail-on` is not given.
    pub fail_on: Option<FailOn>,
    /// Exclude globs used when `--exclude` is not given.
    pub exclude: Vec<String>,
    /// Rule ids that must not produce findings.
    pub disable: Vec<String>,
    /// CBOM compatibility mode when `--compat` is not given.
    pub compat: Option<Compat>,
    /// File-size ceiling in MiB when `--max-file-size` is not given.
    pub max_file_size_mb: Option<u64>,
}

/// Read `.orion.toml` from the scan root.
///
/// A missing file is not an error and yields [`FileConfig::default`]. Any
/// other read failure, malformed document or invalid value is an error whose
/// message is safe to print as one stderr line.
///
/// The file is looked up inside `root` when it is a directory. For a
/// single-file scan, the file's parent directory is the root.
///
/// # Errors
///
/// Returns a human-readable message when the file cannot be read or fails
/// validation.
pub fn load(root: &Path) -> Result<FileConfig, String> {
    let path = config_path(root);
    match fs::read_to_string(&path) {
        Ok(text) => {
            parse(&text).map_err(|error| format!("invalid config {}: {error}", path.display()))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(FileConfig::default()),
        Err(error) => Err(format!("could not read config {}: {error}", path.display())),
    }
}

/// The path of the configuration file for a scan root.
#[must_use]
pub fn config_path(root: &Path) -> PathBuf {
    if root.is_dir() {
        root.join(FILE_NAME)
    } else {
        root.parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."))
            .join(FILE_NAME)
    }
}

/// Parse and validate a configuration document.
///
/// # Errors
///
/// Returns a message naming the bad key or the TOML syntax error.
pub fn parse(text: &str) -> Result<FileConfig, String> {
    let table: toml::Table =
        toml::from_str(text).map_err(|error| format!("could not parse TOML: {error}"))?;

    let mut config = FileConfig::default();
    let mut unknown = Vec::new();

    for (key, value) in &table {
        match key.as_str() {
            "fail_on" => config.fail_on = Some(fail_on(key, value)?),
            "exclude" => config.exclude = string_list(key, value)?,
            "disable" => config.disable = string_list(key, value)?,
            "compat" => config.compat = Some(compat(key, value)?),
            "max_file_size" => config.max_file_size_mb = Some(max_file_size(key, value)?),
            other => unknown.push(other.to_owned()),
        }
    }

    if let Some(key) = unknown.into_iter().next() {
        return Err(format!(
            "unknown key {key:?}; expected one of fail_on, exclude, disable, compat, max_file_size"
        ));
    }

    Ok(config)
}

fn fail_on(key: &str, value: &toml::Value) -> Result<FailOn, String> {
    let text = string(key, value)?;
    match text.to_ascii_lowercase().as_str() {
        "critical" => Ok(FailOn::Critical),
        "high" => Ok(FailOn::High),
        "medium" => Ok(FailOn::Medium),
        "low" => Ok(FailOn::Low),
        _ => Err(format!(
            "key {key:?} must be one of critical, high, medium, low; got {text:?}"
        )),
    }
}

fn compat(key: &str, value: &toml::Value) -> Result<Compat, String> {
    let text = string(key, value)?;
    match text.to_ascii_lowercase().as_str() {
        "ecdat" => Ok(Compat::Ecdat),
        "none" => Ok(Compat::None),
        _ => Err(format!(
            "key {key:?} must be one of ecdat, none; got {text:?}"
        )),
    }
}

fn max_file_size(key: &str, value: &toml::Value) -> Result<u64, String> {
    let number = value
        .as_integer()
        .ok_or_else(|| format!("key {key:?} must be a positive integer number of MiB"))?;
    u64::try_from(number)
        .ok()
        .filter(|number| *number > 0)
        .ok_or_else(|| format!("key {key:?} must be a positive integer number of MiB"))
}

fn string_list(key: &str, value: &toml::Value) -> Result<Vec<String>, String> {
    let items = value
        .as_array()
        .ok_or_else(|| format!("key {key:?} must be an array of strings"))?;
    items
        .iter()
        .map(|item| {
            item.as_str()
                .map(str::to_owned)
                .ok_or_else(|| format!("key {key:?} must contain only strings"))
        })
        .collect()
}

fn string<'a>(key: &str, value: &'a toml::Value) -> Result<&'a str, String> {
    value
        .as_str()
        .ok_or_else(|| format!("key {key:?} must be a string"))
}

#[cfg(test)]
mod tests {
    use super::{FileConfig, parse};
    use crate::cli::{Compat, FailOn};

    #[test]
    fn parses_every_supported_key() {
        let config = parse(
            r#"
fail_on = "high"
exclude = ["vendor/**", "*.min.js"]
disable = ["ORION-HASH-001", "ORION-HASH-002"]
compat = "none"
max_file_size = 4
"#,
        )
        .expect("valid config must parse");

        assert_eq!(
            config,
            FileConfig {
                fail_on: Some(FailOn::High),
                exclude: vec!["vendor/**".to_owned(), "*.min.js".to_owned()],
                disable: vec!["ORION-HASH-001".to_owned(), "ORION-HASH-002".to_owned()],
                compat: Some(Compat::None),
                max_file_size_mb: Some(4),
            }
        );
    }

    #[test]
    fn an_empty_document_uses_defaults() {
        assert_eq!(parse("").expect("empty config"), FileConfig::default());
    }

    #[test]
    fn unknown_keys_are_named() {
        let error = parse("bogus = true\n").expect_err("unknown key must fail");
        assert!(error.contains("unknown key"), "{error}");
        assert!(error.contains("bogus"), "{error}");
    }

    #[test]
    fn wrong_types_and_values_name_the_key() {
        for (document, key) in [
            ("fail_on = \"bogus\"\n", "fail_on"),
            ("fail_on = 3\n", "fail_on"),
            ("compat = \"legacy\"\n", "compat"),
            ("max_file_size = 0\n", "max_file_size"),
            ("max_file_size = -1\n", "max_file_size"),
            ("max_file_size = \"2\"\n", "max_file_size"),
            ("exclude = \"vendor\"\n", "exclude"),
            ("disable = [1]\n", "disable"),
        ] {
            let error = parse(document).expect_err("invalid config must fail");
            assert!(error.contains(key), "{document:?} must name {key}: {error}");
        }
    }

    #[test]
    fn malformed_toml_reports_a_parse_error() {
        let error = parse("fail_on = [\n").expect_err("malformed TOML must fail");
        assert!(error.contains("parse TOML"), "{error}");
    }
}
