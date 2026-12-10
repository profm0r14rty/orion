//! The README ribbon: five measured facts drawn as self-contained SVG cards.
//!
//! `cargo xtask readme-ribbon` renders `docs/media/ribbon-dark.svg` and
//! `docs/media/ribbon-light.svg` from the embedded rule set, the language enum,
//! the output-format enum and the benchmark report, then rewrites the README
//! block between the ribbon markers. Every glyph is an outline from the bundled
//! Instrument Serif and JetBrains Mono faces, so the cards carry no font
//! request and look the same in every viewer. The renderer has no clock, no
//! random identifier and no unordered collection: the same inputs produce the
//! same bytes.

use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result};

use crate::commit_graph::text::{Font, Typeface, UsedGlyphs, glyph_defs, text_markup};
use crate::docs::{
    best_legacy_speedup, block_body, language_count, output_format_count, replace_block, rule_count,
};

/// Start marker of the generated ribbon block in `README.md`.
pub(crate) const RIBBON_BEGIN: &str = "<!-- ribbon:begin -->";
/// End marker of the generated ribbon block in `README.md`.
pub(crate) const RIBBON_END: &str = "<!-- ribbon:end -->";

const DARK_PATH: &str = "docs/media/ribbon-dark.svg";
const LIGHT_PATH: &str = "docs/media/ribbon-light.svg";

const WIDTH: f64 = 840.0;
const HEIGHT: f64 = 120.0;

fn num(value: f64) -> String {
    let rounded = (value * 10.0).round() / 10.0;
    if rounded.fract() == 0.0 {
        format!("{}", rounded as i64)
    } else {
        format!("{rounded:.1}")
    }
}

fn escape_xml(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn escape_attr(value: &str) -> String {
    escape_xml(value).replace('"', "&quot;")
}

/// The colours of one variant.
struct Palette {
    background: &'static str,
    border: &'static str,
    number: &'static str,
    speed: &'static str,
    label: &'static str,
}

impl Palette {
    fn dark() -> Self {
        Self {
            background: "#252422",
            border: "#4A4741",
            number: "#FFFCF2",
            speed: "#EB5E28",
            label: "#CCC5B9",
        }
    }

    fn light() -> Self {
        Self {
            background: "#FFFCF2",
            border: "#CCC5B9",
            number: "#403D39",
            speed: "#BC4B20",
            label: "#6B665D",
        }
    }
}

#[derive(Clone, Copy)]
enum Variant {
    Dark,
    Light,
}

/// The numbers the ribbon draws.
struct Facts {
    rules: usize,
    languages: usize,
    formats: usize,
    /// `None` when no benchmark report exists yet.
    speed: Option<String>,
}

fn facts(root: &Path) -> Result<Facts> {
    Ok(Facts {
        rules: rule_count()?,
        languages: language_count(),
        formats: output_format_count(),
        speed: best_legacy_speedup(root)?.map(|speedup| format!("{:.0}×", speedup.factor)),
    })
}

struct Cell {
    value: String,
    label: &'static str,
    /// The speed number is the one flame-coloured value on the card.
    accent: bool,
}

fn cells(facts: &Facts) -> Vec<Cell> {
    let mut cells = vec![
        Cell {
            value: facts.rules.to_string(),
            label: "RULES",
            accent: false,
        },
        Cell {
            value: facts.languages.to_string(),
            label: "LANGUAGES",
            accent: false,
        },
        Cell {
            value: facts.formats.to_string(),
            label: "OUTPUT FORMATS",
            accent: false,
        },
    ];
    if let Some(speed) = &facts.speed {
        cells.push(Cell {
            value: speed.clone(),
            label: "FASTER THAN ECDAT",
            accent: true,
        });
    }
    cells.push(Cell {
        value: "Offline".to_owned(),
        label: "NO TELEMETRY",
        accent: false,
    });
    cells
}

/// The sentence shared by the SVG title and (with an ASCII `x`) the README alt
/// text, so the two cannot claim different numbers.
fn summary_with(facts: &Facts, multiplication: &str) -> String {
    let mut summary = format!(
        "Orion at a glance: {} rules, {} languages, {} output formats",
        facts.rules, facts.languages, facts.formats
    );
    if let Some(speed) = &facts.speed {
        let speed = speed.replace('×', multiplication);
        let _ = write!(summary, ", {speed} faster than ECDAT");
    }
    summary.push_str(", offline");
    summary
}

fn summary(facts: &Facts) -> String {
    summary_with(facts, "×")
}

fn alt_summary(facts: &Facts) -> String {
    summary_with(facts, "x")
}

/// Draw one line so its ink box is centred on `centre`. Measuring the outline
/// instead of the advance keeps a narrow glyph and a wide one visually aligned.
#[allow(clippy::too_many_arguments)]
fn centred_text(
    font: &Font,
    face: Typeface,
    text: &str,
    centre: f64,
    baseline: f64,
    size: f64,
    tracking: f64,
    fill: &str,
    used: &mut UsedGlyphs,
) -> Result<String> {
    let probe = font.line_box(face, text, 0.0, baseline, size, tracking)?;
    let x = centre - (probe.x + probe.width / 2.0);
    text_markup(font, face, text, x, baseline, size, fill, tracking, used)
}

fn render(facts: &Facts, variant: Variant) -> Result<String> {
    let font = Font::load()?;
    let palette = match variant {
        Variant::Dark => Palette::dark(),
        Variant::Light => Palette::light(),
    };
    let cells = cells(facts);
    let count = cells.len();
    let cell_width = WIDTH / count as f64;

    let mut used = UsedGlyphs::new();
    let mut body = String::new();
    let _ = write!(
        body,
        "<rect x=\"0.5\" y=\"0.5\" width=\"{}\" height=\"{}\" rx=\"12\" fill=\"{}\" \
         stroke=\"{}\" stroke-width=\"1\"/>",
        num(WIDTH - 1.0),
        num(HEIGHT - 1.0),
        palette.background,
        palette.border
    );
    for index in 1..count {
        let x = cell_width * index as f64;
        let _ = write!(
            body,
            "<line x1=\"{}\" y1=\"24\" x2=\"{}\" y2=\"96\" stroke=\"{}\" \
             stroke-width=\"1\"/>",
            num(x),
            num(x),
            palette.border
        );
    }

    for (index, cell) in cells.iter().enumerate() {
        let centre = cell_width * (index as f64 + 0.5);
        let value_fill = if cell.accent {
            palette.speed
        } else {
            palette.number
        };
        body.push_str(&centred_text(
            &font,
            Typeface::Display,
            &cell.value,
            centre,
            62.0,
            40.0,
            0.0,
            value_fill,
            &mut used,
        )?);
        body.push_str(&centred_text(
            &font,
            Typeface::Mono,
            cell.label,
            centre,
            86.0,
            11.0,
            0.14,
            palette.label,
            &mut used,
        )?);
    }

    let glyphs = glyph_defs(&font, &used);
    let title = summary(facts);
    let desc = format!(
        "{} cells rendered from the embedded rule set, the language list, the \
         output formats and the benchmark report.",
        count
    );
    let mut out = String::new();
    let _ = write!(
        out,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {} {}\" width=\"{}\" \
         height=\"{}\" role=\"img\" aria-labelledby=\"orion-ribbon-title \
         orion-ribbon-desc\"><title id=\"orion-ribbon-title\">{}</title>\
         <desc id=\"orion-ribbon-desc\">{}</desc><defs>{glyphs}</defs>",
        num(WIDTH),
        num(HEIGHT),
        num(WIDTH),
        num(HEIGHT),
        escape_xml(&title),
        escape_xml(&desc)
    );
    out.push_str(&body);
    out.push_str("</svg>\n");
    Ok(out)
}

/// The README block: a centred picture that swaps to the dark card when the
/// reader prefers a dark colour scheme.
fn readme_block(facts: &Facts) -> String {
    format!(
        "<p align=\"center\">\n<picture>\n  <source media=\"(prefers-color-scheme: dark)\" \
         srcset=\"{DARK_PATH}\" width=\"840\">\n  <img src=\"{LIGHT_PATH}\" alt=\"{}\" \
         width=\"840\">\n</picture>\n</p>\n",
        escape_attr(&alt_summary(facts))
    )
}

/// Replace the body between the ribbon markers in `readme`.
///
/// # Errors
///
/// Returns an error when either marker is missing or appears more than once.
pub(crate) fn replace_ribbon(readme: &str, ribbon: &str) -> Result<String> {
    replace_block(readme, RIBBON_BEGIN, RIBBON_END, ribbon)
}

/// The fresh render of both cards and the README block.
pub(crate) struct Artifacts {
    pub(crate) dark: String,
    pub(crate) light: String,
    pub(crate) readme: String,
}

pub(crate) fn render_all(root: &Path) -> Result<Artifacts> {
    let facts = facts(root)?;
    Ok(Artifacts {
        dark: render(&facts, Variant::Dark)?,
        light: render(&facts, Variant::Light)?,
        readme: readme_block(&facts),
    })
}

/// Write both cards and rewrite the README block. Returns true when any file
/// changed.
///
/// # Errors
///
/// Returns an error when the inputs cannot be read, the markers are missing, or
/// a file cannot be written.
pub(crate) fn write(root: &Path) -> Result<bool> {
    let artifacts = render_all(root)?;
    let mut changed = false;
    changed |= write_if_changed(&root.join(DARK_PATH), artifacts.dark.as_bytes())?;
    changed |= write_if_changed(&root.join(LIGHT_PATH), artifacts.light.as_bytes())?;

    let readme_path = root.join("README.md");
    let readme = fs::read_to_string(&readme_path)
        .with_context(|| format!("cannot read {}", readme_path.display()))?;
    let updated = replace_ribbon(&readme, &artifacts.readme)?;
    if updated != readme {
        fs::write(&readme_path, updated)
            .with_context(|| format!("cannot write {}", readme_path.display()))?;
        changed = true;
    }
    Ok(changed)
}

fn write_if_changed(path: &Path, bytes: &[u8]) -> Result<bool> {
    if fs::read(path).is_ok_and(|existing| existing == bytes) {
        return Ok(false);
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("cannot create {}", parent.display()))?;
    }
    fs::write(path, bytes).with_context(|| format!("cannot write {}", path.display()))?;
    Ok(true)
}

/// Check that both committed cards and the README block match a fresh render.
pub(crate) fn check(root: &Path, readme: &str, violations: &mut Vec<String>) {
    let expected = match render_all(root) {
        Ok(artifacts) => artifacts,
        Err(error) => {
            violations.push(format!("ribbon: cannot render the cards: {error:#}"));
            return;
        }
    };

    for (path, expected) in [(DARK_PATH, &expected.dark), (LIGHT_PATH, &expected.light)] {
        match fs::read_to_string(root.join(path)) {
            Ok(actual) if &actual == expected => {}
            Ok(_) => violations.push(format!(
                "{path}: ribbon is stale; run `cargo xtask readme-ribbon`"
            )),
            Err(error) => violations.push(format!(
                "{path}: ribbon is stale; run `cargo xtask readme-ribbon` ({error})"
            )),
        }
    }

    match block_body(readme, RIBBON_BEGIN, RIBBON_END) {
        Ok(actual) if actual == expected.readme => {}
        Ok(_) => violations
            .push("README.md: ribbon is stale; run `cargo xtask readme-ribbon`".to_owned()),
        Err(error) => violations.push(format!("README.md: ribbon block: {error}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::{Path, PathBuf};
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
                "orion-ribbon-{name}-{}-{nanos}",
                std::process::id()
            ));
            fs::create_dir_all(root.join("docs/media")).expect("create media directory");
            Self { root }
        }

        fn write_performance(&self, factor: f64) {
            fs::write(
                self.root.join("docs/PERFORMANCE.json"),
                format!(
                    "{{\"repos\":[{{\"name\":\"large\",\"files_scanned\":20,\
                     \"speedup_legacy_orion\":{factor},\
                     \"speedup_legacy_over_orion\":{factor}}}]}}"
                ),
            )
            .expect("write performance report");
        }

        fn write_readme(&self, text: &str) {
            fs::write(self.root.join("README.md"), text).expect("write README");
        }

        fn readme(&self) -> String {
            fs::read_to_string(self.root.join("README.md")).expect("read README")
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    fn svg_title(svg: &str) -> &str {
        let start = svg.find("<title").expect("title") + "<title".len();
        let start = start + svg[start..].find('>').expect("title body") + 1;
        let end = start + svg[start..].find("</title>").expect("title end");
        &svg[start..end]
    }

    fn alt_text(block: &str) -> &str {
        let start = block.find("alt=\"").expect("alt") + "alt=\"".len();
        let end = start + block[start..].find('"').expect("alt end");
        &block[start..end]
    }

    #[test]
    fn the_same_input_renders_the_same_bytes() {
        let fixture = Fixture::new("deterministic");
        fixture.write_performance(161.0);

        let first = render_all(&fixture.root).expect("render");
        let second = render_all(&fixture.root).expect("render again");
        assert_eq!(first.dark, second.dark);
        assert_eq!(first.light, second.light);
        assert_eq!(first.readme, second.readme);
    }

    #[test]
    fn the_speed_cell_is_dropped_without_a_benchmark_report() {
        let fixture = Fixture::new("no-speed");
        let without = facts(&fixture.root).expect("facts");
        assert!(without.speed.is_none());
        let without_cells = cells(&without);
        assert_eq!(without_cells.len(), 4);
        assert!(!summary(&without).contains("faster than ECDAT"));

        fixture.write_performance(161.4);
        let with = facts(&fixture.root).expect("facts");
        assert_eq!(with.speed.as_deref(), Some("161×"));
        let with_cells = cells(&with);
        assert_eq!(with_cells.len(), 5);
        assert!(with_cells.iter().any(|cell| cell.value == "161×"));
        assert!(summary(&with).contains("161× faster than ECDAT"));
    }

    #[test]
    fn the_readme_alt_text_uses_the_same_numbers_as_the_svg_title() {
        let fixture = Fixture::new("alt");
        fixture.write_performance(161.0);

        let artifacts = render_all(&fixture.root).expect("render");
        let title = svg_title(&artifacts.dark);
        let alt = alt_text(&artifacts.readme);
        let facts = facts(&fixture.root).expect("facts");
        for number in [
            facts.rules.to_string(),
            facts.languages.to_string(),
            facts.formats.to_string(),
            "161".to_owned(),
        ] {
            assert!(title.contains(&number), "title {title:?} lacks {number}");
            assert!(alt.contains(&number), "alt {alt:?} lacks {number}");
        }
        // The card uses the real multiplication sign; the alt text stays ASCII.
        assert!(title.contains('×'), "{title}");
        assert!(!alt.contains('×'), "{alt}");
    }

    #[test]
    fn each_card_carries_a_title_and_a_description() {
        let fixture = Fixture::new("accessibility");
        let artifacts = render_all(&fixture.root).expect("render");
        for svg in [&artifacts.dark, &artifacts.light] {
            assert!(svg.contains("<title id=\"orion-ribbon-title\">"), "{svg}");
            assert!(svg.contains("<desc id=\"orion-ribbon-desc\">"), "{svg}");
            assert!(svg.contains("role=\"img\""), "{svg}");
        }
    }

    #[test]
    fn a_stale_card_and_a_stale_block_are_reported() {
        let fixture = Fixture::new("stale");
        fixture.write_readme("# Fixture\n\n<!-- ribbon:begin -->\n<!-- ribbon:end -->\n");
        assert!(write(&fixture.root).expect("write ribbon"));

        let mut violations = Vec::new();
        let readme = fixture.readme();
        check(&fixture.root, &readme, &mut violations);
        assert!(violations.is_empty(), "{violations:#?}");

        fs::write(fixture.root.join(DARK_PATH), "<svg/>").expect("corrupt dark card");
        let readme = readme.replacen("<p align=\"center\">", "<p>", 1);
        let mut violations = Vec::new();
        check(&fixture.root, &readme, &mut violations);
        assert!(
            violations
                .iter()
                .any(|violation| violation.contains("ribbon-dark.svg: ribbon is stale")),
            "{violations:#?}"
        );
        assert!(
            violations
                .iter()
                .any(|violation| violation.contains("README.md: ribbon is stale")),
            "{violations:#?}"
        );
    }

    #[test]
    fn missing_markers_are_reported() {
        let mut violations = Vec::new();
        check(Path::new("/nonexistent"), "# Fixture\n", &mut violations);
        assert!(
            violations
                .iter()
                .any(|violation| violation.contains("missing marker")),
            "{violations:#?}"
        );
    }
}
