//! README badge block generation.
//!
//! `cargo xtask readme-badges` rewrites the block between the badge markers in
//! `README.md` from the `[badges]` table of `docs/readme-config.toml`. The block
//! carries only live status badges: the measured facts moved into the ribbon
//! artwork, so a number has one generated source instead of two.

use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use anyhow::{Result, bail};
use serde::Deserialize;

use crate::docs::{block_body, replace_block};

/// Start marker of the generated badge block in `README.md`.
pub(crate) const BADGES_BEGIN: &str = "<!-- badges:begin -->";
/// End marker of the generated badge block in `README.md`.
pub(crate) const BADGES_END: &str = "<!-- badges:end -->";

/// Workflow page the CI badge links to.
const CI_WORKFLOW_URL: &str = "https://github.com/profm0r14rty/orion/actions/workflows/ci.yml";
/// crates.io page the package badge links to.
const CRATES_URL: &str = "https://crates.io/crates/orion-scan";
/// Releases page the release badge links to.
const RELEASES_URL: &str = "https://github.com/profm0r14rty/orion/releases";
/// Palette: ink, flame and taupe.
const INK: &str = "403D39";
const FLAME: &str = "EB5E28";
const TAUPE: &str = "CCC5B9";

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
    release_published: bool,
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
    /// The `[wiki]` table is consumed by `cargo xtask gen-wiki`; the badge
    /// renderer only has to tolerate it.
    #[serde(default)]
    wiki: Option<toml::Value>,
}

fn default_source_ref() -> String {
    "main".to_owned()
}

/// Badge settings with the CI branch default resolved.
struct BadgeSettings {
    ci_branch: String,
    crates_published: bool,
    release_published: bool,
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
            wiki: None,
        },
        Err(error) => bail!("cannot read {}: {error}", path.display()),
    };
    // `[wiki]` belongs to `cargo xtask gen-wiki`; accepting it here keeps a
    // single configuration file without making the badge renderer read it.
    let _ = parsed.wiki.is_some();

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
        release_published: badges.release_published,
        sih_label,
        sih_message,
    })
}

/// Percent-encode every byte outside the RFC 3986 unreserved set.
pub(crate) fn percent_encode(value: &str) -> String {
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

/// Render the badge block body from the configuration.
///
/// One centred row of live status badges. The measured facts live in the
/// ribbon artwork, so this block only advertises state that the repository
/// host actually knows. The returned text ends with a newline and contains no
/// markers.
///
/// # Errors
///
/// Returns an error when the configuration is malformed.
pub(crate) fn render_badges(root: &Path) -> Result<String> {
    let settings = load_badge_settings(root)?;

    let ci_src = format!(
        "https://img.shields.io/github/actions/workflow/status/profm0r14rty/orion/ci.yml?branch={}&label=CI&labelColor={INK}&style=flat-square",
        percent_encode(&settings.ci_branch)
    );
    let mut badges = vec![Badge {
        href: CI_WORKFLOW_URL.to_owned(),
        src: ci_src,
        alt: format!("CI: {}", settings.ci_branch),
    }];
    if settings.crates_published {
        badges.push(Badge {
            href: CRATES_URL.to_owned(),
            src: format!(
                "https://img.shields.io/crates/v/orion-scan?color={FLAME}&label=crates.io&labelColor={INK}&style=flat-square"
            ),
            alt: "crates.io: published".to_owned(),
        });
    }
    if settings.release_published {
        badges.push(Badge {
            href: RELEASES_URL.to_owned(),
            src: format!(
                "https://img.shields.io/github/v/release/profm0r14rty/orion?label=release&labelColor={INK}&color={FLAME}&style=flat-square"
            ),
            alt: "release: latest".to_owned(),
        });
    }
    badges.push(static_badge(
        "license",
        "MIT OR Apache-2.0",
        TAUPE,
        "LICENSE-MIT",
    ));
    badges.push(Badge {
        href: "https://www.rust-lang.org/".to_owned(),
        src: static_badge_url(
            "Rust",
            "edition 2024",
            TAUPE,
            &[("logo", "rust"), ("logoColor", "FFFCF2")],
        ),
        alt: "Rust: edition 2024".to_owned(),
    });
    if let (Some(label), Some(message)) = (&settings.sih_label, &settings.sih_message) {
        badges.push(static_badge(label, message, FLAME, "#credits-and-license"));
    }

    let mut out = String::new();
    render_badge_row(&mut out, &badges);
    Ok(out)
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

/// Check that the committed badge block matches a fresh render.
pub(crate) fn check(root: &Path, readme: &str, violations: &mut Vec<String>) {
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct Fixture {
        root: PathBuf,
    }

    impl Fixture {
        fn new(name: &str) -> Self {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |duration| duration.as_nanos());
            let root = std::env::temp_dir().join(format!(
                "orion-badges-{name}-{}-{nanos}",
                std::process::id()
            ));
            fs::create_dir_all(root.join("docs")).expect("create docs directory");
            Self { root }
        }

        fn write_config(&self, text: &str) {
            fs::write(self.root.join("docs/readme-config.toml"), text)
                .expect("write badge configuration");
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn the_facts_are_not_badges_any_more() {
        let fixture = Fixture::new("facts");
        let badges = render_badges(&fixture.root).expect("render badges");
        for label in ["rules", "languages", "speed", "offline"] {
            assert!(
                !badges.contains(&format!("label={label}")),
                "{label} still appears as a badge: {badges}"
            );
        }
        assert!(badges.contains("label=license"), "{badges}");
        assert!(badges.contains("label=Rust"), "{badges}");
    }

    #[test]
    fn release_badge_appears_only_when_published() {
        let fixture = Fixture::new("release");

        let unpublished = render_badges(&fixture.root).expect("render badges");
        assert!(!unpublished.contains("github/v/release"), "{unpublished}");

        fixture.write_config("[badges]\nrelease_published = true\n");
        let published = render_badges(&fixture.root).expect("render badges");
        assert!(
            published.contains(
                "https://img.shields.io/github/v/release/profm0r14rty/orion?label=release&labelColor=403D39&color=EB5E28&style=flat-square"
            ),
            "{published}"
        );
        assert!(published.contains("alt=\"release: latest\""), "{published}");
    }
}
