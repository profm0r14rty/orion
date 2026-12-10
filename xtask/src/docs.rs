//! README statistics and documentation checks.
//!
//! `cargo xtask readme-stats` rewrites the generated block in `README.md` from
//! the embedded rule set, the language enum, the embedded library map, the
//! output-format enum and the measured performance report.
//!
//! `cargo xtask docs-check` regenerates that block in memory and compares it
//! with the committed README, then checks relative links, Bash examples,
//! licences, forbidden marketing phrases and install URLs. Both commands share
//! the same renderer, so the README cannot drift from the code.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Result, bail};
use clap::{CommandFactory as _, ValueEnum as _};
use orion_scan::cli::{Cli, Format};
use orion_scan_core::{Language, LibraryMap, RuleSet};
use serde::Deserialize;

/// Start marker of the generated statistics block in `README.md`.
pub(crate) const STATS_BEGIN: &str = "<!-- stats:begin -->";
/// End marker of the generated statistics block in `README.md`.
pub(crate) const STATS_END: &str = "<!-- stats:end -->";
/// Start marker of the generated badge block in `README.md`.
pub(crate) const BADGES_BEGIN: &str = "<!-- badges:begin -->";
/// End marker of the generated badge block in `README.md`.
pub(crate) const BADGES_END: &str = "<!-- badges:end -->";

/// Workflow page the CI badge links to.
const CI_WORKFLOW_URL: &str = "https://github.com/profm0r14rty/orion/actions/workflows/ci.yml";
/// crates.io page the package badge links to.
const CRATES_URL: &str = "https://crates.io/crates/orion-scan";
/// Palette: ink, flame and taupe.
const INK: &str = "403D39";
const FLAME: &str = "EB5E28";
const TAUPE: &str = "CCC5B9";
/// Start marker of the install block in `README.md`.
pub(crate) const INSTALL_BEGIN: &str = "<!-- install:begin -->";
/// End marker of the install block in `README.md`.
pub(crate) const INSTALL_END: &str = "<!-- install:end -->";

/// Smallest README GIF worth shipping: anything smaller means a broken
/// recording, such as a shell that could not find `orion`.
const MIN_GIF_BYTES: u64 = 100 * 1024;
/// Smallest useful README GIF: a recording with fewer frames does not show
/// the interaction.
const MIN_GIF_FRAMES: usize = 60;
/// Smallest README screenshot worth shipping.
const MIN_PNG_BYTES: u64 = 20 * 1024;

/// Marketing phrases the project blueprint forbids in public documentation.
const BANNED_PHRASES: &[&str] = &[
    "Private Limited",
    "Pvt Ltd",
    "SOC 2",
    "ISO 27001",
    "auto-fix",
    "fully automated",
];

/// The result of a documentation check: every violation, not just the first.
#[derive(Debug, Default)]
pub(crate) struct CheckReport {
    /// One human-readable message per failed check.
    pub(crate) violations: Vec<String>,
}

/// Render the statistics block body from the compiled code and the benchmark
/// report. The returned text ends with a newline and contains no markers.
///
/// # Errors
///
/// Returns an error when the embedded rule set or library map cannot be loaded,
/// or when `docs/PERFORMANCE.json` exists but is not a readable performance
/// report.
pub(crate) fn render_stats(root: &Path) -> Result<String> {
    let rules = RuleSet::embedded().map_err(|error| anyhow::anyhow!("{error}"))?;
    let families: BTreeSet<&str> = rules
        .rules()
        .iter()
        .map(|rule| rule.family.as_str())
        .collect();
    let family_count = families.len();
    let family_list = families.into_iter().collect::<Vec<_>>().join(", ");

    let languages = all_languages();
    let language_list = languages
        .iter()
        .map(|language| language.as_str())
        .collect::<Vec<_>>()
        .join(", ");

    let libraries = LibraryMap::embedded().map_err(|error| anyhow::anyhow!("{error}"))?;
    let ecosystems = libraries.ecosystems();
    let ecosystem_list = ecosystems
        .iter()
        .map(|ecosystem| ecosystem.as_str())
        .collect::<Vec<_>>()
        .join(", ");

    let formats = Format::value_variants()
        .iter()
        .filter_map(|format| format.to_possible_value())
        .map(|value| value.get_name().to_owned())
        .collect::<Vec<_>>();
    let format_list = formats.join(", ");

    let speed = headline_speed(root)?;

    let mut stats = String::new();
    let _ = writeln!(
        stats,
        "- rules: {} across {family_count} families — {family_list}",
        rules.len()
    );
    let _ = writeln!(stats, "- languages: {} — {language_list}", languages.len());
    let _ = writeln!(
        stats,
        "- manifest ecosystems: {} — {ecosystem_list}",
        ecosystems.len()
    );
    let _ = writeln!(stats, "- output formats: {} — {format_list}", formats.len());
    let _ = writeln!(stats, "- speed: {speed}");
    Ok(stats)
}

/// Replace the body between the statistics markers in `readme`.
///
/// # Errors
///
/// Returns an error when either marker is missing or appears more than once.
pub(crate) fn replace_stats(readme: &str, stats: &str) -> Result<String> {
    replace_block(readme, STATS_BEGIN, STATS_END, stats)
}

/// One rendered badge: the link, the image URL and the alt text.
struct Badge {
    href: String,
    src: String,
    alt: String,
}

/// The `[badges]` table of `docs/readme-config.toml`. Unknown keys are
/// rejected so a typo cannot silently change nothing.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct BadgesConfig {
    #[serde(default)]
    ci_branch: Option<String>,
    #[serde(default)]
    crates_published: bool,
    #[serde(default)]
    sih_label: Option<String>,
    #[serde(default)]
    sih_message: Option<String>,
}

#[derive(Debug, Deserialize)]
struct CommitGraphSource {
    #[serde(default = "default_source_ref")]
    source_ref: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct BadgeConfigFile {
    #[serde(default)]
    commit_graph: Option<CommitGraphSource>,
    #[serde(default)]
    badges: Option<BadgesConfig>,
}

fn default_source_ref() -> String {
    "main".to_owned()
}

/// Badge settings with the CI branch default resolved.
struct BadgeSettings {
    ci_branch: String,
    crates_published: bool,
    sih_label: Option<String>,
    sih_message: Option<String>,
}

/// Read the `[badges]` configuration, defaulting the CI branch to the
/// `[commit_graph] source_ref` value.
fn load_badge_settings(root: &Path) -> Result<BadgeSettings> {
    let path = root.join("docs/readme-config.toml");
    let parsed: BadgeConfigFile = match fs::read_to_string(&path) {
        Ok(text) => toml::from_str(&text)
            .map_err(|error| anyhow::anyhow!("{} is not valid TOML: {error}", path.display()))?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => BadgeConfigFile {
            commit_graph: None,
            badges: None,
        },
        Err(error) => bail!("cannot read {}: {error}", path.display()),
    };

    let source_ref = parsed
        .commit_graph
        .map_or_else(default_source_ref, |graph| graph.source_ref);
    let badges = parsed.badges.unwrap_or_default();
    let ci_branch = match badges.ci_branch {
        Some(branch) if branch.trim().is_empty() => {
            bail!("badges.ci_branch must not be empty");
        }
        Some(branch) => branch,
        None => source_ref,
    };
    if ci_branch.trim().is_empty() {
        bail!("badges.ci_branch (or commit_graph.source_ref) must not be empty");
    }

    let (sih_label, sih_message) = match (badges.sih_label, badges.sih_message) {
        (None, None) => (None, None),
        (Some(label), Some(message)) if !label.trim().is_empty() && !message.trim().is_empty() => {
            (Some(label), Some(message))
        }
        _ => bail!("badges.sih_label and badges.sih_message must both be set and non-empty"),
    };

    Ok(BadgeSettings {
        ci_branch,
        crates_published: badges.crates_published,
        sih_label,
        sih_message,
    })
}

/// Percent-encode every byte outside the RFC 3986 unreserved set.
fn percent_encode(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            encoded.push(char::from(byte));
        } else {
            let _ = write!(encoded, "%{byte:02X}");
        }
    }
    encoded
}

/// Escape a value for an HTML attribute.
fn escape_attr(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Build a static shields.io badge URL in the query form, which avoids the
/// dash and underscore doubling rules of the path form.
fn static_badge_url(label: &str, message: &str, color: &str, extra: &[(&str, &str)]) -> String {
    let mut url = format!(
        "https://img.shields.io/static/v1?label={}&message={}&color={}",
        percent_encode(label),
        percent_encode(message),
        percent_encode(color)
    );
    let _ = write!(url, "&labelColor={INK}&style=flat-square");
    for (key, value) in extra {
        let _ = write!(url, "&{key}={}", percent_encode(value));
    }
    url
}

fn static_badge(label: &str, message: &str, color: &str, href: &str) -> Badge {
    Badge {
        href: href.to_owned(),
        src: static_badge_url(label, message, color, &[]),
        alt: format!("{label}: {message}"),
    }
}

/// Render the badge block body from the configuration and the compiled code.
///
/// Two centred rows: status badges first, measured facts second. The returned
/// text ends with a newline and contains no markers.
///
/// # Errors
///
/// Returns an error when the configuration is malformed, the embedded rule set
/// cannot be loaded, or the benchmark report exists but is not readable.
pub(crate) fn render_badges(root: &Path) -> Result<String> {
    let settings = load_badge_settings(root)?;
    let rule_count = RuleSet::embedded()
        .map_err(|error| anyhow::anyhow!("{error}"))?
        .len();
    let language_count = all_languages().len();

    let ci_src = format!(
        "https://img.shields.io/github/actions/workflow/status/profm0r14rty/orion/ci.yml?branch={}&label=CI&labelColor={INK}&style=flat-square",
        percent_encode(&settings.ci_branch)
    );
    let mut status = vec![Badge {
        href: CI_WORKFLOW_URL.to_owned(),
        src: ci_src,
        alt: format!("CI: {}", settings.ci_branch),
    }];
    if settings.crates_published {
        status.push(Badge {
            href: CRATES_URL.to_owned(),
            src: format!(
                "https://img.shields.io/crates/v/orion-scan?color={FLAME}&label=crates.io&labelColor={INK}&style=flat-square"
            ),
            alt: "crates.io: published".to_owned(),
        });
    }
    status.push(static_badge(
        "license",
        "MIT OR Apache-2.0",
        TAUPE,
        "LICENSE-MIT",
    ));
    status.push(Badge {
        href: "https://www.rust-lang.org/".to_owned(),
        src: static_badge_url(
            "Rust",
            "edition 2024",
            TAUPE,
            &[("logo", "rust"), ("logoColor", "FFFCF2")],
        ),
        alt: "Rust: edition 2024".to_owned(),
    });

    let mut facts = vec![
        static_badge("rules", &rule_count.to_string(), TAUPE, "docs/RULES.md"),
        static_badge(
            "languages",
            &language_count.to_string(),
            TAUPE,
            "#what-orion-finds",
        ),
    ];
    if let Some(speedup) = best_legacy_speedup(root)? {
        facts.push(static_badge(
            "speed",
            &format!("{:.0}x vs ECDAT", speedup.factor),
            TAUPE,
            "docs/PERFORMANCE.md",
        ));
    }
    facts.push(static_badge(
        "offline",
        "no telemetry",
        TAUPE,
        "#privacy-and-trust",
    ));
    if let (Some(label), Some(message)) = (&settings.sih_label, &settings.sih_message) {
        facts.push(static_badge(label, message, FLAME, "#credits-and-license"));
    }

    let mut badges = String::new();
    render_badge_row(&mut badges, &status);
    render_badge_row(&mut badges, &facts);
    Ok(badges)
}

fn render_badge_row(out: &mut String, badges: &[Badge]) {
    out.push_str("<p align=\"center\">\n");
    for badge in badges {
        let _ = writeln!(
            out,
            "  <a href=\"{}\"><img src=\"{}\" alt=\"{}\"></a>",
            escape_attr(&badge.href),
            badge.src,
            escape_attr(&badge.alt)
        );
    }
    out.push_str("</p>\n");
}

/// Replace the body between the badge markers in `readme`.
///
/// # Errors
///
/// Returns an error when either marker is missing or appears more than once.
pub(crate) fn replace_badges(readme: &str, badges: &str) -> Result<String> {
    replace_block(readme, BADGES_BEGIN, BADGES_END, badges)
}

/// Check every machine-checkable documentation claim under `root`.
///
/// The function collects all failures into [`CheckReport::violations`]; it only
/// returns an error when the check itself cannot run.
///
/// # Errors
///
/// Returns an error when shared inputs (the embedded rule set or library map)
/// cannot be loaded.
pub(crate) fn check(root: &Path) -> Result<CheckReport> {
    let mut report = CheckReport::default();
    let readme_path = root.join("README.md");
    let documents = read_markdown_documents(root, &mut report.violations);
    let readme = documents
        .iter()
        .find(|(path, _)| path == &readme_path)
        .map_or("", |(_, text)| text.as_str());

    check_stats(root, readme, &mut report.violations);
    check_badges(root, readme, &mut report.violations);

    for (path, text) in &documents {
        let label = relative_label(root, path);
        check_links(root, path, &label, text, &mut report.violations);
        check_banned_phrases(&label, text, &mut report.violations);
    }
    check_env_vars(root, &documents, &mut report.violations);

    let help = HelpIndex::from_cli();
    check_commands(readme, &help, &mut report.violations);
    check_keymap(root, readme, &mut report.violations);

    let package = match read_package_section(root) {
        Ok(package) => Some(package),
        Err(error) => {
            report.violations.push(format!("Cargo.toml: {error:#}"));
            None
        }
    };
    check_licence(root, package.as_ref(), &mut report.violations);
    check_install(readme, package.as_ref(), &mut report.violations);
    check_media(root, readme, &mut report.violations);

    Ok(report)
}

/// Check that every `ORION_*` environment variable named in the documentation
/// is also read somewhere in the Rust source.
///
/// History documents such as `docs/CHANGELOG.md` may name variables that have
/// since been removed, so they are skipped.
fn check_env_vars(root: &Path, documents: &[(PathBuf, String)], violations: &mut Vec<String>) {
    let mut occurrences: BTreeMap<String, Vec<(String, usize)>> = BTreeMap::new();
    for (path, text) in documents {
        if is_history_document(path) {
            continue;
        }
        let label = relative_label(root, path);
        for (token, line) in env_tokens(text) {
            occurrences
                .entry(token)
                .or_default()
                .push((label.clone(), line));
        }
    }

    if occurrences.is_empty() {
        return;
    }

    let sources = rust_sources(root, violations);
    for (token, locations) in occurrences {
        if sources.iter().any(|source| source.contains(&token)) {
            continue;
        }
        for (label, line) in locations {
            violations.push(format!(
                "{label}:{line}: documents environment variable `{token}`, which no Rust source reads"
            ));
        }
    }
}

/// Extract every `ORION_[A-Z0-9_]+` token and the line that names it.
fn env_tokens(text: &str) -> Vec<(String, usize)> {
    const PREFIX: &[u8] = b"ORION_";
    let bytes = text.as_bytes();
    let mut tokens = Vec::new();
    let mut index = 0;
    let mut line = 1;
    while index < bytes.len() {
        if bytes[index] == b'\n' {
            line += 1;
            index += 1;
            continue;
        }
        if bytes[index..].starts_with(PREFIX) {
            let start = index;
            let mut end = start + PREFIX.len();
            while end < bytes.len()
                && (bytes[end].is_ascii_uppercase()
                    || bytes[end].is_ascii_digit()
                    || bytes[end] == b'_')
            {
                end += 1;
            }
            if end > start + PREFIX.len() {
                tokens.push((
                    String::from_utf8_lossy(&bytes[start..end]).into_owned(),
                    line,
                ));
            }
            index = end;
        } else {
            index += 1;
        }
    }
    tokens
}

/// A history document may name environment variables that no longer exist.
fn is_history_document(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| {
            let name = name.to_ascii_lowercase();
            name.starts_with("changelog")
                || name.starts_with("history")
                || name.starts_with("changes")
        })
}

/// Read every Rust source under `crates/` and `xtask/`, excluding this file.
fn rust_sources(root: &Path, violations: &mut Vec<String>) -> Vec<String> {
    let excluded = root.join("xtask/src/docs.rs");
    let mut sources = Vec::new();
    let mut stack = vec![root.join("crates"), root.join("xtask")];
    while let Some(directory) = stack.pop() {
        let entries = match fs::read_dir(&directory) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => {
                violations.push(format!(
                    "{}: cannot read directory: {error}",
                    relative_label(root, &directory)
                ));
                continue;
            }
        };
        for entry in entries {
            let entry = match entry {
                Ok(entry) => entry,
                Err(error) => {
                    violations.push(format!(
                        "{}: cannot read directory entry: {error}",
                        relative_label(root, &directory)
                    ));
                    continue;
                }
            };
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|extension| extension == "rs")
                && path != excluded
            {
                match fs::read_to_string(&path) {
                    Ok(text) => sources.push(text),
                    Err(error) => violations.push(format!(
                        "{}: cannot read: {error}",
                        relative_label(root, &path)
                    )),
                }
            }
        }
    }
    sources
}

/// Every accepted language, taken from the `Language` enum.
fn all_languages() -> Vec<Language> {
    Language::NAMES
        .split(", ")
        .filter_map(Language::parse)
        .collect()
}

/// One measured legacy speedup from the benchmark report.
struct LegacySpeedup {
    factor: f64,
    corpus: String,
    files: Option<u64>,
}

/// A one-line headline from the measured benchmark report.
///
/// The report only exists after `cargo xtask bench`. Choose the largest
/// measured legacy speedup, which is the headline corpus result.
fn headline_speed(root: &Path) -> Result<String> {
    Ok(match best_legacy_speedup(root)? {
        Some(LegacySpeedup {
            factor,
            corpus,
            files: Some(files),
        }) => format!(
            "{factor:.1}× faster than the Python ECDAT on the {corpus} corpus ({files} files)"
        ),
        Some(LegacySpeedup {
            factor,
            corpus,
            files: None,
        }) => format!("{factor:.1}× faster than the Python ECDAT on the {corpus} corpus"),
        None => "not yet measured".to_owned(),
    })
}

/// Choose the largest `speedup_legacy_over_orion` in the benchmark report.
///
/// Returns `None` when the report is missing or lists no measured speedup.
fn best_legacy_speedup(root: &Path) -> Result<Option<LegacySpeedup>> {
    let path = root.join("docs/PERFORMANCE.json");
    if !path.is_file() {
        return Ok(None);
    }

    let text = fs::read_to_string(&path)
        .map_err(|error| anyhow::anyhow!("cannot read {}: {error}", path.display()))?;
    let report: serde_json::Value = serde_json::from_str(&text)
        .map_err(|error| anyhow::anyhow!("{} is not valid JSON: {error}", path.display()))?;

    let mut best: Option<LegacySpeedup> = None;
    for repository in report
        .get("repos")
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
    {
        let Some(factor) = repository
            .get("speedup_legacy_over_orion")
            .and_then(serde_json::Value::as_f64)
        else {
            continue;
        };
        if best
            .as_ref()
            .is_some_and(|current| factor <= current.factor)
        {
            continue;
        }
        best = Some(LegacySpeedup {
            factor,
            corpus: repository
                .get("name")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("benchmark")
                .to_owned(),
            files: repository
                .get("files_scanned")
                .and_then(serde_json::Value::as_u64),
        });
    }

    Ok(best)
}

fn replace_block(text: &str, begin: &str, end: &str, body: &str) -> Result<String> {
    let (body_start, body_end) = block_range(text, begin, end)?;
    let mut replaced = String::with_capacity(text.len() + body.len());
    replaced.push_str(&text[..body_start]);
    replaced.push_str(body);
    replaced.push_str(&text[body_end..]);
    Ok(replaced)
}

fn block_body<'a>(text: &'a str, begin: &str, end: &str) -> Result<&'a str> {
    let (body_start, body_end) = block_range(text, begin, end)?;
    Ok(&text[body_start..body_end])
}

/// Return the byte range of a marked block's body, excluding the markers and
/// the newline that follows the opening marker.
fn block_range(text: &str, begin: &str, end: &str) -> Result<(usize, usize)> {
    let begin_position = text
        .find(begin)
        .ok_or_else(|| anyhow::anyhow!("missing marker `{begin}`"))?;
    let after_begin = begin_position + begin.len();
    if text[after_begin..].contains(begin) {
        bail!("marker `{begin}` appears more than once");
    }

    let mut body_start = after_begin;
    if text[body_start..].starts_with("\r\n") {
        body_start += 2;
    } else if text[body_start..].starts_with('\n') {
        body_start += 1;
    }

    let relative_end = text[body_start..]
        .find(end)
        .ok_or_else(|| anyhow::anyhow!("missing marker `{end}`"))?;
    let body_end = body_start + relative_end;
    if text[body_end + end.len()..].contains(end) {
        bail!("marker `{end}` appears more than once");
    }
    Ok((body_start, body_end))
}

fn check_stats(root: &Path, readme: &str, violations: &mut Vec<String>) {
    let expected = match render_stats(root) {
        Ok(stats) => stats,
        Err(error) => {
            violations.push(format!(
                "README.md: cannot compute the stats block: {error:#}"
            ));
            return;
        }
    };

    match block_body(readme, STATS_BEGIN, STATS_END) {
        Ok(actual) if actual == expected => {}
        Ok(_) => violations
            .push("README.md: the stats block is stale; run `cargo xtask readme-stats`".to_owned()),
        Err(error) => violations.push(format!("README.md: stats block: {error}")),
    }
}

fn check_badges(root: &Path, readme: &str, violations: &mut Vec<String>) {
    let expected = match render_badges(root) {
        Ok(badges) => badges,
        Err(error) => {
            violations.push(format!(
                "README.md: cannot compute the badges block: {error:#}"
            ));
            return;
        }
    };

    match block_body(readme, BADGES_BEGIN, BADGES_END) {
        Ok(actual) if actual == expected => {}
        Ok(_) => violations
            .push("README.md: badges are stale; run `cargo xtask readme-badges`".to_owned()),
        Err(error) => violations.push(format!("README.md: badges block: {error}")),
    }
}

fn read_markdown_documents(root: &Path, violations: &mut Vec<String>) -> Vec<(PathBuf, String)> {
    let mut paths = vec![root.join("README.md")];
    let docs_dir = root.join("docs");
    match fs::read_dir(&docs_dir) {
        Ok(entries) => {
            for entry in entries {
                match entry {
                    Ok(entry) => {
                        let path = entry.path();
                        if path.is_file() && path.extension().is_some_and(|ext| ext == "md") {
                            paths.push(path);
                        }
                    }
                    Err(error) => {
                        violations.push(format!("docs: cannot read directory entry: {error}"));
                    }
                }
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => violations.push(format!("docs: cannot read directory: {error}")),
    }
    paths.sort();

    let mut documents = Vec::new();
    for path in paths {
        match fs::read_to_string(&path) {
            Ok(text) => documents.push((path, text)),
            Err(error) => violations.push(format!(
                "{}: cannot read: {error}",
                relative_label(root, &path)
            )),
        }
    }
    documents
}

fn check_links(root: &Path, path: &Path, label: &str, text: &str, violations: &mut Vec<String>) {
    let base = path.parent().unwrap_or(root);
    let targets: BTreeSet<String> = link_targets(text).into_iter().collect();
    for target in targets {
        if is_external(&target) {
            continue;
        }
        let without_fragment = target.split('#').next().unwrap_or("");
        let without_query = without_fragment.split('?').next().unwrap_or("");
        let decoded = percent_decode(without_query);
        if decoded.is_empty() || decoded.starts_with('/') || decoded.starts_with('\\') {
            continue;
        }
        if !base.join(&decoded).exists() {
            violations.push(format!(
                "{label}: relative link or image target does not exist: {target}"
            ));
        }
    }
}

/// Check that the media tapes are wired to the shared setup and that every
/// README GIF or screenshot is a real, reasonably sized recording.
fn check_media(root: &Path, readme: &str, violations: &mut Vec<String>) {
    check_tape_sources(root, violations);

    let mut references = BTreeSet::new();
    for target in link_targets(readme) {
        if is_external(&target) {
            continue;
        }
        let without_fragment = target.split('#').next().unwrap_or("");
        let without_query = without_fragment.split('?').next().unwrap_or("");
        let decoded = percent_decode(without_query);
        if decoded.is_empty() || decoded.starts_with('/') || decoded.starts_with('\\') {
            continue;
        }
        let lower = decoded.to_ascii_lowercase();
        if lower.ends_with(".gif") || lower.ends_with(".png") {
            references.insert(decoded);
        }
    }

    for reference in references {
        let path = root.join(&reference);
        if reference.to_ascii_lowercase().ends_with(".gif") {
            check_gif(&path, &reference, violations);
        } else {
            check_png(&path, &reference, violations);
        }
    }
}

/// Every tape except the shared `common.tape` sources it, and `common.tape`
/// puts the freshly built binary on `PATH`.
fn check_tape_sources(root: &Path, violations: &mut Vec<String>) {
    let directory = root.join("docs/media");
    let entries = match fs::read_dir(&directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return,
        Err(error) => {
            violations.push(format!(
                "{}: cannot read directory: {error}",
                relative_label(root, &directory)
            ));
            return;
        }
    };

    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => {
                violations.push(format!(
                    "{}: cannot read a directory entry: {error}",
                    relative_label(root, &directory)
                ));
                continue;
            }
        };
        let path = entry.path();
        if !path.is_file() || path.extension().is_none_or(|extension| extension != "tape") {
            continue;
        }
        let label = relative_label(root, &path);
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) => {
                violations.push(format!("{label}: cannot read the tape: {error}"));
                continue;
            }
        };

        if path.file_name().is_some_and(|name| name == "common.tape") {
            if !text.contains("export PATH=") {
                violations.push(format!(
                    "{label}: must contain `export PATH=` so the built `orion` binary is on the shell PATH"
                ));
            }
        } else if !text.contains("Source docs/media/common.tape") {
            violations.push(format!(
                "{label}: must include `Source docs/media/common.tape`"
            ));
        }
    }
}

fn check_gif(path: &Path, label: &str, violations: &mut Vec<String>) {
    let metadata = match fs::metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            violations.push(format!(
                "{label}: GIF is missing; record it with `bash scripts/record-media.sh`"
            ));
            return;
        }
        Err(error) => {
            violations.push(format!("{label}: cannot read the GIF metadata: {error}"));
            return;
        }
    };
    if !metadata.is_file() {
        violations.push(format!("{label}: GIF is not a regular file"));
        return;
    }
    if metadata.len() < MIN_GIF_BYTES {
        violations.push(format!(
            "{label}: GIF is {} bytes; expected at least {MIN_GIF_BYTES}; re-record it with `bash scripts/record-media.sh`",
            metadata.len()
        ));
    }

    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) => {
            violations.push(format!("{label}: cannot read the GIF: {error}"));
            return;
        }
    };
    let frames = gif_frame_count(&bytes);
    if frames < MIN_GIF_FRAMES {
        violations.push(format!(
            "{label}: GIF has {frames} frames; expected at least {MIN_GIF_FRAMES}; re-record it with `bash scripts/record-media.sh`"
        ));
    }
}

/// A GIF frame is introduced by a Graphic Control Extension:
/// `0x21 0xF9 0x04`.
fn gif_frame_count(bytes: &[u8]) -> usize {
    bytes
        .windows(3)
        .filter(|window| *window == [0x21, 0xF9, 0x04])
        .count()
}

fn check_png(path: &Path, label: &str, violations: &mut Vec<String>) {
    let metadata = match fs::metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            violations.push(format!(
                "{label}: PNG screenshot is missing; record it with `bash scripts/record-media.sh`"
            ));
            return;
        }
        Err(error) => {
            violations.push(format!("{label}: cannot read the PNG metadata: {error}"));
            return;
        }
    };
    if !metadata.is_file() {
        violations.push(format!("{label}: PNG screenshot is not a regular file"));
        return;
    }
    if metadata.len() < MIN_PNG_BYTES {
        violations.push(format!(
            "{label}: PNG screenshot is {} bytes; expected at least {MIN_PNG_BYTES}; re-record it with `bash scripts/record-media.sh`",
            metadata.len()
        ));
    }
}

fn link_targets(text: &str) -> Vec<String> {
    let mut targets = markdown_targets(text);
    targets.extend(html_targets(text));
    targets
}

fn markdown_targets(text: &str) -> Vec<String> {
    let mut targets = Vec::new();
    let mut search = 0;
    while let Some(relative) = text[search..].find("](") {
        let open = search + relative + 2;
        let Some(close_relative) = text[open..].find(')') else {
            break;
        };
        let raw = &text[open..open + close_relative];
        if let Some(target) = markdown_target(raw) {
            targets.push(target);
        }
        search = open + close_relative + 1;
    }
    targets
}

fn markdown_target(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix('<') {
        return rest
            .split_once('>')
            .map(|(target, _)| target.trim().to_owned());
    }
    trimmed
        .split_whitespace()
        .next()
        .filter(|target| !target.is_empty())
        .map(str::to_owned)
}

fn html_targets(text: &str) -> Vec<String> {
    let mut targets = Vec::new();
    for attribute in ["src", "href", "srcset"] {
        let needle = format!("{attribute}=");
        let mut search = 0;
        while let Some(relative) = text[search..].find(&needle) {
            let position = search + relative;
            if text[..position]
                .chars()
                .next_back()
                .is_some_and(|character| character.is_ascii_alphanumeric() || character == '-')
            {
                search = position + needle.len();
                continue;
            }
            let mut value_start = position + needle.len();
            let Some(&quote) = text.as_bytes().get(value_start) else {
                break;
            };
            let value = if quote == b'"' || quote == b'\'' {
                let quote = char::from(quote);
                let rest = &text[value_start + 1..];
                let Some(end) = rest.find(quote) else {
                    break;
                };
                value_start += end + 2;
                &rest[..end]
            } else {
                let rest = &text[value_start..];
                let end = rest
                    .find(|character: char| character.is_whitespace() || character == '>')
                    .unwrap_or(rest.len());
                value_start += end;
                &rest[..end]
            };
            if attribute == "srcset" {
                for candidate in value.split(',') {
                    if let Some(target) = candidate.split_whitespace().next() {
                        targets.push(target.to_owned());
                    }
                }
            } else {
                targets.push(value.to_owned());
            }
            search = value_start.max(position + needle.len());
        }
    }
    targets
}

fn is_external(target: &str) -> bool {
    let target = target.trim();
    if target.is_empty() || target.starts_with('#') || target.starts_with("//") {
        return true;
    }
    if let Some((scheme, _)) = target.split_once(':')
        && !scheme.is_empty()
        && scheme.chars().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '+' | '-' | '.')
        })
    {
        return true;
    }
    false
}

fn percent_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%'
            && index + 2 < bytes.len()
            && let (Some(high), Some(low)) =
                (hex_value(bytes[index + 1]), hex_value(bytes[index + 2]))
        {
            decoded.push(high * 16 + low);
            index += 3;
        } else {
            decoded.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn check_banned_phrases(label: &str, text: &str, violations: &mut Vec<String>) {
    let lower = text.to_ascii_lowercase();
    for phrase in BANNED_PHRASES {
        if lower.contains(&phrase.to_ascii_lowercase()) {
            violations.push(format!("{label}: banned phrase appears: '{phrase}'"));
        }
    }
}

#[derive(Debug, Default)]
struct PackageSection {
    license: Option<String>,
    repository: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
struct CargoManifest {
    workspace: Option<WorkspaceSection>,
    package: Option<PackageSectionToml>,
}

#[derive(Debug, Default, Deserialize)]
struct WorkspaceSection {
    package: Option<PackageSectionToml>,
}

#[derive(Debug, Default, Deserialize)]
struct PackageSectionToml {
    license: Option<String>,
    repository: Option<String>,
}

fn read_package_section(root: &Path) -> Result<PackageSection> {
    let path = root.join("Cargo.toml");
    let text = fs::read_to_string(&path)
        .map_err(|error| anyhow::anyhow!("cannot read {}: {error}", path.display()))?;
    let manifest: CargoManifest = toml::from_str(&text)
        .map_err(|error| anyhow::anyhow!("{} is not valid TOML: {error}", path.display()))?;
    let section = manifest
        .workspace
        .and_then(|workspace| workspace.package)
        .or(manifest.package)
        .unwrap_or_default();
    Ok(PackageSection {
        license: section.license,
        repository: section.repository,
    })
}

fn check_licence(root: &Path, package: Option<&PackageSection>, violations: &mut Vec<String>) {
    for name in ["LICENSE-MIT", "LICENSE-APACHE"] {
        if !root.join(name).is_file() {
            violations.push(format!("{name}: file is missing"));
        }
    }

    let Some(package) = package else {
        return;
    };
    match package.license.as_deref() {
        Some(license) if normalise_license(license) == "MIT OR Apache-2.0" => {}
        Some(license) => violations.push(format!(
            "Cargo.toml: license is `{license}`, expected `MIT OR Apache-2.0`"
        )),
        None => {
            violations
                .push("Cargo.toml: no license field; expected `MIT OR Apache-2.0`".to_owned());
        }
    }
}

fn normalise_license(license: &str) -> String {
    license.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn check_install(readme: &str, package: Option<&PackageSection>, violations: &mut Vec<String>) {
    let block = match block_body(readme, INSTALL_BEGIN, INSTALL_END) {
        Ok(block) => block,
        Err(error) => {
            violations.push(format!("README.md: install block: {error}"));
            return;
        }
    };

    let urls = github_urls(block);
    if urls.is_empty() {
        return;
    }
    let Some(package) = package else {
        return;
    };
    let Some(expected) = package
        .repository
        .as_deref()
        .and_then(canonical_github_repository)
    else {
        for url in urls {
            violations.push(format!(
                "README.md install block: {url} does not match Cargo.toml, which has no GitHub repository"
            ));
        }
        return;
    };

    for url in urls {
        match canonical_github_repository(&url) {
            Some(actual) if actual == expected => {}
            Some(actual) => violations.push(format!(
                "README.md install block: {url} points at {actual}, expected {expected}"
            )),
            None => violations.push(format!(
                "README.md install block: cannot parse the GitHub repository in {url}"
            )),
        }
    }
}

fn github_urls(text: &str) -> Vec<String> {
    let mut urls = Vec::new();
    let mut search = 0;
    while let Some(relative) = text[search..].find("github.com/") {
        let position = search + relative;
        let start = text[..position]
            .rfind(|character: char| {
                character.is_whitespace()
                    || matches!(character, '"' | '\'' | '<' | '>' | '(' | ')' | '`')
            })
            .map_or(0, |found| found + 1);
        let end = text[position..]
            .find(|character: char| {
                character.is_whitespace()
                    || matches!(character, '"' | '\'' | '<' | '>' | '(' | ')' | '`')
            })
            .map_or(text.len(), |found| position + found);
        let candidate = text[start..end].trim_end_matches([',', '.', ';']);
        if candidate.starts_with("https://") || candidate.starts_with("http://") {
            urls.push(candidate.to_owned());
        }
        search = end.max(position + 1);
    }
    urls
}

fn canonical_github_repository(url: &str) -> Option<String> {
    let trimmed = url
        .trim()
        .trim_end_matches(['.', ',', ';', ')', ']', '}'])
        .to_ascii_lowercase();
    let rest = trimmed
        .strip_prefix("https://github.com/")
        .or_else(|| trimmed.strip_prefix("http://github.com/"))?;
    let mut parts = rest.split('/').filter(|part| !part.is_empty());
    let owner = parts.next()?;
    let repository = parts.next()?;
    let repository = repository.strip_suffix(".git").unwrap_or(repository);
    if owner.is_empty() || repository.is_empty() {
        return None;
    }
    Some(format!("{owner}/{repository}"))
}

#[derive(Debug, Default)]
struct HelpIndex {
    subcommands: BTreeSet<String>,
    top_flags: BTreeSet<String>,
    flags: BTreeMap<String, BTreeSet<String>>,
}

impl HelpIndex {
    fn from_cli() -> Self {
        let command = Cli::command();
        let top_flags = flags_from_help(&command.clone().render_long_help().to_string());
        let mut index = Self {
            subcommands: BTreeSet::new(),
            top_flags,
            flags: BTreeMap::new(),
        };

        let subcommands = command
            .get_subcommands()
            .map(|subcommand| (subcommand.get_name().to_owned(), subcommand.clone()))
            .collect::<Vec<_>>();
        for (name, mut subcommand) in subcommands {
            let flags = flags_from_help(&subcommand.render_long_help().to_string());
            index.flags.insert(name.clone(), flags);
            index.subcommands.insert(name);
        }
        index
    }

    fn flags_for(&self, subcommand: &str) -> Option<&BTreeSet<String>> {
        self.flags.get(subcommand)
    }
}

fn flags_from_help(text: &str) -> BTreeSet<String> {
    let mut flags = BTreeSet::new();
    for line in text.lines() {
        let line = line.trim_start();
        if !line.starts_with('-') {
            continue;
        }
        for token in line.split_whitespace() {
            let token = token.trim_end_matches(',');
            if token == "--" {
                break;
            }
            if let Some(long) = token.strip_prefix("--") {
                let long = long.split('=').next().unwrap_or(long);
                if !long.is_empty()
                    && long
                        .chars()
                        .all(|character| character.is_ascii_alphanumeric() || character == '-')
                {
                    flags.insert(format!("--{long}"));
                }
            } else if token.starts_with('-')
                && token.len() == 2
                && token.as_bytes()[1].is_ascii_alphabetic()
            {
                flags.insert(token.to_owned());
            }
        }
    }
    flags
}

/// Check that every key named in the README dashboard keymap table is bound
/// in `tui/keymap.rs`. The table is hand-written documentation; this keeps it
/// from drifting away from the single source of truth.
fn check_keymap(root: &Path, readme: &str, violations: &mut Vec<String>) {
    let Some(section) = dashboard_section(readme) else {
        violations.push("README.md: missing the `## Dashboard` section".to_owned());
        return;
    };
    let rows = keymap_table_keys(section);
    if rows.is_empty() {
        violations.push(
            "README.md: the Dashboard keymap table lists no keys (expected `| Scope | Key | Action |`)"
                .to_owned(),
        );
        return;
    }

    let path = root.join("crates/orion-scan/src/tui/keymap.rs");
    let source = match fs::read_to_string(&path) {
        Ok(source) => source,
        Err(error) => {
            violations.push(format!(
                "{}: cannot read the keymap source: {error}",
                relative_label(root, &path)
            ));
            return;
        }
    };
    let bound = keymap_labels(&source);
    for key in rows {
        if !bound.contains(&key) {
            violations.push(format!(
                "README.md: keymap key `{key}` is not bound in tui/keymap.rs"
            ));
        }
    }
}

/// The text of the `## Dashboard` section, up to the next level-two heading.
fn dashboard_section(readme: &str) -> Option<&str> {
    let start = readme
        .lines()
        .scan(0usize, |offset, line| {
            let current = *offset;
            *offset += line.len() + 1;
            Some((current, line))
        })
        .find(|(_, line)| line.trim() == "## Dashboard")
        .map(|(offset, _)| offset)?;
    let after_heading = &readme[start..];
    let body_start = after_heading
        .find('\n')
        .map_or(after_heading.len(), |end| end + 1);
    let body = &after_heading[body_start..];
    let end = body
        .lines()
        .scan(0usize, |offset, line| {
            let current = *offset;
            *offset += line.len() + 1;
            Some((current, line))
        })
        .find(|(_, line)| line.starts_with("## "))
        .map(|(offset, _)| offset)
        .unwrap_or(body.len());
    Some(&body[..end])
}

/// Keys in the three-column keymap table: the middle cell must be a single
/// backticked token, which distinguishes data rows from the header/divider.
fn keymap_table_keys(section: &str) -> Vec<String> {
    let mut keys = Vec::new();
    for line in section.lines() {
        let trimmed = line.trim();
        if !(trimmed.starts_with('|') && trimmed.ends_with('|')) {
            continue;
        }
        let cells: Vec<&str> = trimmed.split('|').map(str::trim).collect();
        if cells.len() != 5 {
            continue;
        }
        let key = cells[2];
        if let Some(key) = key.strip_prefix('`').and_then(|key| key.strip_suffix('`'))
            && !key.is_empty()
            && key != "Key"
        {
            keys.push(key.to_owned());
        }
    }
    keys
}

/// Labels the keymap source binds, parsed from `KeySpec::char`, `ctrl` and
/// `named` constructors so no TUI code has to live in the xtask crate.
fn keymap_labels(source: &str) -> BTreeSet<String> {
    let mut labels = BTreeSet::new();
    let mut rest = source;
    const MARKER: &str = "KeySpec::";
    while let Some(index) = rest.find(MARKER) {
        let after = &rest[index + MARKER.len()..];
        let end = after.find('\n').unwrap_or(after.len());
        if let Some(label) = key_spec_label(&after[..end]) {
            labels.insert(label);
        }
        rest = &after[end..];
    }
    labels
}

/// One label from a `KeySpec::...` constructor, mirroring `KeySpec::label`.
fn key_spec_label(snippet: &str) -> Option<String> {
    let quoted = |rest: &str| -> Option<char> {
        let start = rest.find('\'')? + 1;
        rest[start..].chars().next()
    };
    if let Some(rest) = snippet.strip_prefix("char(") {
        return quoted(rest).map(|value| {
            if value == ' ' {
                "Space".to_owned()
            } else {
                value.to_string()
            }
        });
    }
    if let Some(rest) = snippet.strip_prefix("ctrl(") {
        return quoted(rest).map(|value| format!("Ctrl-{}", value.to_ascii_uppercase()));
    }
    if let Some(rest) = snippet.strip_prefix("named(") {
        let rest = rest.strip_prefix("KeyCode::")?;
        let name: String = rest
            .chars()
            .take_while(|character| character.is_ascii_alphanumeric())
            .collect();
        return match name.as_str() {
            "Enter" => Some("Enter".to_owned()),
            "Esc" => Some("Esc".to_owned()),
            "Tab" => Some("Tab".to_owned()),
            "BackTab" => Some("Shift-Tab".to_owned()),
            "Left" => Some("Left".to_owned()),
            "Right" => Some("Right".to_owned()),
            "Up" => Some("Up".to_owned()),
            "Down" => Some("Down".to_owned()),
            "Home" => Some("Home".to_owned()),
            "End" => Some("End".to_owned()),
            "PageUp" => Some("PgUp".to_owned()),
            "PageDown" => Some("PgDn".to_owned()),
            "Backspace" => Some("Backspace".to_owned()),
            "Delete" => Some("Delete".to_owned()),
            _ => None,
        };
    }
    None
}

fn check_commands(readme: &str, help: &HelpIndex, violations: &mut Vec<String>) {
    for block in bash_blocks(readme) {
        for line in shell_logical_lines(&block) {
            let tokens = shell_tokens(&line);
            let mut index = 0;
            while index < tokens.len() {
                if tokens[index] == "orion" {
                    index = check_orion_invocation(&tokens, index + 1, help, violations);
                } else {
                    index += 1;
                }
            }
        }
    }
}

fn check_orion_invocation(
    tokens: &[String],
    start: usize,
    help: &HelpIndex,
    violations: &mut Vec<String>,
) -> usize {
    let mut subcommand: Option<&str> = None;
    let mut index = start;
    while index < tokens.len() {
        let token = &tokens[index];
        if is_shell_operator(token) {
            index += 1;
            break;
        }
        if token == "--" || token == "-" {
            index += 1;
            continue;
        }
        if token.starts_with('-') {
            let allowed = match subcommand {
                Some(name) => help.flags_for(name),
                None => Some(&help.top_flags),
            };
            if let Some(allowed) = allowed {
                for flag in flag_forms(token) {
                    if !allowed.contains(&flag) {
                        let context = subcommand
                            .map_or_else(|| "orion".to_owned(), |name| format!("orion {name}"));
                        violations.push(format!(
                            "README.md: `{context}` has no flag `{flag}` (seen in `{token}`)"
                        ));
                    }
                }
            }
        } else if subcommand.is_none() {
            if help.subcommands.contains(token) {
                subcommand = Some(token.as_str());
            } else {
                violations.push(format!(
                    "README.md: `orion {token}` is not a real subcommand"
                ));
                subcommand = Some(token.as_str());
            }
        }
        index += 1;
    }
    index
}

fn flag_forms(token: &str) -> Vec<String> {
    if let Some(long) = token.strip_prefix("--") {
        let long = long.split('=').next().unwrap_or(long);
        return if long.is_empty() {
            Vec::new()
        } else {
            vec![format!("--{long}")]
        };
    }
    let Some(shorts) = token.strip_prefix('-') else {
        return Vec::new();
    };
    if shorts.is_empty() {
        return Vec::new();
    }
    if shorts
        .chars()
        .all(|character| character.is_ascii_alphabetic())
    {
        return shorts
            .chars()
            .map(|character| format!("-{character}"))
            .collect();
    }
    vec![token.to_owned()]
}

fn is_shell_operator(token: &str) -> bool {
    matches!(token, ";" | "|" | "&" | ">" | "<")
}

fn bash_blocks(text: &str) -> Vec<String> {
    let mut blocks = Vec::new();
    let mut current = String::new();
    let mut inside = false;
    for line in text.lines() {
        let trimmed = line.trim_start();
        if let Some(rest) = trimmed.strip_prefix("```") {
            if inside {
                blocks.push(std::mem::take(&mut current));
                inside = false;
            } else {
                let language = rest.trim();
                inside = matches!(language, "bash" | "sh" | "shell");
            }
            continue;
        }
        if inside {
            current.push_str(line);
            current.push('\n');
        }
    }
    if inside && !current.trim().is_empty() {
        blocks.push(current);
    }
    blocks
}

fn shell_logical_lines(block: &str) -> Vec<String> {
    let mut lines = Vec::new();
    let mut current = String::new();
    for line in block.lines() {
        let trimmed = line.trim_end();
        if let Some(prefix) = trimmed.strip_suffix('\\') {
            current.push_str(prefix);
            current.push(' ');
        } else {
            current.push_str(trimmed);
            lines.push(std::mem::take(&mut current));
        }
    }
    if !current.trim().is_empty() {
        lines.push(current);
    }
    lines
}

fn shell_tokens(line: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut token = String::new();
    let mut quote: Option<char> = None;
    let mut escaped = false;

    for character in line.chars() {
        if escaped {
            token.push(character);
            escaped = false;
            continue;
        }
        if let Some(delimiter) = quote {
            if character == delimiter {
                quote = None;
            } else if character == '\\' && delimiter == '"' {
                escaped = true;
            } else {
                token.push(character);
            }
            continue;
        }

        match character {
            '\'' | '"' => quote = Some(character),
            '\\' => escaped = true,
            '#' if token.is_empty() => break,
            character if character.is_whitespace() => {
                if !token.is_empty() {
                    tokens.push(std::mem::take(&mut token));
                }
            }
            ';' | '|' | '&' | '>' | '<' => {
                if !token.is_empty() {
                    tokens.push(std::mem::take(&mut token));
                }
                tokens.push(character.to_string());
            }
            character => token.push(character),
        }
    }
    if !token.is_empty() {
        tokens.push(token);
    }
    tokens
}

fn relative_label(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .display()
        .to_string()
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::{
        MIN_GIF_BYTES, MIN_GIF_FRAMES, MIN_PNG_BYTES, check, percent_encode, render_badges,
        render_stats, replace_stats,
    };

    fn fixture_gif() -> Vec<u8> {
        let mut bytes = b"GIF89a".to_vec();
        for _ in 0..MIN_GIF_FRAMES {
            bytes.extend_from_slice(&[0x21, 0xF9, 0x04, 0x00]);
        }
        bytes.resize(MIN_GIF_BYTES as usize + 1, 0);
        bytes
    }

    fn fixture_png() -> Vec<u8> {
        let mut bytes = vec![0_u8; MIN_PNG_BYTES as usize + 1];
        bytes[..8].copy_from_slice(b"\x89PNG\r\n\x1a\n");
        bytes
    }

    struct Fixture {
        root: PathBuf,
    }

    impl Fixture {
        fn new(name: &str) -> Self {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |duration| duration.as_nanos());
            let root = std::env::temp_dir()
                .join(format!("orion-docs-{name}-{}-{nanos}", std::process::id()));
            fs::create_dir_all(root.join("docs")).expect("create docs directory");
            fs::write(
                root.join("Cargo.toml"),
                "[workspace.package]\nlicense = \"MIT OR Apache-2.0\"\nrepository = \"https://github.com/example/orion\"\n",
            )
            .expect("write Cargo.toml");
            fs::write(root.join("LICENSE-MIT"), "MIT\n").expect("write MIT licence");
            fs::write(root.join("LICENSE-APACHE"), "Apache\n").expect("write Apache licence");
            fs::write(
                root.join("docs/guide.md"),
                "See the [README](../README.md).\n",
            )
            .expect("write guide");
            fs::write(root.join("docs/RULES.md"), "# Rules\n").expect("write rules");
            fs::write(root.join("docs/logo.png"), fixture_png()).expect("write image");
            fs::create_dir_all(root.join("docs/media")).expect("create media directory");
            fs::write(
                root.join("docs/media/common.tape"),
                "Hide\nType \"export PATH=$PWD/target/release:$PATH PS1='> ' && clear\"\nEnter\nShow\n",
            )
            .expect("write common tape");
            fs::write(
                root.join("docs/media/tour.tape"),
                "Output docs/media/orion-tour.gif\n\nSource docs/media/common.tape\n",
            )
            .expect("write tour tape");
            fs::write(root.join("docs/media/orion-tour.gif"), fixture_gif())
                .expect("write tour GIF");
            fs::create_dir_all(root.join("crates/orion-scan/src/tui"))
                .expect("create fixture keymap directory");
            fs::write(
                root.join("crates/orion-scan/src/tui/keymap.rs"),
                "pub const KEYMAP: &[KeyBinding] = &[\n\
                 KeyBinding { scope: Scope::Global, key: KeySpec::char('q'), label: \"Quit\", action: Action::Quit },\n\
                 KeyBinding { scope: Scope::Global, key: KeySpec::char('?'), label: \"Toggle help\", action: Action::ToggleHelp },\n\
                 ];\n",
            )
            .expect("write fixture keymap");

            let fixture = Self { root };
            let stats = render_stats(&fixture.root).expect("render stats");
            let badges = render_badges(&fixture.root).expect("render badges");
            fixture.write_readme(&format!(
                "# Fixture\n\n<!-- badges:begin -->\n{badges}<!-- badges:end -->\n\n## Install\n\n<!-- install:begin -->\n```bash\ncargo install --git https://github.com/example/orion orion-scan\n```\n<!-- install:end -->\n\n## Quick start\n\n```bash\norion demo\n```\n\n## Dashboard\n\nThe fixture dashboard.\n\n### Keymap\n\n| Scope | Key | Action |\n| --- | --- | --- |\n| Everywhere | `q` | Quit |\n| Everywhere | `?` | Toggle help |\n\n## What it finds\n\n<!-- stats:begin -->\n{stats}<!-- stats:end -->\n\n[Guide](docs/guide.md)\n\n![Logo](docs/logo.png)\n\n![Tour](docs/media/orion-tour.gif)\n\n```bash\norion scan . --fail-on high\norion rules list\n```\n"
            ));
            fixture
        }

        fn readme(&self) -> String {
            fs::read_to_string(self.root.join("README.md")).expect("read README")
        }

        fn write_readme(&self, text: &str) {
            fs::write(self.root.join("README.md"), text).expect("write README");
        }

        fn append_readme(&self, text: &str) {
            let mut readme = self.readme();
            readme.push_str(text);
            self.write_readme(&readme);
        }

        fn write_badge_config(&self, text: &str) {
            fs::write(self.root.join("docs/readme-config.toml"), text)
                .expect("write badge configuration");
        }

        fn violations(&self) -> Vec<String> {
            check(&self.root).expect("check runs").violations
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    fn assert_violation(violations: &[String], needle: &str) {
        assert!(
            violations
                .iter()
                .any(|violation| violation.contains(needle)),
            "expected a violation containing {needle:?}, got {violations:#?}"
        );
    }

    #[test]
    fn a_passing_fixture_has_no_violations() {
        let fixture = Fixture::new("pass");
        assert_eq!(fixture.violations(), Vec::<String>::new());
    }

    #[test]
    fn stale_stats_are_reported() {
        let fixture = Fixture::new("stale-stats");
        let readme = fixture.readme().replacen(
            "<!-- stats:end -->",
            "- an extra claim\n<!-- stats:end -->",
            1,
        );
        fixture.write_readme(&readme);

        assert_violation(&fixture.violations(), "stats block is stale");
    }

    #[test]
    fn stale_badges_are_reported() {
        let fixture = Fixture::new("stale-badges");
        let readme = fixture.readme().replacen(
            "<!-- badges:end -->",
            "  <a href=\"#credits-and-license\"><img src=\"https://example.com/x.png\" alt=\"x: y\"></a>\n<!-- badges:end -->",
            1,
        );
        fixture.write_readme(&readme);

        assert_violation(&fixture.violations(), "badges are stale");
    }

    #[test]
    fn badge_text_is_percent_encoded() {
        assert_eq!(percent_encode("a b"), "a%20b");
        assert_eq!(percent_encode("a&b"), "a%26b");
        assert_eq!(percent_encode("a/b"), "a%2Fb");
        assert_eq!(percent_encode("a+b"), "a%2Bb");
        assert_eq!(percent_encode("×"), "%C3%97");
    }

    #[test]
    fn crates_badge_appears_only_when_published() {
        let fixture = Fixture::new("crates-badge");

        let unpublished = render_badges(&fixture.root).expect("render badges");
        assert!(
            !unpublished.contains("crates/v/orion-scan"),
            "{unpublished}"
        );

        fixture.write_badge_config(
            "[badges]\ncrates_published = true\nsih_label = \"SIH 2026 internal round\"\nsih_message = \"1st place\"\n",
        );
        let published = render_badges(&fixture.root).expect("render badges");
        assert!(
            published.contains(
                "https://img.shields.io/crates/v/orion-scan?color=EB5E28&label=crates.io&labelColor=403D39&style=flat-square"
            ),
            "{published}"
        );
        assert!(
            published.contains("alt=\"crates.io: published\""),
            "{published}"
        );
    }

    #[test]
    fn ci_branch_comes_from_the_configuration() {
        let fixture = Fixture::new("ci-branch");

        fixture.write_badge_config(
            "[commit_graph]\nsource_ref = \"develop\"\n[badges]\nsih_label = \"SIH\"\nsih_message = \"1st\"\n",
        );
        let defaulted = render_badges(&fixture.root).expect("render badges");
        assert!(
            defaulted.contains("ci.yml?branch=develop&label=CI"),
            "{defaulted}"
        );

        fixture.write_badge_config(
            "[commit_graph]\nsource_ref = \"develop\"\n[badges]\nci_branch = \"release\"\nsih_label = \"SIH\"\nsih_message = \"1st\"\n",
        );
        let explicit = render_badges(&fixture.root).expect("render badges");
        assert!(
            explicit.contains("ci.yml?branch=release&label=CI"),
            "{explicit}"
        );
    }

    #[test]
    fn every_badge_image_has_non_empty_alt_text() {
        let fixture = Fixture::new("badge-alt");
        let badges = render_badges(&fixture.root).expect("render badges");

        let mut count = 0;
        for tag in badges.split("<img ").skip(1) {
            let tag = tag.split('>').next().unwrap_or("");
            let alt = tag
                .split("alt=\"")
                .nth(1)
                .and_then(|rest| rest.split('"').next());
            let Some(alt) = alt else {
                panic!("badge image has no alt text: {tag}");
            };
            assert!(!alt.trim().is_empty(), "badge alt text is empty: {tag}");
            count += 1;
        }
        assert!(count > 0, "rendered no badges");
    }

    #[test]
    fn badges_use_the_static_query_form() {
        let fixture = Fixture::new("badge-form");
        let badges = render_badges(&fixture.root).expect("render badges");

        assert!(
            badges.contains(
                "https://img.shields.io/static/v1?label=license&message=MIT%20OR%20Apache-2.0"
            ),
            "{badges}"
        );
        assert!(!badges.contains("img.shields.io/badge/"), "{badges}");
    }

    #[test]
    fn unknown_badge_keys_are_rejected() {
        let fixture = Fixture::new("unknown-badge");
        fixture.write_badge_config("[badges]\ncolour = \"red\"\n");

        let error = render_badges(&fixture.root).expect_err("unknown key must fail");
        assert!(format!("{error:#}").contains("unknown field"), "{error:#}");
    }

    #[test]
    fn missing_relative_links_and_images_are_reported() {
        let fixture = Fixture::new("missing-link");
        fixture.append_readme("\n[Missing](docs/nope.md)\n![Missing](docs/nope.png)\n");

        let violations = fixture.violations();
        assert_violation(&violations, "docs/nope.md");
        assert_violation(&violations, "docs/nope.png");
    }

    #[test]
    fn unknown_subcommands_and_flags_are_reported() {
        let fixture = Fixture::new("bad-command");
        fixture.append_readme(
            "\n```bash\norion frobnicate --nonsense\norion scan . --definitely-not-a-flag\norion scan --version\n```\n",
        );

        let violations = fixture.violations();
        assert_violation(&violations, "`orion frobnicate` is not a real subcommand");
        assert_violation(&violations, "--definitely-not-a-flag");
        assert_violation(&violations, "has no flag `--version`");
    }

    #[test]
    fn readme_keymap_keys_must_exist_in_the_keymap_source() {
        let fixture = Fixture::new("keymap-missing");
        let readme = fixture.readme().replace(
            "| Everywhere | `?` | Toggle help |",
            "| Everywhere | `z` | Not bound |",
        );
        fixture.write_readme(&readme);

        let violations = fixture.violations();
        assert_violation(&violations, "keymap key `z` is not bound in tui/keymap.rs");
    }

    #[test]
    fn measured_speed_uses_the_largest_legacy_speedup() {
        let fixture = Fixture::new("speed");
        fs::write(
            fixture.root.join("docs/PERFORMANCE.json"),
            r#"{"repos":[
                {"name":"small","files_scanned":10,"speedup_legacy_over_orion":2.0},
                {"name":"large","files_scanned":20,"speedup_legacy_over_orion":12.34}
            ]}"#,
        )
        .expect("write performance report");

        let stats = render_stats(&fixture.root).expect("render stats");
        assert!(
            stats.contains(
                "- speed: 12.3× faster than the Python ECDAT on the large corpus (20 files)"
            ),
            "{stats}"
        );
    }

    #[test]
    fn missing_licence_files_and_a_wrong_licence_field_are_reported() {
        let fixture = Fixture::new("licence");
        fs::remove_file(fixture.root.join("LICENSE-APACHE")).expect("remove Apache licence");
        fs::write(
            fixture.root.join("Cargo.toml"),
            "[workspace.package]\nlicense = \"MIT\"\nrepository = \"https://github.com/example/orion\"\n",
        )
        .expect("write Cargo.toml");

        let violations = fixture.violations();
        assert_violation(&violations, "LICENSE-APACHE: file is missing");
        assert_violation(&violations, "license is `MIT`");
    }

    #[test]
    fn banned_phrases_in_any_document_are_reported() {
        let fixture = Fixture::new("banned");
        fs::write(
            fixture.root.join("docs/guide.md"),
            "We are SOC 2 compliant and fully automated.\n",
        )
        .expect("write guide");

        let violations = fixture.violations();
        assert_violation(&violations, "SOC 2");
        assert_violation(&violations, "fully automated");
    }

    #[test]
    fn install_urls_must_match_the_cargo_repository() {
        let fixture = Fixture::new("install-url");
        let readme = fixture.readme().replace(
            "https://github.com/example/orion",
            "https://github.com/someone-else/orion",
        );
        fixture.write_readme(&readme);

        assert_violation(&fixture.violations(), "someone-else/orion");
    }

    #[test]
    fn documented_env_vars_read_by_rust_sources_pass() {
        let fixture = Fixture::new("env-pass");
        fs::create_dir_all(fixture.root.join("crates/fixture/src"))
            .expect("create fixture crate directory");
        fs::write(
            fixture.root.join("crates/fixture/src/lib.rs"),
            "pub const ENV_TOKEN: &str = \"ORION_FIXTURE_TOKEN\";\n",
        )
        .expect("write fixture source");
        fixture.append_readme("\nSet `ORION_FIXTURE_TOKEN=1` to enable the fixture.\n");

        assert_eq!(fixture.violations(), Vec::<String>::new());
    }

    #[test]
    fn documented_env_vars_missing_from_rust_sources_are_reported() {
        let fixture = Fixture::new("env-missing");
        fixture.append_readme("\nSet `ORION_DOES_NOT_EXIST=1` to enable the fixture.\n");

        let violations = fixture.violations();
        assert_violation(&violations, "ORION_DOES_NOT_EXIST");
        assert_violation(&violations, "README.md:");
    }

    #[test]
    fn stats_rewrite_changes_only_the_marked_block() {
        let before = "before\n<!-- stats:begin -->\nold\n<!-- stats:end -->\nafter\n";
        let rewritten = replace_stats(before, "new\n").expect("replace stats");
        assert_eq!(
            rewritten,
            "before\n<!-- stats:begin -->\nnew\n<!-- stats:end -->\nafter\n"
        );
    }

    #[test]
    fn stats_contain_the_code_counts_and_the_unmeasured_speed_line() {
        let fixture = Fixture::new("stats-content");
        let stats = render_stats(&fixture.root).expect("render stats");
        assert!(stats.contains("- rules: "), "{stats}");
        assert!(stats.contains("- languages: 9"), "{stats}");
        assert!(stats.contains("- manifest ecosystems: "), "{stats}");
        assert!(stats.contains("- output formats: 7"), "{stats}");
        assert!(stats.contains("- speed: not yet measured"), "{stats}");
        assert!(Path::new(&fixture.root).is_dir());
    }

    #[test]
    fn media_fixture_with_recorded_assets_passes() {
        let fixture = Fixture::new("media-pass");
        assert_eq!(fixture.violations(), Vec::<String>::new());
    }

    #[test]
    fn media_tape_must_source_the_common_setup() {
        let fixture = Fixture::new("media-tape-source");
        fs::write(
            fixture.root.join("docs/media/tour.tape"),
            "Output docs/media/orion-tour.gif\n",
        )
        .expect("write tour tape");

        assert_violation(
            &fixture.violations(),
            "docs/media/tour.tape: must include `Source docs/media/common.tape`",
        );
    }

    #[test]
    fn media_common_tape_must_export_the_binary_path() {
        let fixture = Fixture::new("media-tape-path");
        fs::write(fixture.root.join("docs/media/common.tape"), "Hide\nShow\n")
            .expect("write common tape");

        assert_violation(
            &fixture.violations(),
            "docs/media/common.tape: must contain `export PATH=`",
        );
    }

    #[test]
    fn media_gif_must_be_large_enough() {
        let fixture = Fixture::new("media-gif-small");
        fs::write(
            fixture.root.join("docs/media/orion-tour.gif"),
            vec![0_u8; 10 * 1024],
        )
        .expect("write small GIF");

        assert_violation(
            &fixture.violations(),
            "docs/media/orion-tour.gif: GIF is 10240 bytes",
        );
    }

    #[test]
    fn media_gif_must_have_enough_frames() {
        let fixture = Fixture::new("media-gif-frames");
        let mut bytes = b"GIF89a".to_vec();
        for _ in 0..(MIN_GIF_FRAMES - 1) {
            bytes.extend_from_slice(&[0x21, 0xF9, 0x04, 0x00]);
        }
        bytes.resize(MIN_GIF_BYTES as usize + 1, 0);
        fs::write(fixture.root.join("docs/media/orion-tour.gif"), bytes).expect("write short GIF");

        assert_violation(
            &fixture.violations(),
            "docs/media/orion-tour.gif: GIF has 59 frames",
        );
    }

    #[test]
    fn media_png_must_exist() {
        let fixture = Fixture::new("media-png-missing");
        fs::remove_file(fixture.root.join("docs/logo.png")).expect("remove PNG");

        assert_violation(
            &fixture.violations(),
            "docs/logo.png: PNG screenshot is missing",
        );
    }

    #[test]
    fn media_png_must_be_large_enough() {
        let fixture = Fixture::new("media-png-small");
        fs::write(fixture.root.join("docs/logo.png"), b"png").expect("write small PNG");

        assert_violation(
            &fixture.violations(),
            "docs/logo.png: PNG screenshot is 3 bytes",
        );
    }
}
