//! Dependency-library map loaded from `rules/libraries.toml`.
//!
//! The map answers one question: does a manifest dependency name correspond to
//! a known cryptographic library, and what does that library's default
//! primitive set imply for post-quantum risk? It deliberately carries no
//! versions or CVE data.

use std::collections::HashMap;

use crate::error::{OrionError, Result};
use crate::model::AssetType;
use crate::rules::schema::{LibraryDef, LibraryFile};

// `build.rs` writes this file into `OUT_DIR`. It defines
// `EMBEDDED_LIBRARIES`.
include!(concat!(env!("OUT_DIR"), "/embedded_libraries.rs"));

/// Dependency ecosystem a library name belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Ecosystem {
    /// Python Package Index name.
    PyPI,
    /// npm package name.
    Npm,
    /// Go module path.
    Go,
    /// Maven `groupId:artifactId` coordinate.
    Maven,
    /// Cargo crate name.
    Cargo,
}

impl Ecosystem {
    /// Every ecosystem name accepted in `libraries.toml`, in error-message
    /// order.
    pub const NAMES: &str = "pypi, npm, go, maven, cargo";

    /// Parse an ecosystem name exactly as it appears in a map file.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "pypi" => Some(Self::PyPI),
            "npm" => Some(Self::Npm),
            "go" => Some(Self::Go),
            "maven" => Some(Self::Maven),
            "cargo" => Some(Self::Cargo),
            _ => None,
        }
    }

    /// Canonical name for this ecosystem.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::PyPI => "pypi",
            Self::Npm => "npm",
            Self::Go => "go",
            Self::Maven => "maven",
            Self::Cargo => "cargo",
        }
    }

    /// Normalise `name` for lookup within this ecosystem.
    ///
    /// PyPI applies PEP 503 normalisation; Cargo treats `-` and `_` as
    /// interchangeable; npm, Go and Maven names are lowercase plus trimmed.
    #[must_use]
    pub fn normalized_name(self, name: &str) -> String {
        let lower = name.trim().to_ascii_lowercase();
        match self {
            Self::PyPI => normalize_pypi(&lower),
            Self::Cargo => lower.replace('_', "-"),
            Self::Npm | Self::Go | Self::Maven => lower,
        }
    }
}

fn normalize_pypi(name: &str) -> String {
    let mut normalized = String::with_capacity(name.len());
    let mut previous_separator = false;
    for character in name.chars() {
        if matches!(character, '-' | '_' | '.') {
            if !previous_separator {
                normalized.push('-');
                previous_separator = true;
            }
        } else {
            normalized.push(character);
            previous_separator = false;
        }
    }
    normalized
}

/// Key under which a library is stored and looked up.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct LibraryKey {
    ecosystem: Ecosystem,
    name: String,
}

/// A validated library-map entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryEntry {
    /// Ecosystem of the package name.
    pub ecosystem: Ecosystem,
    /// Original lowercase name from the map file.
    pub name: String,
    /// Broad algorithm family.
    pub family: String,
    /// Human-readable label.
    pub label: String,
    /// Whether the library's default primitives are quantum-vulnerable.
    pub quantum_vulnerable: bool,
    /// Short explanation carried from the map file.
    pub note: String,
    /// CycloneDX asset classification.
    pub asset_type: AssetType,
}

/// A validated collection of known cryptographic libraries.
#[derive(Debug, Clone, Default)]
pub struct LibraryMap {
    entries: HashMap<LibraryKey, LibraryEntry>,
}

impl LibraryMap {
    /// Load and validate libraries from `(file name, TOML content)` pairs.
    ///
    /// The file name is used only in parse and duplicate-key diagnostics; it
    /// is never treated as a path.
    ///
    /// # Errors
    ///
    /// Returns [`OrionError::Rule`] when a document is not valid TOML, contains
    /// an unknown field, an unknown ecosystem, an uppercase or empty name, or
    /// a duplicate `(ecosystem, name)` key.
    pub fn from_toml_strs(sources: &[(&str, &str)]) -> Result<Self> {
        let mut entries = HashMap::new();
        let mut seen: HashMap<LibraryKey, &str> = HashMap::new();

        for (file_name, content) in sources {
            let file: LibraryFile = toml::from_str(content)
                .map_err(|error| OrionError::Rule(format!("library file {file_name}: {error}")))?;

            for definition in file.libraries {
                let entry = validate_library(definition)?;
                let key = LibraryKey {
                    ecosystem: entry.ecosystem,
                    name: entry.ecosystem.normalized_name(&entry.name),
                };

                if let Some(previous) = seen.get(&key) {
                    return Err(library_error(
                        &key.name,
                        "name",
                        format!(
                            "duplicate library key {}:{} (already defined in {previous})",
                            key.ecosystem.as_str(),
                            key.name
                        ),
                    ));
                }

                seen.insert(key.clone(), file_name);
                entries.insert(key, entry);
            }
        }

        Ok(Self { entries })
    }

    /// Load the library map embedded at build time from `rules/libraries.toml`.
    ///
    /// # Errors
    ///
    /// Returns [`OrionError::Rule`] if any embedded entry fails validation.
    pub fn embedded() -> Result<Self> {
        Self::from_toml_strs(EMBEDDED_LIBRARIES)
    }

    /// Look up a dependency by ecosystem and manifest name.
    ///
    /// The name is normalised with [`Ecosystem::normalized_name`] first.
    #[must_use]
    pub fn get(&self, ecosystem: Ecosystem, name: &str) -> Option<&LibraryEntry> {
        let key = LibraryKey {
            ecosystem,
            name: ecosystem.normalized_name(name),
        };
        self.entries.get(&key)
    }

    /// Every ecosystem represented in the map, sorted by name.
    #[must_use]
    pub fn ecosystems(&self) -> Vec<Ecosystem> {
        let mut ecosystems = self
            .entries
            .keys()
            .map(|key| key.ecosystem)
            .collect::<Vec<_>>();
        ecosystems.sort_by_key(|ecosystem| ecosystem.as_str());
        ecosystems.dedup();
        ecosystems
    }

    /// Number of entries in the map.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the map contains no entries.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

fn validate_library(definition: LibraryDef) -> Result<LibraryEntry> {
    let ecosystem = Ecosystem::parse(&definition.ecosystem).ok_or_else(|| {
        library_error(
            &definition.name,
            "ecosystem",
            format!(
                "unknown ecosystem {:?}; expected one of {}",
                definition.ecosystem,
                Ecosystem::NAMES
            ),
        )
    })?;

    validate_name(&definition.name)?;
    validate_text(&definition.name, "family", &definition.family)?;
    validate_text(&definition.name, "label", &definition.label)?;
    validate_text(&definition.name, "note", &definition.note)?;

    Ok(LibraryEntry {
        ecosystem,
        name: definition.name,
        family: definition.family,
        label: definition.label,
        quantum_vulnerable: definition.quantum_vulnerable,
        note: definition.note,
        asset_type: definition.asset_type.unwrap_or(AssetType::Algorithm),
    })
}

fn validate_name(name: &str) -> Result<()> {
    if name.is_empty() {
        return Err(library_error(name, "name", "must not be empty"));
    }
    if name.chars().any(char::is_uppercase) {
        return Err(library_error(name, "name", "must be lowercase"));
    }
    if name.chars().any(char::is_whitespace) {
        return Err(library_error(name, "name", "must not contain whitespace"));
    }
    Ok(())
}

fn validate_text(name: &str, field: &str, value: &str) -> Result<()> {
    if value.trim().is_empty() {
        return Err(library_error(name, field, "must not be empty".to_owned()));
    }
    Ok(())
}

fn library_error(name: &str, field: &str, detail: impl std::fmt::Display) -> OrionError {
    OrionError::Rule(format!("library {name} field {field}: {detail}"))
}

#[cfg(test)]
mod tests {
    use super::{Ecosystem, LibraryMap};
    use crate::error::OrionError;
    use crate::model::AssetType;

    const VALID_LIBRARY: &str = r#"
[[library]]
ecosystem = "cargo"
name = "rsa"
family = "asymmetric-encryption"
label = "Rust rsa"
quantum_vulnerable = true
note = "RSA is broken by Shor's algorithm."
"#;

    fn assert_library_error(error: &OrionError, field: &str) {
        let OrionError::Rule(message) = error else {
            panic!("expected a rule error, got {error:?}");
        };
        assert!(
            message.contains(field),
            "expected field {field} in error: {message}"
        );
    }

    #[test]
    fn library_map_loads_a_valid_entry() {
        let map = LibraryMap::from_toml_strs(&[("libraries.toml", VALID_LIBRARY)])
            .expect("valid library must load");

        assert_eq!(map.len(), 1);
        let entry = map
            .get(Ecosystem::Cargo, "rsa")
            .expect("cargo rsa must resolve");
        assert_eq!(entry.family, "asymmetric-encryption");
        assert_eq!(entry.asset_type, AssetType::Algorithm);
        assert!(entry.quantum_vulnerable);
    }

    #[test]
    fn library_map_rejects_duplicate_keys() {
        let error = LibraryMap::from_toml_strs(&[
            ("first.toml", VALID_LIBRARY),
            ("second.toml", VALID_LIBRARY),
        ])
        .expect_err("duplicate keys must be rejected");
        assert_library_error(&error, "name");
    }

    #[test]
    fn library_map_rejects_uppercase_names() {
        let source = VALID_LIBRARY.replace("name = \"rsa\"", "name = \"RSA\"");
        let error = LibraryMap::from_toml_strs(&[("libraries.toml", &source)])
            .expect_err("uppercase names must be rejected");
        assert_library_error(&error, "name");
    }

    #[test]
    fn library_map_rejects_unknown_ecosystems() {
        let source = VALID_LIBRARY.replace("ecosystem = \"cargo\"", "ecosystem = \"pypi2\"");
        let error = LibraryMap::from_toml_strs(&[("libraries.toml", &source)])
            .expect_err("unknown ecosystems must be rejected");
        assert_library_error(&error, "ecosystem");
    }

    #[test]
    fn library_map_rejects_empty_notes() {
        let source = VALID_LIBRARY.replace(
            "note = \"RSA is broken by Shor's algorithm.\"",
            "note = \"\"",
        );
        let error = LibraryMap::from_toml_strs(&[("libraries.toml", &source)])
            .expect_err("empty notes must be rejected");
        assert_library_error(&error, "note");
    }

    #[test]
    fn library_map_rejects_unknown_fields() {
        let source = format!("{VALID_LIBRARY}\nunexpected = true\n");
        let error = LibraryMap::from_toml_strs(&[("libraries.toml", &source)])
            .expect_err("unknown fields must be rejected");
        let message = error.to_string();
        assert!(
            message.contains("unknown field"),
            "expected an unknown-field error, got: {message}"
        );
    }

    #[test]
    fn library_map_normalises_pypi_and_cargo_names() {
        let map = LibraryMap::from_toml_strs(&[
            (
                "libraries.toml",
                r#"
[[library]]
ecosystem = "pypi"
name = "pycryptodome"
family = "crypto-library"
label = "PyCryptodome"
quantum_vulnerable = true
note = "Classic primitives."
"#,
            ),
            (
                "cargo.toml",
                r#"
[[library]]
ecosystem = "cargo"
name = "ml-kem"
family = "post-quantum"
label = "ml-kem"
quantum_vulnerable = false
note = "Post-quantum KEM."
"#,
            ),
        ])
        .expect("valid libraries must load");

        assert!(map.get(Ecosystem::PyPI, "PyCryptodome").is_some());
        assert!(map.get(Ecosystem::Cargo, "ml_kem").is_some());
    }

    #[test]
    fn embedded_library_map_contains_the_expected_entries() {
        let map = LibraryMap::embedded().expect("embedded libraries must load");

        assert!(map.len() >= 30, "the starter map must carry ~30 entries");
        assert!(
            map.get(Ecosystem::Cargo, "rsa")
                .is_some_and(|entry| entry.quantum_vulnerable)
        );
        assert!(
            map.get(Ecosystem::PyPI, "liboqs-python")
                .is_some_and(|entry| !entry.quantum_vulnerable)
        );
        assert!(
            map.get(Ecosystem::Cargo, "rustls")
                .is_some_and(|entry| entry.asset_type == AssetType::Protocol)
        );
    }
}
