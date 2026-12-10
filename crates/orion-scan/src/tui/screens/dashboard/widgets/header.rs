//! The header row: wordmark, scan summary, findings counts and the help
//! hint.
//!
//! The wordmark is the text lockup `{o}rion.` drawn as styled spans — the
//! braces and the dot carry the accent, the bracketed `o` is muted and
//! `rion` is body text, the same roles as [`crate::tui::logo::render_fallback`].
//! The target label comes from the scanned path or URL and is therefore
//! attacker-controlled: it is always rendered through `safe_display`,
//! middle-truncated so the tail of a long path stays readable. The counts
//! are pure numbers and right-align against `? help`; below 24 columns of
//! remaining space they step out (the risk panel already counts).

use std::time::Duration;

use ratatui::Frame;
use ratatui::layout::{Alignment, Constraint, Layout, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use crate::ui::sanitize::safe_display;
use crate::ui::theme::Theme;
use crate::ui::{display_width, ellipsis, truncate_middle};

/// The columns the right-aligned help hint reserves.
const HINT_WIDTH: u16 = 8;
/// The wordmark is eight cells wide: `{o}rion.`
const WORDMARK_WIDTH: usize = 8;

/// Everything the header shows for one scan.
#[derive(Debug, Clone, Copy)]
pub struct HeaderInfo<'a> {
    /// The scan target label (sanitised before drawing).
    pub target: &'a str,
    /// Files the completed scan walked.
    pub files: u64,
    /// Wall-clock scan duration.
    pub duration: Duration,
    /// The resolved theme tag, lowercase (`dark` or `light`).
    pub theme_tag: &'a str,
    /// Findings the dashboard currently shows.
    pub findings: usize,
    /// Findings among them that Shor or Grover breaks.
    pub quantum_vulnerable: usize,
}

/// Draw the header line into `area` (one row).
pub fn render(frame: &mut Frame, area: Rect, info: &HeaderInfo<'_>, theme: &Theme) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let counts = format!(
        "{} findings, {} quantum-vulnerable",
        info.findings, info.quantum_vulnerable
    );
    let counts_width = u16::try_from(display_width(&counts)).unwrap_or(u16::MAX);
    let reserve = counts_width.saturating_add(HINT_WIDTH).saturating_add(2);
    // A terminal this narrow cannot carry both halves honestly; the risk
    // panel already counts, so the help hint alone keeps its row.
    if area.width.saturating_sub(reserve) < 24 {
        frame.render_widget(
            Paragraph::new("? help")
                .style(theme.subtle())
                .alignment(Alignment::Right),
            area,
        );
        return;
    }
    let [left, middle, right] = Layout::horizontal([
        Constraint::Fill(1),
        Constraint::Length(counts_width),
        Constraint::Length(HINT_WIDTH),
    ])
    .areas(area);

    frame.render_widget(
        Paragraph::new(header_line(info, theme, left.width)).style(theme.text()),
        left,
    );
    frame.render_widget(
        Paragraph::new(counts)
            .style(theme.muted())
            .alignment(Alignment::Right),
        middle,
    );
    frame.render_widget(
        Paragraph::new("? help")
            .style(theme.subtle())
            .alignment(Alignment::Right),
        right,
    );
}

/// Build the left-hand line: wordmark, target, file count, duration and the
/// theme tag. `width` is the columns available to this line; the target is
/// middle-truncated so the whole line fits.
fn header_line<'a>(info: &HeaderInfo<'a>, theme: &'a Theme, width: u16) -> Line<'a> {
    let mut spans = wordmark_spans(theme);

    let files = format!(
        "{} file{}",
        info.files,
        if info.files == 1 { "" } else { "s" }
    );
    let duration = format_duration(info.duration);
    let metadata = [files.as_str(), duration.as_str(), info.theme_tag];
    let metadata_width: usize = metadata.iter().map(|text| display_width(text) + 2).sum();

    let budget = usize::from(width)
        .saturating_sub(WORDMARK_WIDTH)
        .saturating_sub(metadata_width)
        .saturating_sub(2);
    let target = safe_display(info.target);
    let shown_target = truncate_middle(&target, budget.max(3), ellipsis(theme.ascii));

    spans.push(Span::raw("  "));
    spans.push(Span::styled(shown_target, theme.text()));
    for text in metadata {
        spans.push(Span::raw("  "));
        spans.push(Span::styled(text.to_owned(), theme.muted()));
    }
    Line::from(spans)
}

/// The `{o}rion.` lockup as styled spans.
fn wordmark_spans<'a>(theme: &'a Theme) -> Vec<Span<'a>> {
    vec![
        Span::styled("{", theme.accent()),
        Span::styled("o", theme.muted()),
        Span::styled("}", theme.accent()),
        Span::styled("rion", theme.text()),
        Span::styled(".", theme.accent()),
    ]
}

/// Human duration for the header: `950ms`, `1.2s`, `1m 04s`.
#[must_use]
pub fn format_duration(elapsed: Duration) -> String {
    let seconds = elapsed.as_secs_f64();
    if seconds < 1.0 {
        return format!("{}ms", elapsed.as_millis());
    }
    if seconds < 60.0 {
        return format!("{seconds:.1}s");
    }
    let whole = elapsed.as_secs();
    format!("{}m {:02}s", whole / 60, whole % 60)
}
