//! Source languages supported by Orion and the mapping from files to them.
//!
//! The variants mirror the rule schema. [`Language::family_key`] returns the
//! language key used by the legacy ECDAT scanner so parity tooling can compare
//! files across both implementations.

use std::path::Path;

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
    /// TLS, SSH and OpenSSL configuration files.
    Config,
}

/// File names that are always treated as configuration, regardless of the
/// directory they live in.
const CONFIG_FILE_NAMES: &[&str] = &["nginx.conf", "sshd_config", "ssh_config", "openssl.cnf"];

/// Directory names whose `*.conf` children are treated as configuration.
const CONFIG_DIR_NAMES: &[&str] = &["nginx", "conf.d", "sites-enabled", "ssh"];

impl Language {
    /// Every supported language name, in the order used in error messages.
    pub const NAMES: &str = "python, javascript, typescript, java, go, c, cpp, rust, config";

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
            "config" => Some(Self::Config),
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
            Self::Config => "config",
        }
    }

    /// Legacy ECDAT family key for this language.
    ///
    /// JavaScript and TypeScript share `javascript`, C and C++ share `c_cpp`,
    /// and Rust keeps its own `rust` key.
    #[must_use]
    pub const fn family_key(self) -> &'static str {
        match self {
            Self::Python => "python",
            Self::JavaScript | Self::TypeScript => "javascript",
            Self::Java => "java",
            Self::Go => "go",
            Self::C | Self::Cpp => "c_cpp",
            Self::Rust => "rust",
            Self::Config => "config",
        }
    }

    /// Detect a configuration file from its name or its parent directory.
    ///
    /// A file is configuration when it is named `nginx.conf`, `sshd_config`,
    /// `ssh_config` or `openssl.cnf`, or when it is a `*.conf` file inside a
    /// directory named `nginx`, `conf.d`, `sites-enabled` or `ssh`. The check
    /// is deliberately path-based rather than extension-based so unrelated
    /// `*.conf` files elsewhere in a repository are not misclassified.
    #[must_use]
    pub fn from_config_path(path: &Path) -> Option<Self> {
        let name = path.file_name()?.to_str()?;
        if CONFIG_FILE_NAMES.contains(&name) {
            return Some(Self::Config);
        }
        if !name.ends_with(".conf") {
            return None;
        }

        path.parent()?
            .components()
            .any(|component| match component {
                std::path::Component::Normal(part) => part
                    .to_str()
                    .is_some_and(|part| CONFIG_DIR_NAMES.contains(&part)),
                _ => false,
            })
            .then_some(Self::Config)
    }

    /// Detect a language from a path's extension.
    ///
    /// Returns `None` when the path has no extension or an unrecognised one.
    #[must_use]
    pub fn from_extension(path: &Path) -> Option<Self> {
        let extension = path.extension()?.to_str()?.to_ascii_lowercase();
        match extension.as_str() {
            "py" => Some(Self::Python),
            "js" | "mjs" | "cjs" | "jsx" => Some(Self::JavaScript),
            "ts" | "tsx" => Some(Self::TypeScript),
            "java" => Some(Self::Java),
            "go" => Some(Self::Go),
            "c" | "h" => Some(Self::C),
            "cpp" | "cc" | "cxx" | "hpp" | "hh" => Some(Self::Cpp),
            "rs" => Some(Self::Rust),
            _ => None,
        }
    }

    /// Detect a language from a path.
    ///
    /// Configuration files are checked first, then extensions. Extensionless
    /// files are finally inspected for a Python or Node shebang, matching the
    /// legacy ingestion behaviour.
    #[must_use]
    pub fn from_path(path: &Path) -> Option<Self> {
        if let Some(language) = Self::from_config_path(path) {
            return Some(language);
        }
        if let Some(language) = Self::from_extension(path) {
            return Some(language);
        }
        if path.extension().is_some() {
            return None;
        }
        Self::from_shebang_file(path)
    }

    /// Detect a Python or Node shebang from the start of a file.
    ///
    /// Only the first line is considered. Both direct interpreter paths
    /// (`#!/usr/bin/python3`) and `env` indirection
    /// (`#!/usr/bin/env python3`) are supported.
    #[must_use]
    pub fn from_shebang(prefix: &[u8]) -> Option<Self> {
        let line = prefix.split(|byte| *byte == b'\n').next()?;
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        let line = std::str::from_utf8(line).ok()?;
        let mut tokens = line.strip_prefix("#!")?.split_whitespace();

        let interpreter = interpreter_name(tokens.next()?)?;
        let interpreter = if interpreter == "env" {
            tokens.find_map(interpreter_name)?
        } else {
            interpreter
        };
        let interpreter = interpreter.to_ascii_lowercase();

        if interpreter.starts_with("python") || interpreter.starts_with("pypy") {
            Some(Self::Python)
        } else if interpreter == "node" || interpreter == "nodejs" {
            Some(Self::JavaScript)
        } else {
            None
        }
    }

    fn from_shebang_file(path: &Path) -> Option<Self> {
        use std::io::Read;

        let mut file = std::fs::File::open(path).ok()?;
        let mut buffer = [0_u8; 256];
        let read = file.read(&mut buffer).ok()?;
        Self::from_shebang(&buffer[..read])
    }
}

/// Return the file name of an interpreter token, skipping `env` options and
/// environment assignments.
fn interpreter_name(token: &str) -> Option<&str> {
    if token.starts_with('-') || token.contains('=') {
        return None;
    }
    Path::new(token).file_name()?.to_str()
}

impl std::fmt::Display for Language {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::Language;

    #[test]
    fn extensions_map_to_languages() {
        let cases = [
            ("a.py", Language::Python),
            ("a.js", Language::JavaScript),
            ("a.mjs", Language::JavaScript),
            ("a.cjs", Language::JavaScript),
            ("a.jsx", Language::JavaScript),
            ("a.ts", Language::TypeScript),
            ("a.tsx", Language::TypeScript),
            ("a.java", Language::Java),
            ("a.go", Language::Go),
            ("a.c", Language::C),
            ("a.h", Language::C),
            ("a.cpp", Language::Cpp),
            ("a.cc", Language::Cpp),
            ("a.cxx", Language::Cpp),
            ("a.hpp", Language::Cpp),
            ("a.hh", Language::Cpp),
            ("a.rs", Language::Rust),
        ];

        for (name, expected) in cases {
            assert_eq!(
                Language::from_path(Path::new(name)),
                Some(expected),
                "{name} must map to {expected}"
            );
        }
    }

    #[test]
    fn extensions_are_case_insensitive() {
        assert_eq!(
            Language::from_path(Path::new("MAIN.PY")),
            Some(Language::Python)
        );
        assert_eq!(
            Language::from_path(Path::new("Main.JsX")),
            Some(Language::JavaScript)
        );
    }

    #[test]
    fn unknown_and_missing_extensions_are_unsupported() {
        assert_eq!(Language::from_path(Path::new("notes.txt")), None);
        assert_eq!(Language::from_path(Path::new("Makefile")), None);
        assert_eq!(Language::from_path(Path::new("archive.tar.gz")), None);
    }

    #[test]
    fn family_keys_match_the_legacy_scanner() {
        assert_eq!(Language::Python.family_key(), "python");
        assert_eq!(Language::JavaScript.family_key(), "javascript");
        assert_eq!(Language::TypeScript.family_key(), "javascript");
        assert_eq!(Language::Java.family_key(), "java");
        assert_eq!(Language::Go.family_key(), "go");
        assert_eq!(Language::C.family_key(), "c_cpp");
        assert_eq!(Language::Cpp.family_key(), "c_cpp");
        assert_eq!(Language::Rust.family_key(), "rust");
        assert_eq!(Language::Config.family_key(), "config");
    }

    #[test]
    fn named_configuration_files_are_detected() {
        for name in ["nginx.conf", "sshd_config", "ssh_config", "openssl.cnf"] {
            assert_eq!(
                Language::from_path(Path::new(name)),
                Some(Language::Config),
                "{name} must be a configuration file"
            );
        }
    }

    #[test]
    fn conf_files_are_detected_only_in_known_directories() {
        for path in [
            "etc/nginx/site.conf",
            "etc/nginx/conf.d/site.conf",
            "etc/nginx/sites-enabled/site.conf",
            "etc/ssh/site.conf",
            "sites-enabled/app.conf",
        ] {
            assert_eq!(
                Language::from_path(Path::new(path)),
                Some(Language::Config),
                "{path} must be a configuration file"
            );
        }

        for path in ["config/site.conf", "etc/app/site.conf", "notes/nginx.txt"] {
            assert_eq!(
                Language::from_path(Path::new(path)),
                None,
                "{path} must not be a configuration file"
            );
        }
    }

    #[test]
    fn config_is_a_parseable_rule_language() {
        assert_eq!(Language::parse("config"), Some(Language::Config));
        assert_eq!(Language::Config.as_str(), "config");
    }

    #[test]
    fn shebangs_detect_python_and_node() {
        assert_eq!(
            Language::from_shebang(b"#!/usr/bin/python3\nprint('x')\n"),
            Some(Language::Python)
        );
        assert_eq!(
            Language::from_shebang(b"#!/usr/bin/env python3.12\n"),
            Some(Language::Python)
        );
        assert_eq!(
            Language::from_shebang(b"#!/usr/bin/env -S node --experimental\n"),
            Some(Language::JavaScript)
        );
        assert_eq!(
            Language::from_shebang(b"#!/usr/bin/nodejs\r\n"),
            Some(Language::JavaScript)
        );
        assert_eq!(Language::from_shebang(b"#!/bin/sh\n"), None);
        assert_eq!(Language::from_shebang(b"no shebang\n"), None);
    }

    #[test]
    fn extensionless_files_use_their_shebang() {
        let directory = tempfile::tempdir().expect("temp dir");
        let script = directory.path().join("run");
        std::fs::write(&script, b"#!/usr/bin/env python3\nprint('x')\n").expect("write script");

        assert_eq!(Language::from_path(&script), Some(Language::Python));

        let notes = directory.path().join("NOTES");
        std::fs::write(&notes, b"plain text\n").expect("write notes");
        assert_eq!(Language::from_path(&notes), None);
    }

    #[test]
    fn known_extensions_do_not_fall_back_to_shebangs() {
        let directory = tempfile::tempdir().expect("temp dir");
        let script = directory.path().join("script.js");
        std::fs::write(&script, b"#!/usr/bin/env python3\n").expect("write script");

        assert_eq!(Language::from_path(&script), Some(Language::JavaScript));
    }
}
