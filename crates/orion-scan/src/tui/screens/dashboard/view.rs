//! The pure dashboard view model.
//!
//! A [`View`] is derived data: it holds the row order (indices into the
//! outcome's findings for the active [`SortMode`] and [`RiskFilter`], plus the
//! search text that arrives with the `/` key in E10) and is rebuilt whenever
//! one of those inputs changes. Nothing here knows about ratatui: the
//! renderer slices through [`visible_window`], and the state machine uses the
//! layout helpers for page sizes, so both agree on one definition of how many
//! table rows fit.
//!
//! Selection lives in the state machine as a finding id, not a row number:
//! row positions move under filtering, the id does not.

use std::cmp::Ordering;

use orion_scan_core::model::{RiskLevel, ScoredFinding};

use crate::ui::risk_rank;

/// How the findings rows are ordered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SortMode {
    /// Severity first, then `(path, line, rule id, finding id)`.
    #[default]
    Risk,
    /// Path, line, rule id, then finding id.
    Path,
    /// Algorithm name (case-insensitive), then the risk tie-break.
    Algorithm,
}

impl SortMode {
    /// The next mode in the `s` cycle: risk → path → algorithm → risk.
    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::Risk => Self::Path,
            Self::Path => Self::Algorithm,
            Self::Algorithm => Self::Risk,
        }
    }

    /// Lowercase label shown next to the table.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Risk => "risk",
            Self::Path => "path",
            Self::Algorithm => "algorithm",
        }
    }
}

/// Which risk levels the findings table and the risk panel show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RiskFilter {
    /// Every level, quantum-safe included.
    #[default]
    All,
    /// Critical and high only.
    HighPlus,
    /// Critical only.
    CriticalOnly,
    /// Quantum-safe only.
    SafeOnly,
}

impl RiskFilter {
    /// The next filter in the `f` cycle: all → high+ → critical → safe → all.
    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::All => Self::HighPlus,
            Self::HighPlus => Self::CriticalOnly,
            Self::CriticalOnly => Self::SafeOnly,
            Self::SafeOnly => Self::All,
        }
    }

    /// Lowercase label shown next to the table.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::HighPlus => "high+",
            Self::CriticalOnly => "critical",
            Self::SafeOnly => "safe",
        }
    }

    /// Whether one risk level is part of this filter.
    #[must_use]
    pub const fn shows(self, level: RiskLevel) -> bool {
        match self {
            Self::All => true,
            Self::HighPlus => matches!(level, RiskLevel::Critical | RiskLevel::High),
            Self::CriticalOnly => matches!(level, RiskLevel::Critical),
            Self::SafeOnly => matches!(level, RiskLevel::QuantumSafe),
        }
    }
}

/// The dashboard tabs in wireframe order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    /// The findings table (index 0).
    Findings,
    /// The algorithm summary (index 1).
    Algorithms,
    /// The per-file summary (index 2).
    Files,
    /// The Mosca timeline (index 3).
    Mosca,
    /// The rule pack summary (index 4).
    Rules,
}

impl Tab {
    /// The five tabs in display order.
    pub const ALL: [Self; 5] = [
        Self::Findings,
        Self::Algorithms,
        Self::Files,
        Self::Mosca,
        Self::Rules,
    ];

    /// The tab label shown in the tab bar.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Findings => "Findings",
            Self::Algorithms => "Algorithms",
            Self::Files => "Files",
            Self::Mosca => "Mosca",
            Self::Rules => "Rules",
        }
    }

    /// Zero-based position in [`Tab::ALL`].
    #[must_use]
    pub const fn index(self) -> usize {
        match self {
            Self::Findings => 0,
            Self::Algorithms => 1,
            Self::Files => 2,
            Self::Mosca => 3,
            Self::Rules => 4,
        }
    }

    /// The tab for a zero-based position, if one exists.
    #[must_use]
    pub const fn from_index(index: usize) -> Option<Self> {
        match index {
            0 => Some(Self::Findings),
            1 => Some(Self::Algorithms),
            2 => Some(Self::Files),
            3 => Some(Self::Mosca),
            4 => Some(Self::Rules),
            _ => None,
        }
    }

    /// Whether this tab has content. Since E9 every tab is populated, so
    /// `Tab`/`Shift-Tab` visit all five and `1`..`5` reach any of them.
    #[must_use]
    pub const fn enabled(self) -> bool {
        matches!(
            self,
            Self::Findings | Self::Algorithms | Self::Files | Self::Mosca | Self::Rules
        )
    }

    /// Indices of the tabs `Tab`/`Shift-Tab` may land on.
    #[must_use]
    pub fn enabled_indices() -> Vec<usize> {
        // One allocation on key-press paths only; provably all five since E9,
        // which is also what `enabled` says.
        Self::ALL
            .iter()
            .filter(|tab| tab.enabled())
            .map(|tab| tab.index())
            .collect()
    }

    /// The enabled tab after `self` in the Tab-key cycle, wrapping.
    #[must_use]
    pub fn next_enabled(current: usize) -> usize {
        let enabled = Self::enabled_indices();
        enabled
            .iter()
            .find(|&&index| index > current)
            .or_else(|| enabled.first())
            .copied()
            .unwrap_or(current)
    }

    /// The enabled tab before `current` in the Shift-Tab cycle, wrapping.
    #[must_use]
    pub fn previous_enabled(current: usize) -> usize {
        let enabled = Self::enabled_indices();
        enabled
            .iter()
            .rev()
            .find(|&&index| index < current)
            .or_else(|| enabled.last())
            .copied()
            .unwrap_or(current)
    }
}

/// A column filter applied to the findings table by `Enter` from a summary
/// tab. It is a row predicate on top of [`RiskFilter`]: both must accept a
/// finding for it to show. `Esc` clears it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum ColumnFilter {
    /// No column filter: every finding is visible (subject to `f`).
    #[default]
    None,
    /// Only findings with this algorithm (case-insensitive exact match).
    Algorithm(String),
    /// Only findings from this scan-root-relative path (exact match).
    Path(String),
}

impl ColumnFilter {
    /// Whether one finding passes this filter.
    #[must_use]
    pub fn matches(&self, finding: &orion_scan_core::model::Finding) -> bool {
        match self {
            Self::None => true,
            Self::Algorithm(algorithm) => algorithm.eq_ignore_ascii_case(&finding.algorithm),
            Self::Path(path) => *path == finding.path,
        }
    }

    /// The lower-case dimension name shown in the table's empty hint.
    #[must_use]
    pub fn dimension(&self) -> Option<&'static str> {
        match self {
            Self::None => None,
            Self::Algorithm(_) => Some("algorithm"),
            Self::Path(_) => Some("path"),
        }
    }
}

/// The derived row order for one set of view inputs.
#[derive(Debug, Clone, Default)]
pub struct View {
    /// Indices into the outcome's findings slice, in display order.
    pub indices: Vec<usize>,
    /// The active sort order.
    pub sort: SortMode,
    /// The active risk filter.
    pub risk_filter: RiskFilter,
    /// The active column filter, set by `Enter` on the Algorithms/Files tabs.
    pub filter: ColumnFilter,
    /// The `/` search text (E10); empty until that phase wires it.
    pub text: String,
}

impl View {
    /// A fresh view: risk sort, all levels, no text, no rows.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Recompute [`View::indices`] from `findings` for the current inputs.
    ///
    /// The filter runs first, then a stable sort: rows whose keys compare
    /// equal keep their previous relative order, so cycling away and back to
    /// a sort mode yields byte-identical output.
    pub fn rebuild(&mut self, findings: &[ScoredFinding]) {
        self.indices = (0..findings.len())
            .filter(|&index| self.risk_filter.shows(findings[index].risk.level))
            .filter(|&index| self.filter.matches(&findings[index].finding))
            .filter(|&index| self.matches_text(&findings[index]))
            .collect();
        match self.sort {
            SortMode::Risk => self.indices.sort_by(|left, right| {
                let (a, b) = (&findings[*left], &findings[*right]);
                risk_rank(b.risk.level)
                    .cmp(&risk_rank(a.risk.level))
                    .then_with(|| cmp_location(&a.finding, &b.finding))
            }),
            SortMode::Path => self.indices.sort_by(|left, right| {
                cmp_location(&findings[*left].finding, &findings[*right].finding)
            }),
            SortMode::Algorithm => self.indices.sort_by(|left, right| {
                let (a, b) = (&findings[*left].finding, &findings[*right].finding);
                cmp_ci(&a.algorithm, &b.algorithm).then_with(|| cmp_location(a, b))
            }),
        }
    }

    /// Whether `scored` survives the `/` text filter.
    ///
    /// The match is a case-insensitive substring test over the finding's
    /// path, algorithm, family and rule id, so one box can find a file, an
    /// algorithm or the rule that reported it. An empty filter matches
    /// everything.
    #[must_use]
    pub fn matches_text(&self, scored: &ScoredFinding) -> bool {
        if self.text.is_empty() {
            return true;
        }
        let finding = &scored.finding;
        contains_ci(&finding.path, &self.text)
            || contains_ci(&finding.algorithm, &self.text)
            || contains_ci(&finding.family, &self.text)
            || contains_ci(&finding.rule_id, &self.text)
    }

    /// The display row of a finding index, if the filter hides it `None`.
    #[must_use]
    pub fn row_of(&self, finding_index: usize) -> Option<usize> {
        self.indices
            .iter()
            .position(|&index| index == finding_index)
    }

    /// The finding index shown at a display row, if the row exists.
    #[must_use]
    pub fn finding_at(&self, row: usize) -> Option<usize> {
        self.indices.get(row).copied()
    }
}

/// Location tie-break shared by every sort: `(path, line, rule id, id)`.
fn cmp_location(
    left: &orion_scan_core::model::Finding,
    right: &orion_scan_core::model::Finding,
) -> Ordering {
    left.path
        .cmp(&right.path)
        .then_with(|| left.line.cmp(&right.line))
        .then_with(|| left.rule_id.cmp(&right.rule_id))
        .then_with(|| left.id.cmp(&right.id))
}

/// Case-insensitive string compare without allocating.
pub(crate) fn cmp_ci(left: &str, right: &str) -> Ordering {
    left.chars()
        .map(|character| character.to_ascii_lowercase())
        .cmp(
            right
                .chars()
                .map(|character| character.to_ascii_lowercase()),
        )
}

/// Case-insensitive substring test used by the `/` filter.
///
/// `needle` is compared after lowercasing both sides, so `RSA`, `rsa` and
/// `Rsa` all match. The allocations happen only while the user types, never
/// on the scan hot path.
pub(crate) fn contains_ci(haystack: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return true;
    }
    haystack.to_lowercase().contains(&needle.to_lowercase())
}

/// Which wireframe layout the current terminal size selects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayoutMode {
    /// Below the minimum readable size: a centred message only.
    TooSmall,
    /// Stacked: a one-line risk strip above a three-column table; the detail
    /// pane opens full screen.
    Narrow,
    /// Side by side: risk panel, findings table and the detail pane below it.
    Medium,
    /// Three panes: risk panel, findings table and the detail pane.
    Wide,
}

/// Minimum columns before the dashboard renders at all.
pub const MIN_COLUMNS: u16 = 60;
/// Minimum rows before the dashboard renders at all.
pub const MIN_ROWS: u16 = 18;
/// Columns from which the medium layout (side-by-side panes) applies.
pub const MEDIUM_MIN_COLUMNS: u16 = 90;
/// Columns from which the wide layout (plus the reserved detail pane) applies.
pub const WIDE_MIN_COLUMNS: u16 = 120;
/// Fixed width of the risk panel column in medium and wide layouts.
pub const RISK_PANEL_COLUMNS: u16 = 24;
/// Minimum width of the detail pane in the wide layout: the recommendation
/// card and a `path:line` list must fit without wrapping mid-token. The
/// findings table flexes with whatever columns the terminal leaves.
pub const DETAIL_COLUMNS: u16 = 44;
/// The tallest the detail pane grows below the medium table.
pub const MEDIUM_DETAIL_MAX_ROWS: u16 = 16;

/// Rows above the body: header, tab labels, tab underline.
const CHROME_ROWS: u16 = 3;
/// Rows below the body: the per-tab hint line.
const FOOTER_ROWS: u16 = 1;
/// The table's header row inside the body.
const TABLE_HEADER_ROWS: u16 = 1;
/// The narrow layout's risk strip inside the body.
const NARROW_STRIP_ROWS: u16 = 1;
/// Rows kept for the findings table below the medium detail pane.
const MEDIUM_TABLE_MIN_ROWS: u16 = 8;

/// The layout mode for a terminal size, per the E-design breakpoints.
#[must_use]
pub const fn layout_mode(width: u16, height: u16) -> LayoutMode {
    if width < MIN_COLUMNS || height < MIN_ROWS {
        LayoutMode::TooSmall
    } else if width >= WIDE_MIN_COLUMNS {
        LayoutMode::Wide
    } else if width >= MEDIUM_MIN_COLUMNS {
        LayoutMode::Medium
    } else {
        LayoutMode::Narrow
    }
}

/// The number of findings rows that fit at this size: the body height minus
/// the header and footer chrome, the table header (and the narrow strip).
/// Zero when too small to render.
///
/// The renderer derives its table rectangle from the same constants, and a
/// test pins the two together; the state machine uses this for page sizes.
#[must_use]
pub const fn findings_rows(width: u16, height: u16) -> usize {
    let chrome = CHROME_ROWS + FOOTER_ROWS + TABLE_HEADER_ROWS;
    let rows = match layout_mode(width, height) {
        LayoutMode::TooSmall => return 0,
        LayoutMode::Wide => height.saturating_sub(chrome),
        LayoutMode::Medium => height.saturating_sub(chrome + medium_detail_rows(height)),
        LayoutMode::Narrow => height.saturating_sub(chrome + NARROW_STRIP_ROWS),
    };
    rows as usize
}

/// Rows the detail pane takes below the medium findings table.
///
/// It grows with the terminal but never takes more than
/// [`MEDIUM_DETAIL_MAX_ROWS`] or leaves the table below
/// [`MEDIUM_TABLE_MIN_ROWS`] rows. The renderer and [`findings_rows`] share
/// this arithmetic so paging matches what is painted.
#[must_use]
pub const fn medium_detail_rows(height: u16) -> u16 {
    let body = height.saturating_sub(CHROME_ROWS + FOOTER_ROWS);
    let available = body.saturating_sub(MEDIUM_TABLE_MIN_ROWS + TABLE_HEADER_ROWS);
    if available > MEDIUM_DETAIL_MAX_ROWS {
        MEDIUM_DETAIL_MAX_ROWS
    } else {
        available
    }
}

/// The half-open row window `[start, end)` displayed for `height` rows.
///
/// Keeps `selected` inside the window when there is one and never returns
/// more rows than `height`. With no selection the window shows the top.
#[must_use]
pub fn visible_window(total: usize, selected: Option<usize>, height: usize) -> (usize, usize) {
    if total == 0 || height == 0 {
        return (0, 0);
    }
    let shown = height.min(total);
    let start = match selected {
        None => 0,
        Some(row) => row
            .saturating_sub(shown - 1)
            .min(total.saturating_sub(shown)),
    };
    (start, start + shown)
}

#[cfg(test)]
mod tui_dashboard_view {
    use std::cmp::Ordering;

    use orion_scan_core::model::{
        AssetType, Context, Finding, FindingSpec, Method, Recommendation, Risk, RiskLevel,
        ScoredFinding,
    };

    use super::{
        ColumnFilter, LayoutMode, RiskFilter, SortMode, Tab, View, cmp_ci, findings_rows,
        layout_mode, visible_window,
    };

    fn finding(path: &str, line: u32, rule_id: &str, algorithm: &str, family: &str) -> Finding {
        Finding::new(FindingSpec {
            rule_id: rule_id.to_owned(),
            path: path.to_owned(),
            line,
            column: 1,
            matched_text: algorithm.to_owned(),
            asset_type: AssetType::Algorithm,
            algorithm: algorithm.to_owned(),
            family: family.to_owned(),
            key_size_bits: Some(2048),
            quantum_vulnerable: true,
            classically_broken: false,
            confidence: 1.0,
            language: "python".to_owned(),
            method: Method::Regex,
            context: Context::Code,
        })
        .expect("test finding must be valid")
    }

    fn scored(path: &str, line: u32, algorithm: &str, level: RiskLevel) -> ScoredFinding {
        let urgency = match level {
            RiskLevel::Critical => 2.0,
            RiskLevel::High => 0.9,
            RiskLevel::Medium => 0.6,
            RiskLevel::Low => 0.2,
            RiskLevel::QuantumSafe => 0.0,
        };
        ScoredFinding {
            finding: finding(path, line, "ORION-ASYM-001", algorithm, "asymmetric"),
            risk: Risk::new(1.0, 5.0, 10.0, urgency, level, urgency >= 1.0)
                .expect("test risk must be valid"),
            recommendation: Recommendation {
                algorithm: "ML-KEM (FIPS 203)".to_owned(),
                fips_reference: "FIPS 203".to_owned(),
                rationale: "Quantum-resistant key encapsulation.".to_owned(),
                latency_note: "Comparable.".to_owned(),
                migration_note: "Replace.".to_owned(),
            },
        }
    }

    fn sample() -> Vec<ScoredFinding> {
        vec![
            scored("src/low.py", 2, "RSA-4096", RiskLevel::Low),
            scored("src/crit.py", 1, "RSA-1024", RiskLevel::Critical),
            scored("src/high.py", 3, "ECDSA-256", RiskLevel::High),
            scored("src/safe.py", 4, "ML-KEM-768", RiskLevel::QuantumSafe),
            scored("src/med.py", 5, "DH-2048", RiskLevel::Medium),
        ]
    }

    #[test]
    fn default_view_sorts_by_risk_and_shows_all() {
        let findings = sample();
        let view = View::new();
        assert_eq!(view.sort, SortMode::Risk);
        assert_eq!(view.risk_filter, RiskFilter::All);
        assert!(view.text.is_empty());

        let mut view = view;
        view.rebuild(&findings);
        let levels: Vec<RiskLevel> = view
            .indices
            .iter()
            .map(|&index| findings[index].risk.level)
            .collect();
        assert_eq!(
            levels,
            vec![
                RiskLevel::Critical,
                RiskLevel::High,
                RiskLevel::Medium,
                RiskLevel::Low,
                RiskLevel::QuantumSafe,
            ]
        );
    }

    #[test]
    fn risk_filter_cycles_all_high_critical_safe() {
        let mut filter = RiskFilter::All;
        for expected in [
            RiskFilter::HighPlus,
            RiskFilter::CriticalOnly,
            RiskFilter::SafeOnly,
            RiskFilter::All,
        ] {
            filter = filter.next();
            assert_eq!(filter, expected);
        }
    }

    #[test]
    fn sort_mode_cycles_risk_path_algorithm() {
        let mut sort = SortMode::Risk;
        for expected in [SortMode::Path, SortMode::Algorithm, SortMode::Risk] {
            sort = sort.next();
            assert_eq!(sort, expected);
        }
    }

    #[test]
    fn filters_select_levels_and_rebuild_drops_hidden_rows() {
        let findings = sample();
        for (filter, expected) in [
            (RiskFilter::All, 5),
            (RiskFilter::HighPlus, 2),
            (RiskFilter::CriticalOnly, 1),
            (RiskFilter::SafeOnly, 1),
        ] {
            let mut view = View {
                risk_filter: filter,
                ..View::new()
            };
            view.rebuild(&findings);
            assert_eq!(view.indices.len(), expected, "{filter:?}");
            assert!(
                view.indices
                    .iter()
                    .all(|&index| filter.shows(findings[index].risk.level)),
                "{filter:?} kept a hidden level"
            );
        }
    }

    #[test]
    fn path_and_algorithm_sorts_order_as_designed() {
        let findings = sample();
        let mut view = View {
            sort: SortMode::Path,
            ..View::new()
        };
        view.rebuild(&findings);
        let paths: Vec<&str> = view
            .indices
            .iter()
            .map(|&index| findings[index].finding.path.as_str())
            .collect();
        assert_eq!(
            paths,
            vec![
                "src/crit.py",
                "src/high.py",
                "src/low.py",
                "src/med.py",
                "src/safe.py",
            ]
        );

        let mut view = View {
            sort: SortMode::Algorithm,
            ..View::new()
        };
        view.rebuild(&findings);
        let algorithms: Vec<&str> = view
            .indices
            .iter()
            .map(|&index| findings[index].finding.algorithm.as_str())
            .collect();
        assert_eq!(
            algorithms,
            vec!["DH-2048", "ECDSA-256", "ML-KEM-768", "RSA-1024", "RSA-4096"],
        );
    }

    #[test]
    fn sort_is_stable_and_returns_to_the_same_order() {
        // Two findings that compare equal on every risk-sort key (same path,
        // line, rule id and id): a stable sort must keep them in input order.
        let mut findings = sample();
        let twin = findings[1].clone();
        findings.insert(0, twin);
        let mut view = View::new();
        view.rebuild(&findings);
        let criticals: Vec<usize> = view
            .indices
            .iter()
            .copied()
            .filter(|&index| findings[index].risk.level == RiskLevel::Critical)
            .collect();
        assert_eq!(criticals, vec![0, 2], "equal keys keep input order");

        // Cycling away and back returns byte-identical row order.
        let before = view.indices.clone();
        view.sort = SortMode::Path;
        view.rebuild(&findings);
        view.sort = SortMode::Algorithm;
        view.rebuild(&findings);
        view.sort = SortMode::Risk;
        view.rebuild(&findings);
        assert_eq!(view.indices, before, "sort cycle is deterministic");
    }

    #[test]
    fn text_filter_matches_case_insensitively_across_fields() {
        let findings = sample();
        for (text, expected) in [
            ("RSA", 2usize),
            ("rsa", 2),
            ("src/crit.py", 1),
            ("ORION-ASYM-001", 5),
            ("asymmetric", 5),
            ("ml-kem", 1),
            ("nothing-here", 0),
        ] {
            let mut view = View {
                text: text.to_owned(),
                ..View::new()
            };
            view.rebuild(&findings);
            assert_eq!(view.indices.len(), expected, "filter {text:?}");
            assert!(
                view.indices
                    .iter()
                    .all(|&index| view.matches_text(&findings[index])),
                "filter {text:?} kept a non-match"
            );
        }
        // Empty text matches everything.
        let view = View::new();
        assert!(view.matches_text(&findings[0]));
        // It combines with the risk and column filters.
        let mut view = View {
            risk_filter: RiskFilter::HighPlus,
            filter: ColumnFilter::Algorithm("RSA-1024".to_owned()),
            text: "crit".to_owned(),
            ..View::new()
        };
        view.rebuild(&findings);
        assert_eq!(view.indices.len(), 1);
        assert_eq!(findings[view.indices[0]].finding.path, "src/crit.py");
    }

    #[test]
    fn row_and_index_lookups_agree() {
        let findings = sample();
        let mut view = View::new();
        view.rebuild(&findings);
        for (row, &index) in view.indices.iter().enumerate() {
            assert_eq!(view.row_of(index), Some(row));
            assert_eq!(view.finding_at(row), Some(index));
        }
        assert_eq!(view.finding_at(view.indices.len()), None);
    }

    #[test]
    fn case_insensitive_compare_orders_and_is_symmetric() {
        assert_eq!(cmp_ci("ml-kem", "ML-KEM-768"), Ordering::Less);
        assert_eq!(cmp_ci("A", "a"), Ordering::Equal);
        assert_eq!(cmp_ci("b", "A"), Ordering::Greater);
    }

    #[test]
    fn layout_modes_follow_the_wireframe_breakpoints() {
        // Too small under 60x18 in either dimension.
        assert_eq!(layout_mode(59, 40), LayoutMode::TooSmall);
        assert_eq!(layout_mode(120, 17), LayoutMode::TooSmall);
        assert_eq!(layout_mode(60, 18), LayoutMode::Narrow);
        assert_eq!(layout_mode(89, 24), LayoutMode::Narrow);
        assert_eq!(layout_mode(90, 28), LayoutMode::Medium);
        assert_eq!(layout_mode(119, 28), LayoutMode::Medium);
        assert_eq!(layout_mode(120, 36), LayoutMode::Wide);
    }

    #[test]
    fn findings_rows_follow_the_layout_arithmetic() {
        // 120x36 wide: 36 - 3 chrome - 1 footer - 1 table header = 31.
        assert_eq!(findings_rows(120, 36), 31);
        // 90x28 medium: body 24, detail 15 → 28 - 5 - 15 = 8.
        assert_eq!(findings_rows(90, 28), 8);
        // 60x20 narrow: 20 - 5 chrome rows - 1 strip = 14.
        assert_eq!(findings_rows(60, 20), 14);
        assert_eq!(findings_rows(59, 10), 0);
        assert_eq!(findings_rows(120, 17), 0);
    }

    #[test]
    fn medium_detail_rows_leave_a_usable_table() {
        // At the minimum medium height the pane takes five rows and the
        // table still renders eight findings rows.
        assert_eq!(super::medium_detail_rows(18), 5);
        assert_eq!(findings_rows(90, 18), 8);
        // The pane grows to its cap, then the table gets the extra rows.
        assert_eq!(super::medium_detail_rows(28), 15);
        assert_eq!(findings_rows(90, 28), 8);
        assert_eq!(super::medium_detail_rows(40), 16);
        assert_eq!(findings_rows(90, 40), 19);
    }

    #[test]
    fn visible_window_never_returns_more_rows_than_the_height() {
        for total in 0..30usize {
            for height in 0..12usize {
                for selected in [
                    None,
                    Some(0),
                    Some(3),
                    Some(total / 2),
                    Some(total.saturating_sub(1)),
                    Some(total + 5),
                ] {
                    let (start, end) = visible_window(total, selected, height);
                    assert!(
                        end - start <= height,
                        "total {total} h {height} sel {selected:?}"
                    );
                    assert!(end <= total);
                    // A zero-height window shows nothing at all; whenever any
                    // row can be shown, the selection must be inside it.
                    if height > 0
                        && let Some(row) = selected.filter(|&row| row < total)
                    {
                        assert!(
                            row >= start && row < end,
                            "selection {row} outside {start}..{end} (total {total}, height {height})"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn visible_window_without_selection_or_rows_shows_the_top() {
        assert_eq!(visible_window(10, None, 4), (0, 4));
        assert_eq!(visible_window(0, Some(0), 4), (0, 0));
        assert_eq!(visible_window(10, Some(9), 4), (6, 10));
        assert_eq!(
            visible_window(3, Some(1), 8),
            (0, 3),
            "fewer rows than the window"
        );
    }

    #[test]
    fn tui_tabs_all_five_enabled() {
        assert_eq!(
            Tab::enabled_indices(),
            vec![
                Tab::Findings.index(),
                Tab::Algorithms.index(),
                Tab::Files.index(),
                Tab::Mosca.index(),
                Tab::Rules.index(),
            ]
        );
        for tab in Tab::ALL {
            assert!(tab.enabled(), "{tab:?} must be enabled");
        }
        // Cycling visits every tab and wraps.
        let mut cursor = Tab::Findings.index();
        for expected in [1, 2, 3, 4, 0] {
            cursor = Tab::next_enabled(cursor);
            assert_eq!(cursor, expected);
        }
        let mut cursor = Tab::Findings.index();
        for expected in [4, 3, 2, 1, 0] {
            cursor = Tab::previous_enabled(cursor);
            assert_eq!(cursor, expected);
        }
    }

    #[test]
    fn tui_tabs_column_filters_match_and_filter_rebuild() {
        let findings = sample();
        let filter = ColumnFilter::Algorithm("rsa-1024".to_owned());
        assert!(filter.matches(&findings[1].finding), "case-insensitive");
        assert!(!filter.matches(&findings[0].finding));
        let filter = ColumnFilter::Path("src/low.py".to_owned());
        assert!(filter.matches(&findings[0].finding));
        assert!(!filter.matches(&findings[1].finding));
        assert!(ColumnFilter::None.matches(&findings[0].finding));
        assert_eq!(ColumnFilter::None.dimension(), None);
        assert_eq!(
            ColumnFilter::Algorithm("x".to_owned()).dimension(),
            Some("algorithm")
        );
        assert_eq!(ColumnFilter::Path("x".to_owned()).dimension(), Some("path"));

        let mut view = View {
            filter: ColumnFilter::Algorithm("RSA-1024".to_owned()),
            ..View::new()
        };
        view.rebuild(&findings);
        assert_eq!(view.indices.len(), 1);
        assert_eq!(
            findings[view.indices[0]].finding.algorithm,
            "RSA-1024".to_owned()
        );

        let mut view = View {
            filter: ColumnFilter::Path("src/low.py".to_owned()),
            ..View::new()
        };
        view.rebuild(&findings);
        assert_eq!(view.indices.len(), 1);
        assert_eq!(findings[view.indices[0]].finding.path, "src/low.py");
    }

    #[test]
    fn tab_indices_round_trip() {
        for (index, tab) in Tab::ALL.iter().enumerate() {
            assert_eq!(Tab::from_index(index), Some(*tab));
            assert_eq!(*tab, Tab::from_index(tab.index()).expect("tab index"));
        }
        assert_eq!(Tab::from_index(5), None);
    }
}
