//! The results dashboard: the E-design main screen.
//!
//! Three layout modes share one chrome — header, tab bar, body, hint footer:
//!
//! * **wide** (≥120 columns): risk panel, findings table and the detail pane;
//! * **medium** (≥90): risk panel, findings table and the detail pane below it;
//! * **narrow** (≥60): a one-line risk strip above a three-column table, with
//!   the detail pane opening full screen on `Enter`;
//! * under 60x18: a centred resize message and nothing else.
//!
//! Since E9 all five tabs are live: the Findings tab keeps the layout above,
//! while the Algorithms, Files, Mosca and Rules tabs use the whole body
//! right of the risk panel, reached with `Tab`, `Shift-Tab` or `1`..`5`.
//! Algorithms and Files split that body like Findings does — their list in
//! the table column and an instance pane in the detail column — so no tab
//! ever shows an empty pane.
//!
//! [`Dashboard`] is the screen's animation clock, advanced by the event loop
//! exactly like [`crate::tui::splash::Splash`]: bars grow from zero over 400 ms
//! on first show and re-animate over 150 ms when the risk filter or sort
//! changes, counts tick up with the same eased progress, and the tab
//! underline glides over 120 ms. With motion off every progress is 1.0 and
//! the drawn frame is the settled design. All row slicing happens through
//! [`view::visible_window`], so a frame builds only the rows it can show.

pub mod aggregate;
pub mod view;
pub mod widgets;

use std::path::Path;
use std::time::Duration;

use ratatui::Frame;
use ratatui::layout::{Alignment, Constraint, Direction, Layout, Rect};
use ratatui::widgets::{Block, Paragraph};

use orion_scan_core::model::{RiskLevel, ScoredFinding};
use orion_scan_core::rules::RuleSet;

use crate::ui::theme::Theme;

use aggregate::WhatIf;
use view::{
    LayoutMode, RiskFilter, SortMode, Tab, layout_mode, medium_detail_rows, visible_window,
};
use widgets::algorithms;
use widgets::detail::{self, DetailData};
use widgets::files;
use widgets::findings_table::{self, RowLayout};
use widgets::footer::{self, TabHints};
use widgets::header::{self, HeaderInfo};
use widgets::risk_panel;
use widgets::rules;
use widgets::tabs;
use widgets::whatif;

/// Bars grow from zero over this window on first show.
pub const BAR_GROW: Duration = Duration::from_millis(400);
/// Bars and counts re-animate over this window after a filter or sort change.
pub const BAR_REFILTER: Duration = Duration::from_millis(150);
/// The tab underline glides for this long (motion only).
pub const TAB_GLIDE: Duration = Duration::from_millis(120);

/// The Mosca what-if inputs of one frame: slider state plus, when an
/// override is active, the scan's original findings as the comparison
/// baseline. `baseline` is `None` exactly when the active findings slice
/// still carries the scan's original risk values.
#[derive(Debug, Default)]
pub struct WhatIfData<'a> {
    /// The slider values and focus.
    pub sliders: WhatIf,
    /// The original (unadjusted) findings, present while an override is on.
    pub baseline: Option<&'a [ScoredFinding]>,
}

/// Everything the dashboard paints for one frame, decided by the state
/// machine. The strings are untrusted and sanitised by the widgets.
#[derive(Debug)]
pub struct DashboardData<'a> {
    /// Header inputs (target label, file count, duration, theme tag).
    pub header: HeaderInfo<'a>,
    /// Findings of the completed scan — the what-if adjusted slice while
    /// an override is active, the scan's own findings otherwise.
    pub findings: &'a [ScoredFinding],
    /// The derived view: filter, sort and row order.
    pub view: &'a view::View,
    /// The scan root used to resolve the selected finding's source.
    pub root: &'a Path,
    /// The selected finding id, as stored by the state machine.
    pub selected: Option<&'a str>,
    /// Whether the narrow layout is showing the full-screen detail pane.
    pub detail_open: bool,
    /// The active tab index.
    pub tab: usize,
    /// The rules that produced the scan, for the Rules tab.
    pub rules: Option<&'a RuleSet>,
    /// The Mosca what-if tab inputs.
    pub whatif: WhatIfData<'a>,
    /// The selected row of the active summary tab (ignored by Findings,
    /// whose selection is the finding id above).
    pub summary_selected: usize,
}

/// The rectangles one size produces, computed once per frame and reused by
/// the tests that pin them against [`view::findings_rows`].
#[derive(Debug, Clone, Copy)]
pub struct Areas {
    /// Header row.
    pub header: Rect,
    /// Tab labels plus their underline row.
    pub tabs: Rect,
    /// Risk panel column (or the narrow strip row).
    pub panel: Rect,
    /// Findings table column.
    pub table: Rect,
    /// Detail pane: right column in wide, below the table in medium.
    pub detail: Option<Rect>,
    /// Per-tab hint line along the bottom.
    pub footer: Rect,
}

/// Split `area` into the chrome and body rectangles for one layout mode.
#[must_use]
pub fn split(mode: LayoutMode, area: Rect) -> Areas {
    let [header, tabs, body, footer] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(2),
        Constraint::Fill(1),
        Constraint::Length(1),
    ])
    .areas(area);
    match mode {
        LayoutMode::TooSmall => Areas {
            header,
            tabs,
            panel: Rect::ZERO,
            table: Rect::ZERO,
            detail: None,
            footer,
        },
        LayoutMode::Wide => {
            let areas = Layout::new(
                Direction::Horizontal,
                [
                    Constraint::Length(view::RISK_PANEL_COLUMNS),
                    Constraint::Fill(1),
                    Constraint::Length(view::DETAIL_COLUMNS),
                ],
            )
            .split(body);
            Areas {
                header,
                tabs,
                panel: areas[0],
                table: areas[1],
                detail: Some(areas[2]),
                footer,
            }
        }
        LayoutMode::Medium => {
            let [panel, body] = Layout::new(
                Direction::Horizontal,
                [
                    Constraint::Length(view::RISK_PANEL_COLUMNS),
                    Constraint::Fill(1),
                ],
            )
            .areas(body);
            let [table, detail] = Layout::new(
                Direction::Vertical,
                [
                    Constraint::Fill(1),
                    Constraint::Length(medium_detail_rows(area.height)),
                ],
            )
            .areas(body);
            Areas {
                header,
                tabs,
                panel,
                table,
                detail: Some(detail),
                footer,
            }
        }
        LayoutMode::Narrow => {
            let [strip, table] =
                Layout::vertical([Constraint::Length(1), Constraint::Fill(1)]).areas(body);
            Areas {
                header,
                tabs,
                panel: strip,
                table,
                detail: None,
                footer,
            }
        }
    }
}

/// The screen's animation clock. It owns no data: every frame is drawn from
/// the [`DashboardData`] the caller supplies.
#[derive(Debug)]
pub struct Dashboard {
    motion: bool,
    bar_elapsed: Duration,
    growing: bool,
    last_controls: Option<(SortMode, RiskFilter)>,
    glide_elapsed: Duration,
    tab_from: usize,
    tab_to: Option<usize>,
}

impl Dashboard {
    /// Build a dashboard clock. With `motion` false every progress is 1.0.
    #[must_use]
    pub const fn new(motion: bool) -> Self {
        Self {
            motion,
            bar_elapsed: Duration::ZERO,
            growing: true,
            last_controls: None,
            glide_elapsed: TAB_GLIDE,
            tab_from: Tab::Findings.index(),
            tab_to: None,
        }
    }

    /// Update the animation gate after the `m` global toggle.
    pub const fn set_motion(&mut self, motion: bool) {
        self.motion = motion;
    }

    /// Whether the next frames would visibly change: a bar grow/re-filter or
    /// a tab underline still gliding. The event loop uses this to choose
    /// between a 33 ms tick and the idle wait.
    #[must_use]
    pub fn is_animating(&self) -> bool {
        if !self.motion {
            return false;
        }
        let bar_window = if self.growing { BAR_GROW } else { BAR_REFILTER };
        self.bar_elapsed < bar_window || self.glide_elapsed < TAB_GLIDE
    }

    /// Advance the clock by `dt` and draw one frame.
    pub fn frame(
        &mut self,
        frame: &mut Frame,
        data: &DashboardData<'_>,
        theme: &Theme,
        dt: Duration,
    ) {
        let area = frame.area();
        frame.render_widget(Block::new().style(theme.canvas()), area);

        let mode = layout_mode(area.width, area.height);
        if mode == LayoutMode::TooSmall {
            frame.render_widget(
                Paragraph::new("terminal too small — resize to at least 60x18")
                    .style(theme.subtle())
                    .alignment(Alignment::Center),
                area,
            );
            return;
        }

        // Detect a filter/sort change: the bars replay over the short window.
        if self.motion
            && self
                .last_controls
                .is_some_and(|controls| controls != (data.view.sort, data.view.risk_filter))
        {
            self.bar_elapsed = Duration::ZERO;
            self.growing = false;
        }
        self.last_controls = Some((data.view.sort, data.view.risk_filter));

        // Detect a tab change so the underline glides from the old slot.
        if self.tab_to != Some(data.tab) {
            self.tab_from = self.tab_to.unwrap_or(data.tab);
            self.tab_to = Some(data.tab);
            self.glide_elapsed = if self.motion {
                Duration::ZERO
            } else {
                TAB_GLIDE
            };
        }
        if self.motion {
            self.bar_elapsed = self.bar_elapsed.saturating_add(dt);
            self.glide_elapsed = self.glide_elapsed.saturating_add(dt);
        }
        let bar = if self.motion {
            let window = if self.growing { BAR_GROW } else { BAR_REFILTER };
            ease_out(ratio(self.bar_elapsed, window))
        } else {
            1.0
        };
        let glide = if self.motion {
            ratio(self.glide_elapsed, TAB_GLIDE)
        } else {
            1.0
        };

        let areas = split(mode, area);
        if mode == LayoutMode::Narrow && data.detail_open {
            draw_narrow_detail(frame, area, data, theme);
            return;
        }
        header::render(frame, areas.header, &data.header, theme);
        tabs::render(frame, areas.tabs, data.tab, self.tab_from, glide, theme);
        draw_body(frame, areas, data, mode, bar, theme);
        footer::render(
            frame,
            areas.footer,
            TabHints::for_tab(Tab::from_index(data.tab), mode),
            theme,
        );
    }
}

/// Full-screen detail for the narrow layout.
fn draw_narrow_detail(frame: &mut Frame, area: Rect, data: &DashboardData<'_>, theme: &Theme) {
    match selected_finding(data) {
        Some(scored) => detail::render(
            frame,
            area,
            &DetailData {
                scored,
                root: data.root,
            },
            theme,
        ),
        None => detail::render_empty(frame, area, theme),
    }
}

/// The scored finding the state machine selected, resolved through the view.
fn selected_finding<'a>(data: &'a DashboardData<'_>) -> Option<&'a ScoredFinding> {
    let id = data.selected?;
    data.findings.iter().find(|scored| scored.finding.id == id)
}

/// Paint the active tab's body into the already-split areas.
fn draw_body(
    frame: &mut Frame,
    areas: Areas,
    data: &DashboardData<'_>,
    mode: LayoutMode,
    bar: f64,
    theme: &Theme,
) {
    if mode == LayoutMode::TooSmall {
        return;
    }
    let findings: Vec<&ScoredFinding> = data
        .view
        .indices
        .iter()
        .filter_map(|&index| data.findings.get(index))
        .collect();
    let selected = data
        .selected
        .and_then(|id| findings.iter().position(|scored| scored.finding.id == id));

    match mode {
        LayoutMode::Wide | LayoutMode::Medium => {
            risk_panel::render(frame, areas.panel, &findings, bar, theme);
        }
        LayoutMode::Narrow => {
            risk_panel::render_strip(frame, areas.panel, &findings, bar, theme);
        }
        LayoutMode::TooSmall => {}
    }

    match Tab::from_index(data.tab) {
        None | Some(Tab::Findings) => {
            draw_table(
                frame,
                areas.table,
                data,
                findings.len(),
                selected,
                mode != LayoutMode::Narrow,
                theme,
            );
            if let Some(area) = areas.detail {
                match selected.and_then(|row| findings.get(row)).copied() {
                    Some(scored) => detail::render(
                        frame,
                        area,
                        &DetailData {
                            scored,
                            root: data.root,
                        },
                        theme,
                    ),
                    None => detail::render_empty(frame, area, theme),
                }
            }
        }
        Some(tab) => {
            // Findings' detail column doubles as the summary tabs' right
            // pane; Mosca and Rules paint into the merged body themselves.
            let body = summary_area(&areas);
            match tab {
                Tab::Algorithms => {
                    let rows = aggregate::algorithm_rows(
                        data.findings
                            .iter()
                            .filter(|scored| data.view.matches_text(scored)),
                    )
                    .len();
                    let row = clamped(data.summary_selected, rows);
                    algorithms::render(frame, areas.table, data.findings, data.view, row, theme);
                    if let Some(area) = areas.detail {
                        algorithms::render_pane(frame, area, data.findings, data.view, row, theme);
                    }
                }
                Tab::Files => {
                    let rows = aggregate::file_rows(
                        data.findings
                            .iter()
                            .filter(|scored| data.view.matches_text(scored)),
                    )
                    .len();
                    let row = clamped(data.summary_selected, rows);
                    files::render(frame, areas.table, data.findings, data.view, row, theme);
                    if let Some(area) = areas.detail {
                        files::render_pane(frame, area, data.findings, data.view, row, theme);
                    }
                }
                Tab::Mosca => {
                    whatif::render(
                        frame,
                        body,
                        &whatif::WhatIfView {
                            sliders: data.whatif.sliders,
                            baseline: data.whatif.baseline.unwrap_or(data.findings),
                            adjusted: data.findings,
                            selected: selected_finding(data),
                        },
                        theme,
                    );
                }
                Tab::Rules => {
                    let rows = data.rules.map_or(0, |ruleset| {
                        aggregate::rule_rows_matching(
                            ruleset,
                            data.findings
                                .iter()
                                .filter(|scored| data.view.matches_text(scored)),
                            &data.view.text,
                        )
                        .len()
                    });
                    rules::render(
                        frame,
                        body,
                        data.rules,
                        data.findings,
                        data.view,
                        clamped(data.summary_selected, rows),
                        theme,
                    );
                }
                Tab::Findings => {}
            }
        }
    }
}

/// The body rectangle a summary tab gets: table ∪ detail in the side-by-side
/// modes, the table below the strip in the narrow one.
fn summary_area(areas: &Areas) -> Rect {
    match areas.detail {
        Some(detail) => areas.table.union(detail),
        None => areas.table,
    }
}

/// The table rectangle a tab's pointer hit-testing uses, including its header
/// row. `Mosca` has no row list and a too-small terminal paints no table, so
/// both return `None`. The Algorithms and Files lists live in the table
/// column (their instance pane is not clickable), and `Rules` splits its
/// merged body internally.
#[must_use]
pub fn list_area(tab: Tab, mode: LayoutMode, area: Rect) -> Option<Rect> {
    if mode == LayoutMode::TooSmall {
        return None;
    }
    let areas = split(mode, area);
    match tab {
        Tab::Findings | Tab::Algorithms | Tab::Files => Some(areas.table),
        Tab::Mosca => None,
        Tab::Rules => Some(rules::table_area(summary_area(&areas))),
    }
}

/// Clamp a stored row index into a row set; `None` when there is nothing.
#[must_use]
fn clamped(row: usize, total: usize) -> Option<usize> {
    if total == 0 {
        None
    } else {
        Some(row.min(total - 1))
    }
}

/// Slice the visible rows and hand them to the table widget.
fn draw_table(
    frame: &mut Frame,
    area: Rect,
    data: &DashboardData<'_>,
    visible_total: usize,
    selected: Option<usize>,
    key_and_nist: bool,
    theme: &Theme,
) {
    if visible_total == 0 {
        let safe = data
            .findings
            .iter()
            .filter(|scored| scored.risk.level == RiskLevel::QuantumSafe)
            .count();
        findings_table::render_empty(
            frame,
            area,
            data.findings.len(),
            safe,
            data.view.filter.dimension(),
            theme,
        );
        return;
    }
    let rows = usize::from(area.height.saturating_sub(1));
    let (start, end) = visible_window(visible_total, selected, rows);
    let slice: Vec<&ScoredFinding> = (start..end)
        .filter_map(|row| {
            data.view
                .indices
                .get(row)
                .and_then(|&index| data.findings.get(index))
        })
        .collect();
    findings_table::render(
        frame,
        area,
        &slice,
        findings_table::Slice {
            first: start,
            total: visible_total,
            selected,
        },
        RowLayout { key_and_nist },
        theme,
    );
}

/// A quadratic ease-out: fast start, calm landing.
#[must_use]
pub fn ease_out(progress: f64) -> f64 {
    let t = progress.clamp(0.0, 1.0);
    1.0 - (1.0 - t) * (1.0 - t)
}

/// `elapsed / window`, clamped to 1.0.
fn ratio(elapsed: Duration, window: Duration) -> f64 {
    if window.is_zero() {
        return 1.0;
    }
    (f64::from(u32::try_from(elapsed.as_millis()).unwrap_or(u32::MAX))
        / f64::from(window.as_millis() as u32))
    .clamp(0.0, 1.0)
}

#[cfg(test)]
pub(crate) mod test_support {
    //! Finding builders shared by the dashboard tests and the
    //! `commands::tui` draw tests.

    use std::path::Path;

    use orion_scan_core::model::{
        AssetType, Context, Finding, FindingSpec, Method, Recommendation, Risk, RiskLevel,
        ScanReport, ScoredFinding,
    };
    use orion_scan_core::risk::{RiskOptions, score};
    use orion_scan_core::rules::RuleSet;
    use orion_scan_core::scan::ScanRequest;

    /// One scored finding with a hand-picked level.
    #[must_use]
    pub(crate) fn scored(
        path: &str,
        line: u32,
        algorithm: &str,
        family: &str,
        level: RiskLevel,
    ) -> ScoredFinding {
        let urgency = match level {
            RiskLevel::Critical => 2.0,
            RiskLevel::High => 0.9,
            RiskLevel::Medium => 0.6,
            RiskLevel::Low => 0.2,
            RiskLevel::QuantumSafe => 0.0,
        };
        ScoredFinding {
            finding: Finding::new(FindingSpec {
                rule_id: format!("ORION-{family}-001").to_uppercase(),
                path: path.to_owned(),
                line,
                column: 1,
                matched_text: algorithm.to_owned(),
                asset_type: AssetType::Algorithm,
                algorithm: algorithm.to_owned(),
                family: family.to_owned(),
                key_size_bits: Some(1024),
                quantum_vulnerable: level != RiskLevel::QuantumSafe,
                classically_broken: false,
                confidence: 1.0,
                language: "python".to_owned(),
                method: Method::Regex,
                context: Context::Code,
            })
            .expect("test finding must be valid"),
            risk: Risk::new(1.0, 5.0, 10.0, urgency, level, urgency >= 1.0)
                .expect("test risk must be valid"),
            recommendation: Recommendation {
                algorithm: match level {
                    RiskLevel::QuantumSafe => algorithm.to_owned(),
                    _ => "ML-KEM (FIPS 203)".to_owned(),
                },
                fips_reference: "FIPS 203".to_owned(),
                rationale: "Quantum-resistant key encapsulation.".to_owned(),
                latency_note: "Comparable.".to_owned(),
                migration_note: "Replace.".to_owned(),
            },
        }
    }

    /// Six crafted findings, one per risk level plus a repeat critical.
    #[must_use]
    pub(crate) fn sample_findings() -> Vec<ScoredFinding> {
        vec![
            scored(
                "legacy/rsa.py",
                12,
                "RSA-1024",
                "asymmetric",
                RiskLevel::Critical,
            ),
            scored(
                "payments/card.py",
                88,
                "RSA-1024",
                "asymmetric",
                RiskLevel::Critical,
            ),
            scored(
                "tokens/signing.js",
                7,
                "ECDSA-P256",
                "signature",
                RiskLevel::High,
            ),
            scored(
                "auth/session.py",
                44,
                "DH-2048",
                "exchange",
                RiskLevel::Medium,
            ),
            scored("legacy/dh.go", 90, "RSA-4096", "asymmetric", RiskLevel::Low),
            scored(
                "quantum/pqc.py",
                2,
                "ML-KEM-768",
                "pqc-kem",
                RiskLevel::QuantumSafe,
            ),
        ]
    }

    /// The header block the dashboard tests draw: counts derived from
    /// `findings` themselves.
    #[must_use]
    pub(crate) fn header_info<'a>(
        findings: &'a [ScoredFinding],
        target: &'a str,
        files: u64,
        theme_tag: &'a str,
        duration: std::time::Duration,
    ) -> crate::tui::screens::dashboard::widgets::header::HeaderInfo<'a> {
        crate::tui::screens::dashboard::widgets::header::HeaderInfo {
            target,
            files,
            duration,
            theme_tag,
            findings: findings.len(),
            quantum_vulnerable: findings
                .iter()
                .filter(|scored| scored.finding.quantum_vulnerable)
                .count(),
        }
    }

    /// Names and snippets that try to smuggle terminal control codes.
    #[must_use]
    pub(crate) fn hostile_findings() -> Vec<ScoredFinding> {
        vec![
            scored(
                "[bold red]x[/].py",
                12,
                "RSA-1024",
                "asym",
                RiskLevel::Critical,
            ),
            scored(
                "esc\u{1b}[31mred.py",
                5,
                "RSA\u{1b}[0m-2048",
                "asym",
                RiskLevel::High,
            ),
            scored(
                "bidi\u{202e}rtl.py",
                1,
                "ECDSA-256\nnewline",
                "sig",
                RiskLevel::QuantumSafe,
            ),
        ]
    }

    /// The rule pack the embedded rules produce, once per process.
    #[must_use]
    pub(crate) fn rules() -> &'static RuleSet {
        static RULES: std::sync::OnceLock<RuleSet> = std::sync::OnceLock::new();
        RULES.get_or_init(|| RuleSet::embedded().expect("embedded rules must load"))
    }

    /// The scanned `tests/fixtures/showcase_repo`, once per process.
    #[must_use]
    pub(crate) fn showcase_findings() -> &'static [ScoredFinding] {
        static REPORT: std::sync::OnceLock<ScanReport> = std::sync::OnceLock::new();
        REPORT
            .get_or_init(|| {
                let request = ScanRequest::new(showcase_root()).expect("showcase scan request");
                let scanned = orion_scan_core::scan::scan(&request).expect("showcase scan");
                let rules = RuleSet::embedded().expect("embedded rules");
                let mut report = ScanReport::new(orion_scan_core::VERSION, "showcase_repo");
                report.files_scanned = scanned.files_scanned;
                report.findings = score(&scanned.findings, &rules, &RiskOptions::default());
                report.sort_findings();
                report
            })
            .findings
            .as_slice()
    }

    /// The canonical showcase fixture root, for the detail pane's source reads.
    #[must_use]
    pub(crate) fn showcase_root() -> &'static Path {
        static ROOT: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
        ROOT.get_or_init(|| {
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../tests/fixtures/showcase_repo")
                .canonicalize()
                .expect("showcase_repo fixture must exist")
        })
    }
}

#[cfg(test)]
mod tui_dashboard_layout {
    use ratatui::layout::Rect;

    use super::split;
    use crate::tui::screens::dashboard::view::{LayoutMode, findings_rows, layout_mode};

    /// The state machine's page size must equal the table the renderer
    /// actually paints, or PgDn skips past the bottom.
    #[test]
    fn split_matches_findings_rows() {
        for (width, height) in [(120u16, 36u16), (90, 28), (60, 20), (200, 50), (80, 18)] {
            let mode = layout_mode(width, height);
            let areas = split(mode, Rect::new(0, 0, width, height));
            assert_eq!(
                usize::from(areas.table.height.saturating_sub(1)),
                findings_rows(width, height),
                "{width}x{height}"
            );
        }
    }

    #[test]
    fn wide_reserves_the_detail_pane() {
        let areas = split(LayoutMode::Wide, Rect::new(0, 0, 120, 36));
        let detail = areas.detail.expect("wide has a detail pane");
        assert_eq!(detail.width, super::view::DETAIL_COLUMNS);
        assert_eq!(areas.table.width + areas.table.x, detail.x);
    }

    #[test]
    fn medium_places_the_detail_below_the_table() {
        let areas = split(LayoutMode::Medium, Rect::new(0, 0, 90, 28));
        let detail = areas.detail.expect("medium has a detail pane");
        assert_eq!(detail.y, areas.table.bottom());
        assert_eq!(detail.width, areas.table.width);
        assert_eq!(detail.height, super::view::medium_detail_rows(28));
    }

    #[test]
    fn narrow_has_no_inline_detail_pane() {
        assert!(
            split(LayoutMode::Narrow, Rect::new(0, 0, 60, 20))
                .detail
                .is_none()
        );
    }
}

#[cfg(test)]
mod tui_dashboard {
    use std::collections::BTreeMap;
    use std::time::Duration;

    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::buffer::Buffer;
    use ratatui::style::Color;

    use orion_scan_core::model::{RiskLevel, ScoredFinding};

    use super::{Dashboard, DashboardData, WhatIfData, test_support};
    use crate::tui::screens::dashboard::view::{RiskFilter, SortMode, Tab, View};
    use crate::ui::console::ColourDepth;
    use crate::ui::theme::{Theme, ThemeId};

    const SAMPLE_DURATION: Duration = Duration::from_millis(1234);

    fn theme(id: ThemeId) -> Theme {
        Theme::resolve(id, None, ColourDepth::TrueColor, false, false)
    }

    /// A view rebuilt from `findings`, optionally filtered/sorted.
    fn view_for(findings: &[ScoredFinding], risk_filter: RiskFilter, sort: SortMode) -> View {
        let mut view = View {
            risk_filter,
            sort,
            ..View::new()
        };
        view.rebuild(findings);
        view
    }

    fn data<'a>(
        findings: &'a [ScoredFinding],
        view: &'a View,
        target: &'a str,
        files: u64,
        id: ThemeId,
    ) -> DashboardData<'a> {
        let selected = view
            .indices
            .first()
            .and_then(|&index| findings.get(index))
            .map(|scored| scored.finding.id.as_str());
        DashboardData {
            header: test_support::header_info(findings, target, files, id.label(), SAMPLE_DURATION),
            findings,
            view,
            root: test_support::showcase_root(),
            selected,
            detail_open: false,
            tab: Tab::Findings.index(),
            rules: Some(test_support::rules()),
            whatif: WhatIfData::default(),
            summary_selected: 0,
        }
    }

    /// One settled frame (motion off) of the dashboard at the given size.
    fn render(id: ThemeId, width: u16, height: u16, data: &DashboardData<'_>) -> Buffer {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).expect("test terminal");
        let mut dashboard = Dashboard::new(false);
        let theme = theme(id);
        terminal
            .draw(|frame| dashboard.frame(frame, data, &theme, Duration::ZERO))
            .expect("draw dashboard");
        terminal.backend().buffer().clone()
    }

    fn buffer_text(buffer: &Buffer) -> String {
        let area = *buffer.area();
        let mut out =
            String::with_capacity((usize::from(area.width) + 1) * usize::from(area.height));
        for y in 0..area.height {
            for x in 0..area.width {
                out.push_str(buffer[(x, y)].symbol());
            }
            out.push('\n');
        }
        out
    }

    fn colour_name(colour: Color) -> String {
        match colour {
            Color::Rgb(r, g, b) => format!("#{r:02X}{g:02X}{b:02X}"),
            Color::Indexed(index) => format!("indexed({index})"),
            Color::Reset => "-".to_owned(),
            other => format!("{other:?}"),
        }
    }

    fn snapshot(buffer: &Buffer) -> String {
        let mut out = buffer_text(buffer);
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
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

    #[derive(Clone, Copy)]
    enum Case {
        Populated,
        Empty,
        Filtered,
    }

    fn case_buffers(id: ThemeId, width: u16, height: u16, case: Case) -> Buffer {
        let showcase = test_support::showcase_findings();
        match case {
            Case::Populated => {
                let view = view_for(showcase, RiskFilter::All, SortMode::Risk);
                let payload = data(showcase, &view, "showcase_repo", 8, id);
                render(id, width, height, &payload)
            }
            Case::Empty => {
                let view = view_for(&[], RiskFilter::All, SortMode::Risk);
                let payload = data(&[], &view, "clean_repo", 12, id);
                render(id, width, height, &payload)
            }
            Case::Filtered => {
                let view = view_for(showcase, RiskFilter::CriticalOnly, SortMode::Risk);
                let payload = data(showcase, &view, "showcase_repo", 8, id);
                render(id, width, height, &payload)
            }
        }
    }

    fn matrix(id: ThemeId, label: &str) {
        for (width, height) in [(120u16, 36u16), (90, 28), (60, 20)] {
            for (case, case_name) in [
                (Case::Populated, "populated"),
                (Case::Empty, "empty"),
                (Case::Filtered, "filtered"),
            ] {
                let buffer = case_buffers(id, width, height, case);
                insta::assert_snapshot!(
                    format!("tui_dashboard_{label}_{width}x{height}_{case_name}"),
                    snapshot(&buffer)
                );
            }
        }
    }

    #[test]
    fn tui_dashboard_matrix_dark() {
        matrix(ThemeId::Dark, "dark");
    }

    #[test]
    fn tui_dashboard_matrix_light() {
        matrix(ThemeId::Light, "light");
    }

    #[test]
    fn tui_detail_pane_follows_the_selection() {
        let showcase = test_support::showcase_findings();
        let view = view_for(showcase, RiskFilter::All, SortMode::Risk);
        let login = showcase
            .iter()
            .find(|scored| scored.finding.path == "auth/login.py" && scored.finding.line == 24)
            .expect("login finding");
        let payment = showcase
            .iter()
            .find(|scored| {
                scored.finding.path == "payments/payment.py" && scored.finding.line == 20
            })
            .expect("payment finding");

        let mut payload = data(showcase, &view, "showcase_repo", 8, ThemeId::Dark);
        payload.selected = Some(login.finding.id.as_str());
        let first = buffer_text(&render(ThemeId::Dark, 120, 36, &payload));
        assert!(first.contains("auth/login.py"), "login path: {first}");
        assert!(first.contains("_SIGNING_KEY"), "login code: {first}");

        payload.selected = Some(payment.finding.id.as_str());
        let second = buffer_text(&render(ThemeId::Dark, 120, 36, &payload));
        assert!(
            second.contains("payments/payment.py"),
            "payment path: {second}"
        );
        assert!(
            second.contains("_CARD_ENCRYPTION_K"),
            "payment code: {second}"
        );
        assert!(
            !second.contains("_SIGNING_KEY"),
            "detail did not follow the selection: {second}"
        );
    }

    #[test]
    fn tui_detail_narrow_full_screen_hides_the_table_and_shows_source() {
        let showcase = test_support::showcase_findings();
        let view = view_for(showcase, RiskFilter::All, SortMode::Risk);
        let mut payload = data(showcase, &view, "showcase_repo", 8, ThemeId::Dark);
        payload.detail_open = true;

        let buffer = render(ThemeId::Dark, 60, 20, &payload);
        let text = buffer_text(&buffer);
        assert!(!text.contains("Findings"), "chrome leaked: {text}");
        assert!(text.contains("MOSCA"), "detail missing: {text}");
        assert!(
            text.contains("CODE (line"),
            "source heading missing: {text}"
        );
        assert!(
            text.contains("auth/login.py"),
            "selected path missing: {text}"
        );
    }

    #[test]
    fn tui_dashboard_populated_shows_every_design_element() {
        let showcase = test_support::showcase_findings();
        let view = view_for(showcase, RiskFilter::All, SortMode::Risk);
        let payload = data(showcase, &view, "showcase_repo", 8, ThemeId::Dark);
        let buffer = render(ThemeId::Dark, 120, 36, &payload);
        let text = buffer_text(&buffer);

        // Header: wordmark, target, files, duration, theme tag, help hint.
        let header = text.lines().next().unwrap_or_default();
        assert!(header.contains("{o}rion."), "wordmark: {header:?}");
        assert!(header.contains("showcase_repo"), "target: {header:?}");
        assert!(header.contains("8 files"), "files: {header:?}");
        assert!(header.contains("1.2s"), "duration: {header:?}");
        assert!(header.contains("dark"), "theme tag: {header:?}");
        assert!(header.ends_with("? help"), "help hint: {header:?}");

        // Tabs: five live labels (E9 removed the `soon` dimming) plus underline.
        let tabs = text.lines().nth(1).unwrap_or_default();
        assert!(tabs.contains("Findings"), "tabs: {tabs:?}");
        assert!(tabs.contains("Algorithms"), "tabs: {tabs:?}");
        assert!(tabs.contains("Files"), "tabs: {tabs:?}");
        assert!(tabs.contains("Mosca"), "tabs: {tabs:?}");
        assert!(tabs.contains("Rules"), "tabs: {tabs:?}");
        assert!(!tabs.contains("soon"), "stale `soon` marker: {tabs:?}");
        let rule = text.lines().nth(2).unwrap_or_default();
        assert!(rule.contains('\u{2501}'), "underline missing: {rule:?}");

        // Risk panel: five words and at least one eighth/full bar.
        let panel_zone: String = text.lines().skip(3).take(14).collect::<Vec<_>>().join("\n");
        for word in ["CRITICAL", "HIGH", "MEDIUM", "LOW", "SAFE"] {
            assert!(panel_zone.contains(word), "risk word {word} missing");
        }
        assert!(panel_zone.contains('\u{2588}'), "full bar cell missing");
        assert!(
            !panel_zone.contains('\u{2591}'),
            "hatched track survived: {panel_zone}"
        );
        let styles = snapshot(&buffer);
        assert!(
            styles.contains("bg=#262422"),
            "surface-hi bar track missing"
        );

        // Table: headers, one styled row; the first row is selected, so the
        // flame edge bar over the surface-hi lift must appear. At 120 the
        // table is squeezed to 52 columns, so WHERE wins over NIST TARGET.
        let table_zone: String = text.lines().skip(3).collect::<Vec<_>>().join("\n");
        assert!(table_zone.contains("ALGORITHM"), "table header missing");
        assert!(table_zone.contains("KEY"), "key header missing");
        assert!(
            table_zone.contains("WHERE"),
            "where header missing: {table_zone}"
        );
        assert!(
            styles.contains("fg=#EB5E28 bg=#262422"),
            "selected row bar (flame on lift) missing"
        );

        // Reserved detail pane: rounded border above the footer row.
        let detail_last = text.lines().nth(34).unwrap_or_default();
        assert!(
            detail_last.contains('\u{256F}') || detail_last.contains('\u{2570}'),
            "detail border: {detail_last:?}"
        );

        // Footer: the active tab advertises its keys.
        let footer = text.lines().nth(35).unwrap_or_default();
        assert!(footer.contains("j/k"), "footer hints: {footer:?}");

        // Header: the findings counts sit next to the help hint.
        assert!(
            header.contains("findings,") && header.contains("quantum-vulnerable"),
            "header counts missing: {header:?}"
        );
    }

    #[test]
    fn tui_dashboard_empty_scan_reports_safe_items() {
        let view = view_for(&[], RiskFilter::All, SortMode::Risk);
        let payload = data(&[], &view, "clean_repo", 12, ThemeId::Dark);
        let text = buffer_text(&render(ThemeId::Dark, 120, 36, &payload));
        assert!(
            text.contains("No quantum-vulnerable cryptography found."),
            "empty state missing: {text}"
        );
        assert!(
            text.contains("0 quantum-safe items recorded"),
            "safe count missing: {text}"
        );
    }

    #[test]
    fn tui_dashboard_filtered_out_shows_how_to_clear() {
        // Findings with no criticals at all, seen through the critical-only
        // filter: the table is empty *because of the filter*, so the panel
        // must name `f` as the way out (unlike the clean-scan message).
        let findings = vec![
            test_support::scored("a.py", 1, "RSA-4096", "asymmetric", RiskLevel::Low),
            test_support::scored("b.py", 2, "ML-KEM-768", "pqc-kem", RiskLevel::QuantumSafe),
        ];
        let mut view = View {
            risk_filter: RiskFilter::CriticalOnly,
            ..View::new()
        };
        view.rebuild(&findings);
        assert!(view.indices.is_empty(), "critical-only must hide both rows");

        let payload = DashboardData {
            header: test_support::header_info(&findings, "x", 1, "dark", SAMPLE_DURATION),
            findings: &findings,
            view: &view,
            root: test_support::showcase_root(),
            selected: None,
            detail_open: false,
            tab: 0,
            rules: Some(test_support::rules()),
            whatif: WhatIfData::default(),
            summary_selected: 0,
        };
        let text = buffer_text(&render(ThemeId::Dark, 120, 36, &payload));
        assert!(text.contains("No findings match."), "filter state: {text}");
        assert!(text.contains("press f"), "clear hint: {text}");
        // The risk panel still frames the counts it has (all zero for the
        // hidden levels) rather than crashing on an empty slice.
        assert!(text.contains("CRITICAL"), "panel rows missing: {text}");
    }

    #[test]
    fn tui_dashboard_hostile_names_render_as_visible_text() {
        // Narrow keeps the whole WHERE column, so the hostile paths must be
        // readable; the ESC/bidi/newline are still escapes, never controls.
        let findings = test_support::hostile_findings();
        let mut view = View::new();
        view.rebuild(&findings);
        let payload = data(&findings, &view, "hostile\u{1b}[31mrepo", 3, ThemeId::Dark);
        let buffer = render(ThemeId::Dark, 60, 20, &payload);
        let text = buffer_text(&buffer);

        for cell in buffer.content() {
            for character in cell.symbol().chars() {
                assert!(
                    !character.is_control(),
                    "raw control character {:?} reached the buffer",
                    character as u32
                );
            }
        }
        // The escapes must be *visible*, not interpreted. (Assertions use
        // prefixes that survive column truncation; the point is that the
        // buffer carries printable text where the raw bytes existed.)
        assert!(text.contains("esc^[[31m"), "ESC not visible: {text}");
        assert!(text.contains("RSA^[[0m"), "ESC not visible: {text}");
        assert!(
            text.contains("[bold red]x"),
            "literal markup hidden: {text}"
        );
        assert!(text.contains("bidi\\u{202e"), "bidi not visible: {text}");
        assert!(text.contains("ECDSA-256\\n"), "newline not visible: {text}");
        assert!(!text.contains('\u{1b}'), "raw escape present");
        assert!(!text.contains('\u{202e}'), "raw bidi present");
    }

    #[test]
    fn tui_dashboard_only_visible_rows_are_built() {
        // 60 findings at 60x20 (narrow) fit 14 rows; the buffer must show a
        // scrollbar and no more than 14 body lines.
        let findings: Vec<ScoredFinding> = (0..60)
            .map(|n| {
                test_support::scored(
                    &format!("src/deep/nested/dir/file{n:03}.py"),
                    n + 1,
                    "RSA-1024",
                    "asymmetric",
                    RiskLevel::High,
                )
            })
            .collect();
        let view = view_for(&findings, RiskFilter::All, SortMode::Risk);
        let payload = data(&findings, &view, "many", 60, ThemeId::Dark);
        let buffer = render(ThemeId::Dark, 60, 20, &payload);
        let text = buffer_text(&buffer);

        let rows = super::view::findings_rows(60, 20);
        assert_eq!(rows, 14);
        // Body lines start after the header (0), tab labels (1), underline
        // (2), narrow risk strip (3) and the table header (4).
        let body: Vec<&str> = text.lines().skip(5).take(rows).collect();
        assert_eq!(body.len(), 14, "14 body lines");
        let rendered_paths = body.iter().filter(|line| line.contains(".py")).count();
        assert!(
            rendered_paths <= rows,
            "more rows than the window: {rendered_paths}"
        );
        assert!(text.contains('\u{2503}'), "scrollbar thumb missing: {text}");
        // The selected row 0 is visible at the top of the window.
        assert!(
            body[0].contains("file000"),
            "selection not visible: {body:?}"
        );
    }

    #[test]
    fn tui_dashboard_resize_keeps_the_selected_row_visible() {
        let findings: Vec<ScoredFinding> = (0..60)
            .map(|n| {
                test_support::scored(
                    &format!("src/file{n:03}.py"),
                    n + 1,
                    "RSA-1024",
                    "asymmetric",
                    RiskLevel::High,
                )
            })
            .collect();
        let view = view_for(&findings, RiskFilter::All, SortMode::Risk);
        let selected = findings[view.indices[55]].finding.id.as_str();
        let payload = DashboardData {
            header: test_support::header_info(&findings, "many", 60, "dark", SAMPLE_DURATION),
            findings: &findings,
            view: &view,
            root: test_support::showcase_root(),
            selected: Some(selected),
            detail_open: false,
            tab: 0,
            rules: Some(test_support::rules()),
            whatif: WhatIfData::default(),
            summary_selected: 0,
        };
        // The selected row's lift background must be on screen at every
        // width (the window is computed from the selection, so resizing
        // cannot page it out of view).
        for (width, height) in [(120u16, 36), (90, 28), (60, 20)] {
            let buffer = render(ThemeId::Dark, width, height, &payload);
            let styles = snapshot(&buffer);
            assert!(
                styles.contains("fg=#EB5E28 bg=#262422"),
                "selection bar-and-lift missing at {width}x{height}"
            );
            if width == 60 {
                // WHERE is wide enough in narrow mode to show the full name.
                assert!(
                    buffer_text(&buffer).contains("file055"),
                    "row 55 hidden at {width}x{height}"
                );
            }
        }
    }

    #[test]
    fn tui_dashboard_bars_grow_from_zero_and_settle_like_the_static_frame() {
        let showcase = test_support::showcase_findings();
        let view = view_for(showcase, RiskFilter::All, SortMode::Risk);
        let payload = data(showcase, &view, "showcase_repo", 8, ThemeId::Dark);
        let theme = theme(ThemeId::Dark);

        let mut terminal = Terminal::new(TestBackend::new(120, 36)).expect("test terminal");
        let mut dashboard = Dashboard::new(true);
        terminal
            .draw(|frame| dashboard.frame(frame, &payload, &theme, Duration::ZERO))
            .expect("first frame");
        let first = buffer_text(terminal.backend().buffer());
        // At t=0 every risk count is still zero and no bar cell is filled.
        // Clip to the panel's 24 columns: the table shares these lines.
        let panel_zone: String = first
            .lines()
            .skip(3)
            .take(6)
            .map(|line| line.chars().take(24).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(
            !panel_zone.contains('\u{2588}'),
            "bars already full at t=0: {panel_zone}"
        );
        for line in panel_zone.lines() {
            let digits: String = line.chars().filter(char::is_ascii_digit).collect();
            if !line.contains("CRITICAL")
                && !line.contains("HIGH")
                && !line.contains("MEDIUM")
                && !line.contains("LOW")
                && !line.contains("SAFE")
            {
                continue;
            }
            assert!(digits.starts_with('0'), "count ticked early: {line}");
        }

        // Step the full grow window: the frame equals the settled static one.
        terminal
            .draw(|frame| {
                dashboard.frame(frame, &payload, &theme, Duration::from_millis(400));
            })
            .expect("settled frame");
        let animated = terminal.backend().buffer().clone();
        let static_buffer = render(ThemeId::Dark, 120, 36, &payload);
        assert_eq!(
            animated, static_buffer,
            "400 ms frame must equal the static design"
        );
    }

    #[test]
    fn tui_dashboard_filter_change_replays_bars_over_150ms() {
        let showcase = test_support::showcase_findings();
        let view = view_for(showcase, RiskFilter::All, SortMode::Risk);
        let payload = data(showcase, &view, "showcase_repo", 8, ThemeId::Dark);
        let theme = theme(ThemeId::Dark);
        let mut terminal = Terminal::new(TestBackend::new(120, 36)).expect("test terminal");
        let mut dashboard = Dashboard::new(true);
        terminal
            .draw(|frame| dashboard.frame(frame, &payload, &theme, Duration::from_millis(500)))
            .expect("settle");

        let filtered = view_for(showcase, RiskFilter::HighPlus, SortMode::Risk);
        let payload2 = data(showcase, &filtered, "showcase_repo", 8, ThemeId::Dark);
        terminal
            .draw(|frame| dashboard.frame(frame, &payload2, &theme, Duration::ZERO))
            .expect("replay start");
        let mid = terminal.backend().buffer().clone();
        let settled = render(ThemeId::Dark, 120, 36, &payload2);
        assert_ne!(
            mid, settled,
            "replay frame must differ from the settled one"
        );

        terminal
            .draw(|frame| {
                dashboard.frame(frame, &payload2, &theme, Duration::from_millis(150));
            })
            .expect("replay end");
        assert_eq!(
            terminal.backend().buffer(),
            &settled,
            "after 150 ms the re-filtered frame settles"
        );
    }

    #[test]
    fn tui_dashboard_tab_underline_glides_over_120ms() {
        let findings: Vec<ScoredFinding> = Vec::new();
        let view = view_for(&findings, RiskFilter::All, SortMode::Risk);
        let theme = theme(ThemeId::Dark);
        let mut terminal = Terminal::new(TestBackend::new(120, 36)).expect("test terminal");
        let mut dashboard = Dashboard::new(true);

        let at = |terminal: &mut Terminal<TestBackend>,
                  dashboard: &mut Dashboard,
                  tab: usize,
                  dt: Duration|
         -> String {
            let payload = DashboardData {
                header: test_support::header_info(&findings, "repo", 0, "dark", SAMPLE_DURATION),
                findings: &findings,
                view: &view,
                root: test_support::showcase_root(),
                selected: None,
                detail_open: false,
                tab,
                rules: Some(test_support::rules()),
                whatif: WhatIfData::default(),
                summary_selected: 0,
            };
            terminal
                .draw(|frame| dashboard.frame(frame, &payload, &theme, dt))
                .expect("frame");
            buffer_text(terminal.backend().buffer())
        };

        at(
            &mut terminal,
            &mut dashboard,
            Tab::Findings.index(),
            Duration::ZERO,
        );
        let start = at(
            &mut terminal,
            &mut dashboard,
            Tab::Findings.index(),
            Duration::from_millis(500),
        );
        let underline_row = start.lines().nth(2).unwrap_or_default();
        let start_x = underline_row
            .chars()
            .position(|c| c == '\u{2501}')
            .expect("underline");
        assert_eq!(start_x, 1, "Findings slot starts at column 1");

        // Jump to Files (index 2): immediately after, the underline is still
        // near the old slot; after 120 ms it rests on the new one.
        let mid = at(
            &mut terminal,
            &mut dashboard,
            Tab::Files.index(),
            Duration::ZERO,
        );
        let mid_row = mid.lines().nth(2).unwrap_or_default();
        let mid_x = mid_row
            .chars()
            .position(|c| c == '\u{2501}')
            .expect("underline");
        let settled = at(
            &mut terminal,
            &mut dashboard,
            Tab::Files.index(),
            Duration::from_millis(120),
        );
        let settled_row = settled.lines().nth(2).unwrap_or_default();
        let settled_x = settled_row
            .chars()
            .position(|c| c == '\u{2501}')
            .expect("underline");

        let files_x = crate::tui::screens::dashboard::widgets::tabs::tab_slots()[Tab::Files.index()]
            .x as usize;
        assert!(
            mid_x < files_x,
            "underline already landed: {mid_x} >= {files_x}"
        );
        assert_eq!(settled_x, files_x, "underline must rest on the Files slot");
    }

    #[test]
    fn tui_dashboard_ascii_mode_uses_ascii_glyphs() {
        let ascii = Theme::resolve(ThemeId::Dark, None, ColourDepth::TrueColor, true, false);
        let showcase = test_support::showcase_findings();
        let view = view_for(showcase, RiskFilter::All, SortMode::Risk);
        let payload = data(showcase, &view, "showcase_repo", 8, ThemeId::Dark);
        let mut terminal = Terminal::new(TestBackend::new(120, 36)).expect("test terminal");
        let mut dashboard = Dashboard::new(false);
        terminal
            .draw(|frame| dashboard.frame(frame, &payload, &ascii, Duration::ZERO))
            .expect("draw ascii");
        let text = buffer_text(terminal.backend().buffer());
        assert!(text.contains("[x]"), "ascii risk glyph missing: {text}");
        assert!(text.contains('#'), "ascii bar missing: {text}");
        for forbidden in ['\u{2588}', '\u{2716}', '\u{2501}'] {
            assert!(!text.contains(forbidden), "unicode leaked into ascii mode");
        }
    }

    #[test]
    fn tui_dashboard_medium_and_narrow_adapt_the_columns() {
        let showcase = test_support::showcase_findings();
        let view = view_for(showcase, RiskFilter::All, SortMode::Risk);
        let payload = data(showcase, &view, "showcase_repo", 8, ThemeId::Dark);

        let medium = buffer_text(&render(ThemeId::Dark, 90, 28, &payload));
        assert!(medium.contains("NIST TARGET"), "medium keeps all columns");

        let narrow = buffer_text(&render(ThemeId::Dark, 60, 20, &payload));
        assert!(
            !narrow.contains("NIST TARGET"),
            "narrow drops the tail columns: {narrow}"
        );
        assert!(narrow.contains("WHERE"), "narrow keeps WHERE");
        // The narrow risk strip is one line of glyph+count pairs.
        let strip = narrow.lines().nth(3).unwrap_or_default();
        assert!(
            !strip.contains("HIGH"),
            "strip shows counts only: {strip:?}"
        );
    }

    #[test]
    fn tui_dashboard_too_small_paints_only_the_message() {
        let findings = test_support::sample_findings();
        let view = view_for(&findings, RiskFilter::All, SortMode::Risk);
        let payload = data(&findings, &view, "repo", 3, ThemeId::Dark);
        let buffer = render(ThemeId::Dark, 59, 20, &payload);
        let text = buffer_text(&buffer);
        assert!(text.contains("too small"), "no message: {text}");
        assert!(
            !text.contains("Findings"),
            "chrome leaked below 60x18: {text}"
        );
    }
}

#[cfg(test)]
mod tui_tabs {
    use std::time::Duration;

    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::buffer::Buffer;

    use orion_scan_core::model::ScoredFinding;
    use orion_scan_core::risk::RiskOptions;

    use super::{Dashboard, DashboardData, WhatIfData, summary_area, test_support};
    use crate::tui::screens::dashboard::aggregate;
    use crate::tui::screens::dashboard::view::{LayoutMode, Tab, View};
    use crate::ui::console::ColourDepth;
    use crate::ui::theme::{Theme, ThemeId};

    fn theme(id: ThemeId) -> Theme {
        Theme::resolve(id, None, ColourDepth::TrueColor, false, false)
    }

    /// One settled frame (motion off) of the dashboard at the given size.
    fn render(id: ThemeId, width: u16, height: u16, data: &DashboardData<'_>) -> Buffer {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).expect("test terminal");
        let mut dashboard = Dashboard::new(false);
        let theme = theme(id);
        terminal
            .draw(|frame| dashboard.frame(frame, data, &theme, Duration::ZERO))
            .expect("draw dashboard");
        terminal.backend().buffer().clone()
    }

    fn buffer_text(buffer: &Buffer) -> String {
        let area = *buffer.area();
        let mut out =
            String::with_capacity((usize::from(area.width) + 1) * usize::from(area.height));
        for y in 0..area.height {
            for x in 0..area.width {
                out.push_str(buffer[(x, y)].symbol());
            }
            out.push('\n');
        }
        out
    }

    /// The showcase scan through one tab, selected row first.
    fn tab_data<'a>(
        findings: &'a [ScoredFinding],
        view: &'a View,
        id: ThemeId,
        tab: usize,
        summary_selected: usize,
        whatif: WhatIfData<'a>,
    ) -> DashboardData<'a> {
        let selected = view
            .indices
            .first()
            .and_then(|&index| findings.get(index))
            .map(|scored| scored.finding.id.as_str());
        DashboardData {
            header: test_support::header_info(
                findings,
                "showcase_repo",
                8,
                id.label(),
                Duration::from_millis(1234),
            ),
            findings,
            view,
            root: test_support::showcase_root(),
            selected,
            detail_open: false,
            tab,
            rules: Some(test_support::rules()),
            whatif,
            summary_selected,
        }
    }

    fn view_all(findings: &[ScoredFinding]) -> View {
        let mut view = View::new();
        view.rebuild(findings);
        view
    }

    fn snapshot_each_tab(id: ThemeId, tag: &str) {
        let findings = test_support::showcase_findings();
        let view = view_all(findings);
        for tab in Tab::ALL {
            // Sliders at default everywhere: baseline equals the active slice.
            let whatif = WhatIfData::default();
            let payload = tab_data(findings, &view, id, tab.index(), 0, whatif);
            let buffer = render(id, 100, 30, &payload);
            insta::assert_snapshot!(
                format!("tui_tabs_{}_{}_100x30", tab.label().to_lowercase(), tag),
                buffer_text(&buffer)
            );
        }
    }

    #[test]
    fn tui_tabs_snapshot_dark() {
        snapshot_each_tab(ThemeId::Dark, "dark");
    }

    #[test]
    fn tui_tabs_snapshot_light() {
        snapshot_each_tab(ThemeId::Light, "light");
    }

    #[test]
    fn tui_tabs_mosca_with_override_shows_before_after_and_changes() {
        let findings = test_support::showcase_findings();
        let options = RiskOptions {
            shelf_life: Some(18.0),
            migration_time: None,
        };
        let adjusted = aggregate::rescore(findings, test_support::rules(), &options);
        let mut view = View::new();
        view.rebuild(&adjusted);
        let payload = tab_data(
            &adjusted,
            &view,
            ThemeId::Dark,
            Tab::Mosca.index(),
            0,
            WhatIfData {
                sliders: aggregate::WhatIf {
                    shelf_life_years: 18,
                    migration_time_years: 0,
                    focus: aggregate::Slider::ShelfLife,
                },
                baseline: Some(findings),
            },
        );
        let text = buffer_text(&render(ThemeId::Dark, 100, 30, &payload));
        assert!(text.contains("MOSCA WHAT-IF"), "{text}");
        assert!(text.contains("BEFORE"), "{text}");
        assert!(text.contains("18 yr"), "{text}");
        assert!(text.contains("LEVEL CHANGES"), "{text}");
    }

    #[test]
    fn tui_tabs_algorithms_and_files_render_their_tables() {
        let findings = test_support::showcase_findings();
        let view = view_all(findings);
        let algorithms = buffer_text(&render(
            ThemeId::Dark,
            100,
            30,
            &tab_data(
                findings,
                &view,
                ThemeId::Dark,
                Tab::Algorithms.index(),
                0,
                WhatIfData::default(),
            ),
        ));
        for header in [
            "ALGORITHM",
            "FAMILY",
            "COUNT",
            "WORST RISK",
            "QUANTUM-VU",
            "NIST TARGET",
        ] {
            assert!(algorithms.contains(header), "algorithms: {algorithms}");
        }
        let files = buffer_text(&render(
            ThemeId::Dark,
            100,
            30,
            &tab_data(
                findings,
                &view,
                ThemeId::Dark,
                Tab::Files.index(),
                0,
                WhatIfData::default(),
            ),
        ));
        for header in ["PATH", "WORST", "COUNT", "LANGUAGE", "HEAT"] {
            assert!(files.contains(header), "files: {files}");
        }
        assert!(files.contains('█'), "heat bar missing: {files}");
    }

    #[test]
    fn tui_tabs_rules_lists_the_loaded_pack_and_a_pane() {
        let findings = test_support::showcase_findings();
        let view = view_all(findings);
        let text = buffer_text(&render(
            ThemeId::Dark,
            100,
            30,
            &tab_data(
                findings,
                &view,
                ThemeId::Dark,
                Tab::Rules.index(),
                0,
                WhatIfData::default(),
            ),
        ));
        for header in ["ID", "NAME", "FAMILY", "PATTERNS", "HITS"] {
            assert!(text.contains(header), "rules: {text}");
        }
        assert!(text.contains("RECOMMENDATION"), "pane missing: {text}");
        assert!(text.contains("test snippet"), "test count missing: {text}");
        assert!(text.contains("ORION-"), "rule ids missing: {text}");
    }

    #[test]
    fn tui_tabs_summary_area_spans_the_whole_body() {
        // Wide: table and detail sit side by side and merge into one body.
        let areas = super::split(LayoutMode::Wide, ratatui::layout::Rect::new(0, 0, 120, 36));
        let body = summary_area(&areas);
        assert_eq!(body.x, areas.table.x);
        assert_eq!(body.right(), areas.detail.expect("wide detail").right());
        assert_eq!(body.height, areas.table.height);
        // Medium: table above detail, merged vertically.
        let areas = super::split(LayoutMode::Medium, ratatui::layout::Rect::new(0, 0, 90, 28));
        let body = summary_area(&areas);
        assert_eq!(body.y, areas.table.y);
        assert_eq!(body.bottom(), areas.table.bottom() + 15);
        // Narrow: no detail, the table alone.
        let areas = super::split(LayoutMode::Narrow, ratatui::layout::Rect::new(0, 0, 60, 20));
        assert_eq!(summary_area(&areas), areas.table);
    }

    #[test]
    fn tui_tabs_hostile_content_stays_visible_text_on_every_tab() {
        let findings = test_support::hostile_findings();
        let view = view_all(&findings);
        for tab in Tab::ALL {
            let payload = tab_data(
                &findings,
                &view,
                ThemeId::Dark,
                tab.index(),
                0,
                WhatIfData::default(),
            );
            let buffer = render(ThemeId::Dark, 100, 30, &payload);
            for cell in buffer.content() {
                for character in cell.symbol().chars() {
                    assert!(
                        !character.is_control(),
                        "{tab:?}: raw control {:?} reached the buffer",
                        character as u32
                    );
                }
            }
        }
    }
}
