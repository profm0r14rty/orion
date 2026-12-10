//! The finding detail pane: why a finding matters and the code around it.
//!
//! The pane is deliberately made of plain text rows so it can be placed in the
//! wide layout's right column, below the medium table, or full screen in the
//! narrow layout. Every attacker-controlled value — the path, algorithm,
//! recommendation and source lines — is passed through [`safe_display`] (or
//! [`code_view`], which does the same) and truncated to the pane width.

use std::path::Path;

use ratatui::Frame;
use ratatui::layout::{Alignment, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Paragraph};

use orion_scan_core::model::{Context, Method, RiskLevel, ScoredFinding};

use crate::tui::screens::dashboard::widgets::code_view;
use crate::tui::screens::dashboard::widgets::risk_panel::risk_word;
use crate::tui::source::{self, DEFAULT_RADIUS};
use crate::ui::sanitize::safe_display;
use crate::ui::theme::Theme;
use crate::ui::{ellipsis, truncate_end, truncate_middle, wrap_lines};

/// The scale of the Mosca meter; the 1.0 threshold always sits at two thirds.
const METER_SCALE: f64 = 1.5;
/// The thresholds drawn under the meter.
const THRESHOLDS: [f64; 3] = [0.5, 0.8, 1.0];

/// Everything the detail pane needs for the selected finding.
#[derive(Debug, Clone, Copy)]
pub struct DetailData<'a> {
    /// The selected scored finding.
    pub scored: &'a ScoredFinding,
    /// The scan root used to resolve the finding's relative path.
    pub root: &'a Path,
}

/// Draw the detail pane into `area`.
pub fn render(frame: &mut Frame, area: Rect, data: &DetailData<'_>, theme: &Theme) {
    if area.width < 3 || area.height < 3 {
        return;
    }
    let block = pane_block(theme);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.width == 0 || inner.height == 0 {
        return;
    }

    let lines = build_lines(data, inner.width, inner.height, theme);
    // The card keeps the canvas colour: its badge words are risk-coloured,
    // and the warm ramp clears the text floor only on the canvas lift.
    frame.render_widget(Paragraph::new(lines).style(theme.canvas()), inner);
}

/// A bordered pane saying that no finding is selected.
pub fn render_empty(frame: &mut Frame, area: Rect, theme: &Theme) {
    if area.width < 3 || area.height < 3 {
        return;
    }
    let block = pane_block(theme);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.width == 0 || inner.height == 0 {
        return;
    }
    frame.render_widget(
        Paragraph::new("select a finding")
            .style(theme.subtle())
            .alignment(Alignment::Center),
        inner,
    );
}

/// The shared bordered card: hairline border over the canvas colour, used
/// by the detail pane and the summary tabs' right-hand instance panes.
pub(crate) fn pane_block(theme: &Theme) -> Block<'static> {
    Block::default()
        .borders(Borders::ALL)
        .border_type(if theme.ascii {
            BorderType::Plain
        } else {
            BorderType::Rounded
        })
        .border_style(theme.border())
        .style(theme.canvas())
}

/// Build the detail rows, already wrapped to `width`.
fn build_lines(
    data: &DetailData<'_>,
    width: u16,
    height: u16,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let finding = &data.scored.finding;
    let risk = &data.scored.risk;
    let recommendation = &data.scored.recommendation;
    let columns = usize::from(width);
    let mut lines = Vec::new();

    // Title: algorithm and key size.
    let key_size = finding
        .key_size_bits
        .map_or_else(|| "key size ?".to_owned(), |bits| format!("{bits} bits"));
    let title = format!("{} \u{00b7} {}", safe_display(&finding.algorithm), key_size);
    lines.push(Line::from(Span::styled(
        truncate_end(&title, columns, ellipsis(theme.ascii)),
        theme.accent(),
    )));

    // Risk badge.
    lines.push(Line::from(vec![
        Span::styled(theme.glyph(risk.level).to_owned(), theme.risk(risk.level)),
        Span::raw(" "),
        Span::styled(risk_word(risk.level), theme.risk(risk.level)),
    ]));

    // Path, line and column.
    let location = format!(
        "{}:{}:{}",
        safe_display(&finding.path),
        finding.line,
        finding.column
    );
    lines.push(Line::from(Span::styled(
        truncate_middle(&location, columns, ellipsis(theme.ascii)),
        theme.muted(),
    )));

    // Method, context and confidence.
    let confidence = (finding.confidence * 100.0).round();
    let meta = format!(
        "{} \u{00b7} {} \u{00b7} {confidence:.0}%",
        method_label(finding.method),
        context_label(finding.context)
    );
    lines.push(Line::from(Span::styled(
        truncate_end(&meta, columns, ellipsis(theme.ascii)),
        theme.text(),
    )));

    // Mosca's inequality: X, Y, Z and the urgency ratio.
    lines.push(Line::from(Span::styled("MOSCA", theme.subtle())));
    let mosca = format!(
        "X {:.1} \u{00b7} Y {:.1} \u{00b7} Z {:.1}",
        risk.migration_time_years, risk.shelf_life_years, risk.threat_horizon_years
    );
    lines.push(Line::from(Span::styled(
        truncate_end(&mosca, columns, ellipsis(theme.ascii)),
        theme.text(),
    )));
    let urgency = format!("URGENCY {}", format_ratio(risk.urgency_ratio));
    lines.push(Line::from(Span::styled(urgency, theme.risk(risk.level))));
    lines.extend(meter_rows(risk.urgency_ratio, risk.level, columns, theme));

    // The surrounding source, centred on the finding.
    let radius = code_radius(height);
    lines.push(Line::from(Span::styled(
        format!("CODE (line {})", finding.line),
        theme.subtle(),
    )));
    match source::read_context(data.root, &finding.path, finding.line, radius) {
        Ok(window) => lines.extend(code_view::view_lines(&window, width, theme)),
        Err(error) => {
            for line in wrap_lines(error.message(), columns) {
                lines.push(Line::from(Span::styled(line, theme.subtle())));
            }
        }
    }

    // The recommendation card: a flame left border, with the body wrapped
    // behind a hanging indent so every line aligns under the first word.
    let card_inner = columns.saturating_sub(2);
    lines.push(Line::from(Span::styled("RECOMMENDATION", theme.subtle())));
    let target = format!(
        "{} \u{00b7} {}",
        safe_display(&recommendation.algorithm),
        safe_display(&recommendation.fips_reference)
    );
    push_card_line(
        &mut lines,
        &truncate_end(&target, card_inner, ellipsis(theme.ascii)),
        theme.text(),
        theme,
    );
    push_card_wrapped(
        &mut lines,
        &recommendation.rationale,
        card_inner,
        theme.text(),
        theme,
    );
    push_card_note(
        &mut lines,
        "latency",
        &recommendation.latency_note,
        card_inner,
        theme,
    );
    push_card_note(
        &mut lines,
        "migration",
        &recommendation.migration_note,
        card_inner,
        theme,
    );

    // The rule id and how to learn more.
    let rule = format!("RULE {}", safe_display(&finding.rule_id));
    lines.push(Line::from(Span::styled(
        truncate_end(&rule, columns, ellipsis(theme.ascii)),
        theme.text(),
    )));
    let explain = format!("orion explain {}", safe_display(&finding.rule_id));
    lines.push(Line::from(Span::styled(
        truncate_end(&explain, columns, ellipsis(theme.ascii)),
        theme.text(),
    )));

    lines
}

fn code_radius(height: u16) -> u32 {
    if height >= 28 {
        DEFAULT_RADIUS
    } else if height >= 18 {
        2
    } else {
        1
    }
}

fn method_label(method: Method) -> &'static str {
    match method {
        Method::Regex => "regex",
        Method::Ast => "ast",
        Method::Manifest => "manifest",
        Method::Certificate => "certificate",
        Method::Config => "config",
    }
}

fn context_label(context: Context) -> &'static str {
    match context {
        Context::Code => "code",
        Context::Comment => "comment",
        Context::StringLiteral => "string",
        Context::Unknown => "unknown",
    }
}

fn format_ratio(value: f64) -> String {
    if value.is_finite() {
        format!("{value:.2}")
    } else {
        "inf".to_owned()
    }
}

/// Two rows: the filled meter and the threshold labels underneath.
pub(crate) fn meter_rows(
    ratio: f64,
    level: RiskLevel,
    cells: usize,
    theme: &Theme,
) -> [Line<'static>; 2] {
    if cells == 0 {
        return [Line::from(""), Line::from("")];
    }
    let filled = if ratio.is_finite() {
        let fraction = (ratio.max(0.0) / METER_SCALE).clamp(0.0, 1.0);
        (fraction * cells as f64).round() as usize
    } else {
        cells
    }
    .min(cells);

    let filled_cell = theme.glyphs().bar_filled.to_string();
    let bar = Line::from(vec![
        Span::styled(filled_cell.repeat(filled), theme.risk(level)),
        // Smooth groove instead of a hatch, same language as the risk panel.
        Span::styled(" ".repeat(cells - filled), theme.track()),
    ]);

    let mut labels = vec![' '; cells];
    let mut cursor = 0usize;
    for threshold in THRESHOLDS {
        cursor = place_label(&mut labels, threshold, &format!("{threshold:.1}"), cursor);
    }
    let labels: String = labels.into_iter().collect();
    let labels = labels.trim_end().to_owned();
    [bar, Line::from(Span::styled(labels, theme.subtle()))]
}

/// Place a threshold label at its scale position, returning the first free
/// column so the next label cannot butt up against it.
fn place_label(row: &mut [char], threshold: f64, label: &str, cursor: usize) -> usize {
    let cells = row.len();
    let length = label.chars().count();
    if cells < length {
        return cursor;
    }
    let ideal = ((threshold / METER_SCALE) * cells as f64).round() as usize;
    let position = ideal.max(cursor).min(cells - length);
    if position < cursor {
        return cursor;
    }
    for (offset, character) in label.chars().enumerate() {
        if let Some(slot) = row.get_mut(position + offset) {
            *slot = character;
        }
    }
    position + length + 1
}

/// Push one already-prepared card row behind the flame border.
fn push_card_line(
    lines: &mut Vec<Line<'static>>,
    text: &str,
    style: ratatui::style::Style,
    theme: &Theme,
) {
    lines.push(Line::from(vec![
        card_border(theme),
        Span::styled(text.to_owned(), style),
    ]));
}

/// The recommendation card's flame border: one cell plus the hanging gap.
fn card_border(theme: &Theme) -> Span<'static> {
    let glyph = if theme.ascii { "|" } else { "\u{258c}" };
    Span::styled(format!("{glyph} "), theme.accent())
}

/// Push `value` as card rows: wrapped to the indented width, every line
/// (including continuation lines) behind the flame border.
fn push_card_wrapped(
    lines: &mut Vec<Line<'static>>,
    value: &str,
    width: usize,
    style: ratatui::style::Style,
    theme: &Theme,
) {
    for line in wrap_lines(&safe_display(value), width) {
        push_card_line(lines, &line, style, theme);
    }
}

/// Push a labelled advisory as card rows (`latency: …`, `migration: …`).
fn push_card_note(
    lines: &mut Vec<Line<'static>>,
    label: &str,
    value: &str,
    width: usize,
    theme: &Theme,
) {
    let text = format!("{label}: {}", safe_display(value));
    for line in wrap_lines(&text, width) {
        push_card_line(lines, &line, theme.muted(), theme);
    }
}

#[cfg(test)]
mod tui_detail {
    use std::fs;
    use std::path::Path;

    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::buffer::Buffer;

    use orion_scan_core::model::{
        AssetType, Context, Finding, FindingSpec, Method, Recommendation, Risk, RiskLevel,
        ScoredFinding,
    };

    use super::{DetailData, render};
    use crate::tui::source::UNAVAILABLE;
    use crate::ui::console::ColourDepth;
    use crate::ui::theme::{Theme, ThemeId};

    const WIDTH: u16 = 28;
    const HEIGHT: u16 = 33;

    fn scored(path: &str, line: u32) -> ScoredFinding {
        ScoredFinding {
            finding: Finding::new(FindingSpec {
                rule_id: "ORION-ASYM-001".to_owned(),
                path: path.to_owned(),
                line,
                column: 5,
                matched_text: "Rsa::generate(1024)".to_owned(),
                asset_type: AssetType::Algorithm,
                algorithm: "RSA-1024".to_owned(),
                family: "asymmetric".to_owned(),
                key_size_bits: Some(1024),
                quantum_vulnerable: true,
                classically_broken: false,
                confidence: 0.95,
                language: "python".to_owned(),
                method: Method::Regex,
                context: Context::Code,
            })
            .expect("test finding must be valid"),
            risk: Risk::new(0.5, 10.0, 4.5, (0.5 + 10.0) / 4.5, RiskLevel::Critical, true)
                .expect("test risk must be valid"),
            recommendation: Recommendation {
                algorithm: "ML-KEM (FIPS 203)".to_owned(),
                fips_reference: "FIPS 203".to_owned(),
                rationale:
                    "Quantum-resistant key encapsulation replaces RSA key transport without a shared secret."
                        .to_owned(),
                latency_note: "Comparable to RSA key exchange.".to_owned(),
                migration_note: "Requires a hybrid rollout and a key-size review.".to_owned(),
            },
        }
    }

    fn theme(id: ThemeId) -> Theme {
        Theme::resolve(id, None, ColourDepth::TrueColor, false, false)
    }

    fn source_root() -> tempfile::TempDir {
        let directory = tempfile::tempdir().expect("temp dir");
        fs::create_dir_all(directory.path().join("src/auth")).expect("create source tree");
        fs::write(
            directory.path().join("src/auth/login.py"),
            "use crypto;\n\nfn login() {\n    let key = Rsa::generate(1024);\n    let token = sign(key, \"payload\");\n    store(token);\n}\n",
        )
        .expect("write source");
        directory
    }

    fn draw(root: &Path, scored: &ScoredFinding, id: ThemeId) -> Buffer {
        let mut terminal = Terminal::new(TestBackend::new(WIDTH, HEIGHT)).expect("test terminal");
        let data = DetailData { scored, root };
        let theme = theme(id);
        terminal
            .draw(|frame| render(frame, frame.area(), &data, &theme))
            .expect("draw detail");
        terminal.backend().buffer().clone()
    }

    fn buffer_text(buffer: &Buffer) -> String {
        let area = *buffer.area();
        (0..area.height)
            .map(|y| {
                (0..area.width)
                    .map(|x| buffer[(x, y)].symbol())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn colour_name(colour: ratatui::style::Color) -> String {
        match colour {
            ratatui::style::Color::Rgb(r, g, b) => format!("#{r:02X}{g:02X}{b:02X}"),
            ratatui::style::Color::Indexed(index) => format!("indexed({index})"),
            ratatui::style::Color::Reset => "-".to_owned(),
            other => format!("{other:?}"),
        }
    }

    fn snapshot(buffer: &Buffer) -> String {
        let mut out = buffer_text(buffer);
        let mut counts: std::collections::BTreeMap<String, usize> =
            std::collections::BTreeMap::new();
        for cell in buffer.content() {
            let key = format!("fg={} bg={}", colour_name(cell.fg), colour_name(cell.bg));
            *counts.entry(key).or_default() += 1;
        }
        out.push_str("\nstyles:\n");
        for (key, count) in counts {
            out.push_str(&format!("{count:>5} {key}\n"));
        }
        out
    }

    #[test]
    fn tui_detail_pane_shows_every_section() {
        let root = source_root();
        let scored = scored("src/auth/login.py", 4);
        let text = buffer_text(&draw(root.path(), &scored, ThemeId::Dark));

        for expected in [
            "RSA-1024 \u{00b7} 1024 bits",
            "CRITICAL",
            "src/auth/login.py:4:5",
            "regex \u{00b7} code \u{00b7} 95%",
            "MOSCA",
            "X 0.5 \u{00b7} Y 10.0 \u{00b7} Z 4.5",
            "URGENCY 2.33",
            "0.5",
            "0.8",
            "1.0",
            "CODE (line 4)",
            "let key = Rsa",
            "RECOMMENDATION",
            "ML-KEM (FIPS 203)",
            "FIPS 203",
            "latency:",
            "migration:",
            "RULE ORION-ASYM-001",
            "orion explain ORION-ASYM",
        ] {
            assert!(text.contains(expected), "missing {expected:?} in:\n{text}");
        }
        assert!(
            !text.contains('\u{1b}') && !text.contains('\u{202e}'),
            "raw control character reached the pane"
        );
    }

    #[test]
    fn tui_detail_pane_missing_source_shows_the_typed_message() {
        let root = tempfile::tempdir().expect("temp dir");
        let scored = scored("src/auth/gone.py", 4);
        let text = buffer_text(&draw(root.path(), &scored, ThemeId::Dark));
        let visible: String = text
            .chars()
            .map(|character| {
                if character == '\u{2502}' {
                    ' '
                } else {
                    character
                }
            })
            .collect();
        let flat = visible.split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(flat.contains(UNAVAILABLE), "missing message: {text}");
    }

    #[test]
    fn tui_detail_pane_renders_hostile_source_as_visible_text() {
        let root = tempfile::tempdir().expect("temp dir");
        fs::create_dir_all(root.path().join("src")).expect("create src");
        fs::write(root.path().join("src/hostile.py"), "\u{1b}[31m\u{202e}\n")
            .expect("write source");
        let scored = scored("src/hostile.py", 1);
        let text = buffer_text(&draw(root.path(), &scored, ThemeId::Dark));

        assert!(text.contains("^[[31m"), "ESC not visible: {text}");
        assert!(text.contains("\\u{202e}"), "bidi not visible: {text}");
        assert!(!text.contains('\u{1b}'), "raw escape reached the pane");
        assert!(!text.contains('\u{202e}'), "raw bidi reached the pane");
    }

    #[test]
    fn tui_detail_pane_snapshot_dark() {
        let root = source_root();
        let scored = scored("src/auth/login.py", 4);
        let buffer = draw(root.path(), &scored, ThemeId::Dark);
        insta::assert_snapshot!("tui_detail_pane_dark", snapshot(&buffer));
    }

    #[test]
    fn tui_detail_pane_snapshot_light() {
        let root = source_root();
        let scored = scored("src/auth/login.py", 4);
        let buffer = draw(root.path(), &scored, ThemeId::Light);
        insta::assert_snapshot!("tui_detail_pane_light", snapshot(&buffer));
    }
}
