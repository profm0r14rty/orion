//! The findings table: RISK, ALGORITHM, WHERE, KEY, NIST TARGET.
//!
//! The screen module pre-slices rows through [`crate::tui::screens::dashboard::view::visible_window`],
//! so this widget only ever builds the `Row`s it will render — a table with a
//! thousand hidden rows allocates what fits, not the whole scan. The
//! selection pointer and the scrollbar follow the same slice.
//!
//! Every cell that carries scanned data (algorithm, path, recommendation)
//! goes through [`safe_display`] before it reaches a [`Span`].

use ratatui::Frame;
use ratatui::layout::{Alignment, Constraint, Direction, Layout, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::{
    Block, Cell, HighlightSpacing, Paragraph, Row, Scrollbar, ScrollbarOrientation, ScrollbarState,
    Table, TableState,
};

use orion_scan_core::model::ScoredFinding;

use crate::tui::screens::dashboard::widgets::risk_panel::risk_word;
use crate::tui::screens::dashboard::widgets::summary;
use crate::ui::sanitize::safe_display;
use crate::ui::theme::Theme;
use crate::ui::{ellipsis, truncate_end, truncate_middle};

/// Fixed column widths; WHERE takes the remainder. Sized so a 120-column
/// wide layout still gives WHERE ten-plus columns after both fixed panes.
const RISK_COLUMN: u16 = 10;
/// The RISK column grows two cells in ASCII mode (`[x] CRITICAL`).
const RISK_COLUMN_ASCII: u16 = 12;
const ALGORITHM_COLUMN: u16 = 16;
const KEY_COLUMN: u16 = 4;
const NIST_COLUMN: u16 = 18;
/// The smallest WHERE column the table will squeeze into before it drops
/// NIST TARGET instead.
const WHERE_MIN: u16 = 10;

/// Which columns the current layout shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RowLayout {
    /// Include the KEY and NIST TARGET columns (medium and wide layouts).
    pub key_and_nist: bool,
}

/// Where the rendered slice sits inside the full filtered set.
#[derive(Debug, Clone, Copy)]
pub struct Slice {
    /// Global row index of the first rendered row.
    pub first: usize,
    /// Number of rows in the full filtered set.
    pub total: usize,
    /// Globally selected row, if any.
    pub selected: Option<usize>,
}

/// Cells of the reserved left gutter holding the two-cell flame selection
/// bar (see [`summary::draw_selection_bar`]).
pub(crate) const SELECTION_BAR_CELLS: u16 = 2;

/// Draw the findings table (header + the given rows + scrollbar).
///
/// `rows` is exactly the visible slice; `slice` places it inside the full
/// filtered set for the scrollbar and the selection highlight. The selected
/// row carries [`Theme::selected_row`] (surface-hi lift plus bold) and a
/// two-cell flame bar at the row's left edge; cell colours — including the
/// risk hues — are never overridden, so the row's risk stays visible.
pub fn render(
    frame: &mut Frame,
    area: Rect,
    rows: &[&ScoredFinding],
    slice: Slice,
    layout: RowLayout,
    theme: &Theme,
) {
    if area.width < 4 || area.height == 0 {
        return;
    }
    let [body, _gutter] = Layout::new(
        Direction::Horizontal,
        [Constraint::Min(3), Constraint::Length(1)],
    )
    .areas(area);

    let (widths, show_nist) = column_widths(
        body.width.saturating_sub(SELECTION_BAR_CELLS),
        layout,
        theme.ascii,
    );
    let constraints: Vec<Constraint> = if layout.key_and_nist {
        let columns = if show_nist { 5 } else { 4 };
        widths[..columns]
            .iter()
            .map(|&w| Constraint::Length(w))
            .collect()
    } else {
        widths[..3].iter().map(|&w| Constraint::Length(w)).collect()
    };
    let table = Table::new(
        rows.iter()
            .map(|scored| row(scored, widths, layout, show_nist, theme)),
        constraints,
    )
    .header(header_row(widths, layout, show_nist, theme))
    .column_spacing(1)
    .row_highlight_style(theme.selected_row())
    .highlight_symbol("  ")
    .highlight_spacing(HighlightSpacing::Always);

    let mut state = TableState::new();
    let mut selected_local = None;
    if let Some(global) = slice.selected {
        let local = global.saturating_sub(slice.first);
        if local < rows.len() {
            state.select(Some(local));
            selected_local = Some(local);
        }
    }
    frame.render_stateful_widget(table, body, &mut state);
    if let Some(local) = selected_local {
        summary::draw_selection_bar(frame, body, local, theme);
    }

    if slice.total > rows.len() {
        let position = slice.selected.unwrap_or(slice.first).min(slice.total - 1);
        let mut scrollbar = ScrollbarState::new(slice.total)
            .viewport_content_length(rows.len().max(1))
            .position(position);
        frame.render_stateful_widget(
            Scrollbar::new(ScrollbarOrientation::VerticalRight)
                .begin_symbol(None)
                .end_symbol(None)
                .thumb_symbol(if theme.ascii { "#" } else { "\u{2503}" })
                .track_symbol(Some(if theme.ascii { "." } else { "\u{2502}" }))
                .thumb_style(theme.accent())
                .track_style(theme.border()),
            area,
            &mut scrollbar,
        );
    }
}

/// Concrete column widths for the available table width (already reduced by
/// the selection bar gutter); WHERE gets the remainder. `NIST TARGET` joins
/// only when it still leaves WHERE a readable column — a 120-terminal's wide
/// table is such a squeeze that the location beats the target.
fn column_widths(width: u16, layout: RowLayout, ascii: bool) -> ([u16; 5], bool) {
    let risk = if ascii {
        RISK_COLUMN_ASCII
    } else {
        RISK_COLUMN
    };
    if !layout.key_and_nist {
        let where_width = width.saturating_sub(risk + ALGORITHM_COLUMN + 2).max(4);
        return (
            [risk, ALGORITHM_COLUMN, where_width, KEY_COLUMN, NIST_COLUMN],
            false,
        );
    }
    // Columns without NIST: RISK, ALGORITHM, WHERE, KEY and three gaps.
    let base = risk + ALGORITHM_COLUMN + KEY_COLUMN + 3;
    let show_nist = width.saturating_sub(base + WHERE_MIN + 1) >= NIST_COLUMN;
    let fixed = if show_nist {
        base + NIST_COLUMN + 1
    } else {
        base
    };
    let where_width = width.saturating_sub(fixed).max(4);
    (
        [risk, ALGORITHM_COLUMN, where_width, KEY_COLUMN, NIST_COLUMN],
        show_nist,
    )
}

/// The styled header row.
fn header_row(widths: [u16; 5], layout: RowLayout, show_nist: bool, theme: &Theme) -> Row<'static> {
    let [risk, algorithm, location, key, nist] = widths;
    let mut cells = vec![
        header_cell("RISK", risk, theme),
        header_cell("ALGORITHM", algorithm, theme),
        header_cell("WHERE", location, theme),
    ];
    if layout.key_and_nist {
        cells.push(header_cell("KEY", key, theme));
        if show_nist {
            cells.push(header_cell("NIST TARGET", nist, theme));
        }
    }
    Row::new(cells)
}

fn header_cell(label: &str, width: u16, theme: &Theme) -> Cell<'static> {
    let text = truncate_end(label, usize::from(width), ellipsis(theme.ascii));
    Cell::from(Line::from(Span::styled(text, theme.subtle())))
}

/// Build one styled row for a finding.
fn row(
    scored: &ScoredFinding,
    widths: [u16; 5],
    layout: RowLayout,
    show_nist: bool,
    theme: &Theme,
) -> Row<'static> {
    let [_risk, algorithm, location, key, nist] = widths;
    // The RISK column width only shapes `column_widths`; the cell carries its
    // own glyph + word and ratatui clips it to the column.
    let level = scored.risk.level;
    let risk_cell = Line::from(vec![
        Span::styled(theme.glyph(level), theme.risk(level)),
        Span::raw(" "),
        Span::styled(risk_word(level), theme.risk(level)),
    ]);
    let algorithm_cell = truncate_end(
        &safe_display(&scored.finding.algorithm),
        usize::from(algorithm),
        ellipsis(theme.ascii),
    );
    let where_cell = format!(
        "{}:{}",
        safe_display(&scored.finding.path),
        scored.finding.line
    );
    let where_cell = truncate_middle(&where_cell, usize::from(location), ellipsis(theme.ascii));
    let key_cell = scored
        .finding
        .key_size_bits
        .map_or_else(|| "-".to_owned(), |bits| bits.to_string());
    let nist_cell = truncate_end(
        &safe_display(&scored.recommendation.algorithm),
        usize::from(nist),
        ellipsis(theme.ascii),
    );

    let mut cells = vec![
        Cell::from(risk_cell),
        Cell::from(Span::styled(algorithm_cell, theme.text())),
        Cell::from(Span::styled(where_cell, theme.muted())),
    ];
    if layout.key_and_nist {
        cells.push(Cell::from(Span::styled(
            truncate_end(&key_cell, usize::from(key), ellipsis(theme.ascii)),
            theme.text(),
        )));
        if show_nist {
            cells.push(Cell::from(Span::styled(nist_cell, theme.muted())));
        }
    }
    Row::new(cells)
}

/// The friendly panel shown instead of rows when the slice is empty.
///
/// `safe` is the number of quantum-safe findings the scan recorded; a scan
/// with no findings at all reads as clean, while a scan whose rows the active
/// filter hid says how to clear it. `filter_dimension` names an active
/// `Enter`-jump column filter ("algorithm"/"path") when one is set.
pub fn render_empty(
    frame: &mut Frame,
    area: Rect,
    total_findings: usize,
    safe: usize,
    filter_dimension: Option<&str>,
    theme: &Theme,
) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let block = Block::bordered()
        .border_style(theme.border())
        .style(theme.text());
    let (title, hint) = if total_findings == 0 {
        (
            "No quantum-vulnerable cryptography found.".to_owned(),
            format!(
                "{safe} quantum-safe item{} recorded by the scan",
                if safe == 1 { "" } else { "s" }
            ),
        )
    } else {
        let hint = match filter_dimension {
            Some(dimension) => format!("press Esc to clear the {dimension} filter"),
            None => "press f to cycle the risk filter".to_owned(),
        };
        ("No findings match.".to_owned(), hint)
    };
    let lines = vec![
        Line::from(Span::styled(title, theme.muted())),
        Line::from(Span::styled(hint, theme.subtle())),
    ];
    frame.render_widget(
        Paragraph::new(lines)
            .block(block)
            .alignment(Alignment::Center),
        area,
    );
}
