//! Dependency-manifest parsing and the manifest library scanner.
//!
//! Parsing is intentionally lightweight: it extracts declared package names
//! and the line they appear on, never resolving versions, transitive
//! dependencies or lockfile graphs. Manifest contents are untrusted input and
//! are never printed or interpreted as paths.

use serde_json::Value;

use crate::error::Result;
use crate::model::{Context, Finding, FindingSpec, Method};
use crate::rules::{Ecosystem, LibraryMap};
use crate::scanner::{FileContext, Scanner};

/// Stable rule id shared by every manifest library finding.
pub const LIBRARY_RULE_ID: &str = "ORION-LIB-001";

/// Confidence assigned to a manifest-derived library finding.
pub const LIBRARY_CONFIDENCE: f32 = 0.4;

/// One dependency declaration extracted from a manifest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManifestDependency {
    /// Ecosystem the manifest belongs to.
    pub ecosystem: Ecosystem,
    /// Package/module name as written in the manifest.
    pub name: String,
    /// One-based line number of the declaration.
    pub line: u32,
    /// Trimmed source line, used as the finding's matched text.
    pub matched_text: String,
}

/// Parse a manifest by file name.
///
/// Unknown manifest names yield no dependencies. Malformed content yields an
/// empty list rather than an error; callers scan untrusted trees where a broken
/// manifest must not abort the run.
#[must_use]
pub fn parse_manifest(file_name: &str, text: &str) -> Vec<ManifestDependency> {
    let ecosystem = match file_name.to_ascii_lowercase().as_str() {
        "requirements.txt" => Some(Ecosystem::PyPI),
        "package.json" => Some(Ecosystem::Npm),
        "go.mod" => Some(Ecosystem::Go),
        "pom.xml" => Some(Ecosystem::Maven),
        "cargo.toml" | "cargo.lock" => Some(Ecosystem::Cargo),
        _ => None,
    };
    let Some(ecosystem) = ecosystem else {
        return Vec::new();
    };

    let dependencies = match file_name.to_ascii_lowercase().as_str() {
        "requirements.txt" => parse_requirements(text),
        "package.json" => parse_package_json(text),
        "go.mod" => parse_go_mod(text),
        "pom.xml" => parse_pom_xml(text),
        "cargo.toml" => parse_cargo_toml(text),
        "cargo.lock" => parse_cargo_lock(text),
        _ => Vec::new(),
    };

    dependencies
        .into_iter()
        .map(|mut dependency| {
            dependency.ecosystem = ecosystem;
            dependency
        })
        .filter(|dependency| !dependency.name.trim().is_empty())
        .collect()
}

/// Scanner that flags known cryptographic libraries declared in manifests.
#[derive(Debug)]
pub struct ManifestScanner {
    library_map: LibraryMap,
}

impl ManifestScanner {
    /// Build a scanner over an already-loaded library map.
    #[must_use]
    pub fn new(library_map: LibraryMap) -> Self {
        Self { library_map }
    }

    /// Build a scanner over the library map embedded at build time.
    ///
    /// # Errors
    ///
    /// Returns [`crate::OrionError::Rule`] when an embedded library fails
    /// validation.
    pub fn embedded() -> Result<Self> {
        Ok(Self::new(LibraryMap::embedded()?))
    }

    /// The library map this scanner matches against.
    #[must_use]
    pub fn library_map(&self) -> &LibraryMap {
        &self.library_map
    }
}

impl Scanner for ManifestScanner {
    fn id(&self) -> &'static str {
        "manifest"
    }

    fn scan_file(&self, ctx: &FileContext<'_>, sink: &mut Vec<Finding>) -> Result<()> {
        let Some(file_name) = ctx.rel_path.rsplit('/').next() else {
            return Ok(());
        };
        for dependency in parse_manifest(file_name, ctx.text) {
            let Some(entry) = self.library_map.get(dependency.ecosystem, &dependency.name) else {
                continue;
            };

            let matched_text = if dependency.matched_text.is_empty() {
                dependency.name.clone()
            } else {
                dependency.matched_text
            };

            sink.push(Finding::new(FindingSpec {
                rule_id: LIBRARY_RULE_ID.to_owned(),
                path: ctx.rel_path.to_owned(),
                line: dependency.line,
                column: 1,
                matched_text,
                asset_type: entry.asset_type,
                algorithm: entry.label.clone(),
                family: entry.family.clone(),
                key_size_bits: None,
                quantum_vulnerable: entry.quantum_vulnerable,
                classically_broken: false,
                confidence: LIBRARY_CONFIDENCE,
                language: "manifest".to_owned(),
                method: Method::Manifest,
                context: Context::Unknown,
            })?);
        }
        Ok(())
    }
}

fn dependency(
    ecosystem: Ecosystem,
    name: &str,
    line: u32,
    matched_text: &str,
) -> Option<ManifestDependency> {
    let name = name.trim();
    if name.is_empty() {
        return None;
    }
    Some(ManifestDependency {
        ecosystem,
        name: name.to_owned(),
        line,
        matched_text: matched_text.trim().to_owned(),
    })
}

fn line_number(index: usize) -> u32 {
    u32::try_from(index.saturating_add(1)).unwrap_or(u32::MAX)
}

fn line_text(text: &str, line: u32) -> String {
    let Ok(index) = usize::try_from(line) else {
        return String::new();
    };
    text.lines()
        .nth(index.saturating_sub(1))
        .map_or_else(String::new, |line| line.trim().to_owned())
}

fn parse_requirements(text: &str) -> Vec<ManifestDependency> {
    let mut dependencies = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let Some(name) = parse_requirement_line(line) else {
            continue;
        };
        if let Some(dependency) = dependency(Ecosystem::PyPI, name, line_number(index), line) {
            dependencies.push(dependency);
        }
    }
    dependencies
}

/// Return the package name of a requirements line, or `None` when the line is
/// a comment, option, URL or otherwise not a plain requirement.
fn parse_requirement_line(line: &str) -> Option<&str> {
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with('-') {
        return None;
    }

    let name_end = trimmed
        .find(|character: char| {
            !(character.is_ascii_alphanumeric() || matches!(character, '_' | '.' | '-'))
        })
        .unwrap_or(trimmed.len());
    let name = trimmed.get(..name_end)?;
    if name.is_empty()
        || !name
            .as_bytes()
            .first()
            .is_some_and(|byte| byte.is_ascii_alphanumeric())
    {
        return None;
    }

    let mut rest = trimmed.get(name_end..).unwrap_or("").trim_start();
    if let Some(extras) = rest.strip_prefix('[') {
        let close = extras.find(']')?;
        rest = extras
            .get(close.saturating_add(1)..)
            .unwrap_or("")
            .trim_start();
    }

    if rest.is_empty()
        || rest.starts_with(';')
        || rest.starts_with('<')
        || rest.starts_with('>')
        || rest.starts_with('=')
        || rest.starts_with('~')
        || rest.starts_with('!')
    {
        Some(name)
    } else {
        None
    }
}

fn parse_package_json(text: &str) -> Vec<ManifestDependency> {
    let Ok(value) = serde_json::from_str::<Value>(text) else {
        return Vec::new();
    };
    let Some(object) = value.as_object() else {
        return Vec::new();
    };

    let mut dependencies = Vec::new();
    for section in ["dependencies", "devDependencies"] {
        let Some(map) = object.get(section).and_then(Value::as_object) else {
            continue;
        };
        for name in map.keys() {
            let line = find_quoted_line(text, name);
            if let Some(dependency) = dependency(Ecosystem::Npm, name, line, &line_text(text, line))
            {
                dependencies.push(dependency);
            }
        }
    }
    dedupe(dependencies)
}

fn find_quoted_line(text: &str, name: &str) -> u32 {
    let needle = format!("\"{name}\"");
    for (index, line) in text.lines().enumerate() {
        if line.contains(&needle) {
            return line_number(index);
        }
    }
    1
}

fn parse_go_mod(text: &str) -> Vec<ManifestDependency> {
    let mut dependencies = Vec::new();
    let mut in_require_block = false;

    for (index, line) in text.lines().enumerate() {
        let trimmed = line.trim();

        if in_require_block {
            if trimmed.starts_with(')') {
                in_require_block = false;
                continue;
            }
            let code = trimmed.split("//").next().unwrap_or("").trim();
            if let Some((name, _version)) = go_requirement(code)
                && let Some(dependency) = dependency(Ecosystem::Go, name, line_number(index), line)
            {
                dependencies.push(dependency);
            }
            continue;
        }

        let Some(rest) = trimmed.strip_prefix("require") else {
            continue;
        };
        if !rest.starts_with('(') && !rest.starts_with(char::is_whitespace) {
            continue;
        }

        let rest = rest.trim_start();
        if let Some(inside) = rest.strip_prefix('(') {
            let code = inside.split(')').next().unwrap_or("").trim();
            if let Some((name, _version)) = go_requirement(code)
                && let Some(dependency) = dependency(Ecosystem::Go, name, line_number(index), line)
            {
                dependencies.push(dependency);
            }
            if !inside.contains(')') {
                in_require_block = true;
            }
            continue;
        }

        let code = rest.split("//").next().unwrap_or("").trim();
        if let Some((name, _version)) = go_requirement(code)
            && let Some(dependency) = dependency(Ecosystem::Go, name, line_number(index), line)
        {
            dependencies.push(dependency);
        }
    }

    dependencies
}

fn go_requirement(code: &str) -> Option<(&str, &str)> {
    let mut parts = code.split_whitespace();
    let name = parts.next()?;
    let version = parts.next()?;
    if name.starts_with("//") || name.is_empty() || version.is_empty() {
        return None;
    }
    Some((name, version))
}

fn parse_pom_xml(text: &str) -> Vec<ManifestDependency> {
    let mut dependencies = Vec::new();
    let mut in_dependency = false;
    let mut start_line = 1_u32;
    let mut group_id: Option<String> = None;
    let mut artifact_id: Option<String> = None;

    for (index, line) in text.lines().enumerate() {
        let trimmed = line.trim();

        if !in_dependency {
            if !(trimmed.starts_with("<dependency>") || trimmed.starts_with("<dependency "))
                || !trimmed.contains('>')
            {
                continue;
            }
            in_dependency = true;
            start_line = line_number(index);
            group_id = None;
            artifact_id = None;
        }

        if group_id.is_none() {
            group_id = tag_value(trimmed, "groupId");
        }
        if artifact_id.is_none() {
            artifact_id = tag_value(trimmed, "artifactId");
        }

        if trimmed.contains("</dependency>") {
            if let (Some(group_id), Some(artifact_id)) = (group_id.take(), artifact_id.take()) {
                let name = format!("{group_id}:{artifact_id}");
                if let Some(dependency) = dependency(
                    Ecosystem::Maven,
                    &name,
                    start_line,
                    &line_text(text, start_line),
                ) {
                    dependencies.push(dependency);
                }
            }
            in_dependency = false;
        }
    }

    dependencies
}

fn tag_value(line: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = line.find(&open)?.saturating_add(open.len());
    let rest = line.get(start..)?;
    let end = rest.find(&close)?;
    Some(rest.get(..end)?.trim().to_owned())
}

fn parse_cargo_toml(text: &str) -> Vec<ManifestDependency> {
    let mut dependencies = Vec::new();
    let mut table = String::new();

    for (index, line) in text.lines().enumerate() {
        let trimmed = line.trim();

        if trimmed.starts_with("[[") {
            table.clear();
            continue;
        }
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            table = trimmed
                .get(1..trimmed.len().saturating_sub(1))
                .unwrap_or("")
                .trim()
                .to_ascii_lowercase();
            if let Some(name) = cargo_subtable_dependency(&table)
                && let Some(dependency) =
                    dependency(Ecosystem::Cargo, name, line_number(index), line)
            {
                dependencies.push(dependency);
            }
            continue;
        }

        if !cargo_is_dependency_list(&table) {
            continue;
        }
        let Some((key, _value)) = key_value(trimmed) else {
            continue;
        };
        if cargo_reserved_key(key) {
            continue;
        }
        if let Some(dependency) = dependency(Ecosystem::Cargo, key, line_number(index), line) {
            dependencies.push(dependency);
        }
    }

    dependencies
}

fn cargo_is_dependency_list(table: &str) -> bool {
    table
        .rsplit('.')
        .next()
        .is_some_and(is_dependency_table_segment)
}

fn cargo_subtable_dependency(table: &str) -> Option<&str> {
    let mut segments = table.rsplit('.');
    let last = segments.next()?;
    let previous = segments.next()?;
    if is_dependency_table_segment(previous) {
        let name = unquote(last);
        if name.is_empty() { None } else { Some(name) }
    } else {
        None
    }
}

fn is_dependency_table_segment(segment: &str) -> bool {
    matches!(
        segment,
        "dependencies" | "dev-dependencies" | "build-dependencies"
    )
}

fn cargo_reserved_key(key: &str) -> bool {
    matches!(
        key,
        "version"
            | "features"
            | "default-features"
            | "optional"
            | "path"
            | "git"
            | "branch"
            | "tag"
            | "rev"
            | "registry"
            | "package"
            | "workspace"
            | "public"
    )
}

fn parse_cargo_lock(text: &str) -> Vec<ManifestDependency> {
    let mut dependencies = Vec::new();
    let mut in_package = false;

    for (index, line) in text.lines().enumerate() {
        let trimmed = line.trim();

        if trimmed.starts_with("[[") {
            in_package = true;
            continue;
        }
        if !in_package {
            continue;
        }
        let Some((key, value)) = key_value(trimmed) else {
            continue;
        };
        if key != "name" {
            continue;
        }
        let name = unquote(value);
        if let Some(dependency) = dependency(Ecosystem::Cargo, name, line_number(index), line) {
            dependencies.push(dependency);
        }
    }

    dependencies
}

fn key_value(line: &str) -> Option<(&str, &str)> {
    let (key, value) = line.split_once('=')?;
    let key = unquote(key.trim());
    let value = value.trim();
    if key.is_empty() {
        None
    } else {
        Some((key, value))
    }
}

fn unquote(value: &str) -> &str {
    let trimmed = value.trim();
    for quote in ['"', '\''] {
        if let Some(inner) = trimmed.strip_prefix(quote)
            && let Some(inner) = inner.strip_suffix(quote)
        {
            return inner;
        }
    }
    trimmed
}

fn dedupe(mut dependencies: Vec<ManifestDependency>) -> Vec<ManifestDependency> {
    let mut seen = std::collections::HashSet::new();
    dependencies.retain(|dependency| {
        seen.insert((
            dependency.ecosystem,
            dependency.name.clone(),
            dependency.line,
        ))
    });
    dependencies
}

#[cfg(test)]
mod tests {
    use super::{parse_manifest, parse_requirement_line};
    use crate::rules::Ecosystem;

    #[test]
    fn manifest_requirements_parser_handles_versions_and_bare_names() {
        let text = "# comment\ncryptography==42.0.0\nrsa>=4.9\nclick\n-r other.txt\n";
        let parsed = parse_manifest("requirements.txt", text);

        assert_eq!(parsed.len(), 3);
        assert_eq!(parsed[0].name, "cryptography");
        assert_eq!(parsed[0].line, 2);
        assert_eq!(parsed[1].name, "rsa");
        assert_eq!(parsed[1].line, 3);
        assert_eq!(parsed[2].name, "click");
        assert_eq!(parsed[2].ecosystem, Ecosystem::PyPI);
    }

    #[test]
    fn manifest_requirements_parser_rejects_urls_and_options() {
        assert!(parse_requirement_line("https://example.com/pkg.whl").is_none());
        assert!(parse_requirement_line("-e .").is_none());
        assert!(parse_requirement_line("pkg @ https://example.com/pkg.whl").is_none());
        assert_eq!(parse_requirement_line("pkg[extra]==1.0"), Some("pkg"));
    }
}
