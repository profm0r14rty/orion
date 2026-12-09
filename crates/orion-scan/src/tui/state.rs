//! The pure application state machine for `orion tui`.
//!
//! [`update`] is the only place behaviour lives: it takes the current
//! [`AppState`] and one [`AppEvent`], mutates the state, and returns the
//! [`Command`]s the app layer must execute. No I/O, no clock, no terminal
//! types — every rule is unit-testable by calling `update` directly.
//! Rendering and worker plumbing consume the state and commands; they never
//! branch on input themselves.

use std::time::Duration;

use crossterm::event::{KeyEvent, KeyModifiers};

use orion_scan_core::model::ScoredFinding;

use crate::tui::event::{AppEvent, TICK_INTERVAL};
use crate::tui::keymap::{self, Action};
use crate::tui::runner::Outcome;
use crate::tui::screens::dashboard::aggregate::{self, WhatIf};
use crate::tui::screens::dashboard::view::{
    ColumnFilter, LayoutMode, Tab, View, findings_rows, layout_mode,
};
use crate::ui::sanitize::safe_display;

/// The screens of the foundation state machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    /// The landing screen: banner, target picker, demo entry.
    Splash,
    /// The live scan: progress counters and cancel.
    Scanning,
    /// The results dashboard: tabs, filters, export.
    Dashboard,
    /// The scan failed and the error panel owns the screen.
    Error,
}

/// How long a scan must run before the progress screen replaces the launch
/// frame. Counted in ticks, never by reading a clock from this module.
pub const SCAN_REVEAL_AFTER: Duration = Duration::from_millis(150);

/// A modal drawn on top of the current screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Overlay {
    /// The keyboard help overlay (`?`).
    Help,
}

/// The starting colour theme; `Auto` queries the terminal in a later phase.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Theme {
    /// Follow the terminal's own light/dark scheme.
    Auto,
    /// The dark brand palette.
    Dark,
    /// The light brand palette.
    Light,
}

impl Theme {
    /// The next theme in the `t` cycle: auto → dark → light → auto.
    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::Auto => Self::Dark,
            Self::Dark => Self::Light,
            Self::Light => Self::Auto,
        }
    }
}

/// A side effect the app layer executes after [`update`] returns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// Leave the event loop; the terminal guard restores the screen.
    Quit,
    /// Start a scan of the state's current target. The scan worker phase
    /// spawns the thread that answers with [`AppEvent::ScanProgress`],
    /// [`AppEvent::ScanDone`] or [`AppEvent::ScanFailed`]; the state machine
    /// has already moved to the scanning screen when this command is issued.
    StartScan,
    /// Ask the running scan worker to stop. The screen transition already
    /// happened inside `update`.
    CancelScan,
}

/// Everything the dashboard knows between frames.
#[derive(Debug)]
pub struct AppState {
    /// The screen currently active.
    pub screen: Screen,
    /// Terminal width in columns, kept current by resize events.
    pub width: u16,
    /// Terminal height in rows, kept current by resize events.
    pub height: u16,
    /// The scan target from the command line (path or repository URL).
    pub target: String,
    /// Whether the active scan is the bundled demo project.
    pub demo: bool,
    /// The starting theme; `t` cycles it.
    pub theme: Theme,
    /// Whether animation is permitted (cleared by `--no-motion`).
    pub motion: bool,
    /// The selected dashboard tab, zero-based.
    pub tab: usize,
    /// The derived findings view: risk filter, sort order and row order.
    pub view: View,
    /// The selected finding, stored by id so filtering can't corrupt it.
    pub selected: Option<String>,
    /// The selected row of each summary tab, indexed by [`Tab::index`].
    /// The Findings tab keeps its selection in `selected` (a finding id).
    pub tab_rows: [usize; 5],
    /// The Mosca what-if sliders (global risk-option overrides).
    pub whatif: WhatIf,
    /// The findings re-scored under [`AppState::whatif`], present only while
    /// an override is active. Same length and order as the outcome's own.
    pub whatif_findings: Option<Vec<ScoredFinding>>,
    /// Whether the narrow layout is showing the full-screen detail pane.
    pub detail_open: bool,
    /// The modal covering the screen, if any.
    pub overlay: Option<Overlay>,
    /// Files counted by the running scan.
    pub scan_done: u64,
    /// Files the running scan expects, when known.
    pub scan_total: u64,
    /// Ticks elapsed since the current scan began.
    pub scan_ticks: u64,
    /// The completed scan, retained for the dashboard.
    pub outcome: Option<Box<Outcome>>,
    /// The last scan failure message, shown by the error panel.
    pub error: Option<String>,
    /// Set when the session ends by interrupt (Ctrl-C or signal) rather than
    /// by a plain quit, so the command can return exit code 130.
    pub interrupted: bool,
}

impl AppState {
    /// Build the initial state.
    ///
    /// Motion starts on the animated splash. With motion off the splash is
    /// skipped entirely and the state starts on the scanning screen, which is
    /// also where the splash lands once its timeline ends or a key/click skips
    /// it.
    #[must_use]
    pub fn new(
        target: String,
        demo: bool,
        theme: Theme,
        motion: bool,
        width: u16,
        height: u16,
    ) -> Self {
        let screen = if motion {
            Screen::Splash
        } else {
            Screen::Scanning
        };
        Self {
            screen,
            width,
            height,
            target,
            demo,
            theme,
            motion,
            tab: 0,
            view: View::default(),
            selected: None,
            tab_rows: [0; 5],
            whatif: WhatIf::default(),
            whatif_findings: None,
            detail_open: false,
            overlay: None,
            scan_done: 0,
            scan_total: 0,
            scan_ticks: 0,
            outcome: None,
            error: None,
            interrupted: false,
        }
    }

    /// The findings the dashboard currently shows: the what-if adjusted
    /// slice while an override is active, the scan's own findings otherwise.
    /// Same length and order either way, so `view.indices` stays valid.
    #[must_use]
    pub fn findings_slice(&self) -> &[ScoredFinding] {
        match (&self.whatif_findings, self.outcome.as_deref()) {
            (Some(adjusted), _) => adjusted,
            (None, Some(outcome)) => outcome.report.findings.as_slice(),
            (None, None) => &[],
        }
    }

    /// Whether the progress view has been on screen long enough to show.
    ///
    /// Time is measured by the tick counter, not a wall clock, so the rule is
    /// deterministic in tests: four 33 ms ticks are still below 150 ms and the
    /// fifth crosses it.
    #[must_use]
    pub fn scanning_visible(&self) -> bool {
        self.screen == Screen::Scanning && self.scan_elapsed() > SCAN_REVEAL_AFTER
    }

    /// Elapsed time of the current scan, derived from the tick counter.
    #[must_use]
    pub fn scan_elapsed(&self) -> Duration {
        TICK_INTERVAL.saturating_mul(u32::try_from(self.scan_ticks).unwrap_or(u32::MAX))
    }

    /// Findings in the completed scan, or zero before one arrives.
    #[must_use]
    pub fn finding_count(&self) -> usize {
        self.outcome
            .as_ref()
            .map_or(0, |outcome| outcome.finding_count())
    }
}

/// Apply one event to the state and report the commands the app layer runs.
///
/// Keys arrive already filtered to presses (the event pump drops releases and
/// repeats); every other event is total. An unhandled event changes nothing
/// and returns no commands.
///
/// While the launch splash owns the screen any key or click dismisses it: the
/// state moves straight to [`Screen::Scanning`]. Quit still wins, so `q` and
/// Ctrl-C keep their global meaning.
#[must_use]
pub fn update(state: &mut AppState, event: AppEvent) -> Vec<Command> {
    match event {
        AppEvent::Key(key) if state.screen == Screen::Splash => {
            if matches!(keymap::action_for(Screen::Splash, &key), Some(Action::Quit)) {
                apply_action(state, Action::Quit, &key)
            } else {
                finish_splash(state);
                Vec::new()
            }
        }
        AppEvent::Mouse(_) if state.screen == Screen::Splash => {
            finish_splash(state);
            Vec::new()
        }
        AppEvent::Key(key) => match keymap::action_for(state.screen, &key) {
            Some(action) => apply_action(state, action, &key),
            None => Vec::new(),
        },
        AppEvent::Mouse(_) => Vec::new(),
        AppEvent::Resize(columns, rows) => {
            state.width = columns;
            state.height = rows;
            Vec::new()
        }
        AppEvent::Tick => {
            if state.screen == Screen::Scanning {
                state.scan_ticks = state.scan_ticks.saturating_add(1);
            }
            Vec::new()
        }
        AppEvent::ScanProgress { done, total } => {
            if state.screen == Screen::Scanning {
                state.scan_done = done;
                state.scan_total = total;
            }
            Vec::new()
        }
        AppEvent::ScanDone(outcome) => {
            if state.screen == Screen::Scanning {
                state.outcome = Some(outcome);
                state.screen = Screen::Dashboard;
                state.error = None;
                state.tab = 0;
                state.view = View::default();
                state.tab_rows = [0; 5];
                state.whatif = WhatIf::default();
                state.whatif_findings = None;
                state.detail_open = false;
                state.view.rebuild(active_findings(
                    state.whatif_findings.as_ref(),
                    state.outcome.as_deref(),
                ));
                // Anchor a visible selection on the first finding so the
                // table opens highlighted; the id survives later filtering.
                set_selected_row(state, 0);
            }
            Vec::new()
        }
        AppEvent::ScanFailed(message) => {
            if state.screen == Screen::Scanning {
                state.screen = Screen::Error;
                state.error = Some(safe_display(&message));
            }
            Vec::new()
        }
    }
}

/// End the launch splash, whether its timeline finished or input skipped it.
///
/// Idempotent: calling it on any other screen changes nothing. The scanning
/// screen is entered with a clean progress slate; phase E6 attaches the worker.
pub fn finish_splash(state: &mut AppState) {
    if state.screen == Screen::Splash {
        state.screen = Screen::Scanning;
        reset_scan(state);
    }
}

/// Perform one mapped action. The screen scope in `keymap` already rejected
/// actions that do not apply; the transitions here stay defensive so direct
/// calls with an arbitrary action cannot corrupt the state.
fn apply_action(state: &mut AppState, action: Action, key: &KeyEvent) -> Vec<Command> {
    match action {
        Action::Quit => {
            // Ctrl-C always interrupts; leaving a live scan, even with `q`,
            // has the same meaning so the process reports 130.
            if key.modifiers.contains(KeyModifiers::CONTROL) || state.screen == Screen::Scanning {
                state.interrupted = true;
            }
            vec![Command::Quit]
        }
        Action::StartScan => {
            state.demo = false;
            begin_scan(state);
            vec![Command::StartScan]
        }
        Action::StartDemo => {
            state.demo = true;
            begin_scan(state);
            vec![Command::StartScan]
        }
        Action::CancelScan => {
            if state.screen == Screen::Scanning {
                state.interrupted = true;
                return vec![Command::CancelScan, Command::Quit];
            }
            Vec::new()
        }
        Action::RetryScan => {
            if state.screen == Screen::Scanning {
                reset_scan(state);
                vec![Command::StartScan]
            } else {
                Vec::new()
            }
        }
        Action::NewScan => {
            state.screen = Screen::Splash;
            reset_scan(state);
            Vec::new()
        }
        Action::ToggleHelp => {
            state.overlay = match state.overlay {
                Some(Overlay::Help) => None,
                None => Some(Overlay::Help),
            };
            Vec::new()
        }
        Action::CloseOverlay => {
            if state.overlay.is_some() {
                state.overlay = None;
            } else if state.detail_open {
                state.detail_open = false;
            } else if state.view.filter != ColumnFilter::None {
                // `Enter`-jump filters are the last thing Esc unwinds.
                state.view.filter = ColumnFilter::None;
                refresh_view(state);
            }
            Vec::new()
        }
        Action::CycleTheme => {
            state.theme = state.theme.next();
            Vec::new()
        }
        Action::SelectTab(index) => {
            if state.screen == Screen::Dashboard
                && Tab::from_index(usize::from(index)).is_some_and(Tab::enabled)
            {
                state.tab = usize::from(index);
            }
            Vec::new()
        }
        Action::NextTab => {
            if state.screen == Screen::Dashboard {
                state.tab = Tab::next_enabled(state.tab);
            }
            Vec::new()
        }
        Action::PrevTab => {
            if state.screen == Screen::Dashboard {
                state.tab = Tab::previous_enabled(state.tab);
            }
            Vec::new()
        }
        Action::MoveDown => {
            if state.screen == Screen::Dashboard {
                move_down(state);
            }
            Vec::new()
        }
        Action::MoveUp => {
            if state.screen == Screen::Dashboard {
                move_up(state);
            }
            Vec::new()
        }
        Action::MoveTop => {
            if state.screen == Screen::Dashboard {
                match current_tab(state) {
                    Some(Tab::Findings) | None => {
                        if !state.view.indices.is_empty() {
                            set_selected_row(state, 0);
                        }
                    }
                    Some(tab @ (Tab::Algorithms | Tab::Files | Tab::Rules)) => {
                        set_summary_row(state, tab, 0);
                    }
                    Some(Tab::Mosca) => {}
                }
            }
            Vec::new()
        }
        Action::MoveBottom => {
            if state.screen == Screen::Dashboard {
                match current_tab(state) {
                    Some(Tab::Findings) | None => {
                        if !state.view.indices.is_empty() {
                            let last = state.view.indices.len() - 1;
                            set_selected_row(state, last);
                        }
                    }
                    Some(tab @ (Tab::Algorithms | Tab::Files | Tab::Rules)) => {
                        let last = summary_row_count(state, tab).saturating_sub(1);
                        set_summary_row(state, tab, last);
                    }
                    Some(Tab::Mosca) => {}
                }
            }
            Vec::new()
        }
        Action::PageUp => {
            if state.screen == Screen::Dashboard {
                move_page(state, -1);
            }
            Vec::new()
        }
        Action::PageDown => {
            if state.screen == Screen::Dashboard {
                move_page(state, 1);
            }
            Vec::new()
        }
        Action::CycleRiskFilter => {
            if state.screen == Screen::Dashboard {
                state.view.risk_filter = state.view.risk_filter.next();
                refresh_view(state);
            }
            Vec::new()
        }
        Action::CycleSort => {
            if state.screen == Screen::Dashboard {
                state.view.sort = state.view.sort.next();
                refresh_view(state);
            }
            Vec::new()
        }
        Action::Activate => {
            if state.screen == Screen::Dashboard {
                activate(state);
            }
            Vec::new()
        }
        Action::WhatIfDecrease => {
            if state.screen == Screen::Dashboard && current_tab(state) == Some(Tab::Mosca) {
                let step = if key.modifiers.contains(KeyModifiers::SHIFT) {
                    aggregate::SLIDER_STEP_FAST
                } else {
                    aggregate::SLIDER_STEP
                };
                state.whatif.adjust(state.whatif.focus, -step);
                apply_sliders(state);
            }
            Vec::new()
        }
        Action::WhatIfIncrease => {
            if state.screen == Screen::Dashboard && current_tab(state) == Some(Tab::Mosca) {
                let step = if key.modifiers.contains(KeyModifiers::SHIFT) {
                    aggregate::SLIDER_STEP_FAST
                } else {
                    aggregate::SLIDER_STEP
                };
                state.whatif.adjust(state.whatif.focus, step);
                apply_sliders(state);
            }
            Vec::new()
        }
        Action::WhatIfReset => {
            if state.screen == Screen::Dashboard && current_tab(state) == Some(Tab::Mosca) {
                state.whatif.reset();
                apply_sliders(state);
            }
            Vec::new()
        }
        // Bound in the playbook for phases that have not landed yet. Each one
        // needs state the foundation does not have (history store, folder
        // picker, export dialog, search box, clipboard), so they intentionally
        // change nothing until their phase extends this match. They must stay
        // bound so the help table is complete and no key leaks through as an
        // unhandled press.
        Action::ShowHistory
        | Action::OpenFolderPicker
        | Action::ExportReport
        | Action::FocusSearch
        | Action::CopyLocation
        | Action::CommandPalette => Vec::new(),
    }
}

/// Move to the scanning screen with a clean slate.
fn begin_scan(state: &mut AppState) {
    state.screen = Screen::Scanning;
    reset_scan(state);
}

/// Clear the per-scan state without touching the screen.
fn reset_scan(state: &mut AppState) {
    state.scan_done = 0;
    state.scan_total = 0;
    state.scan_ticks = 0;
    state.outcome = None;
    state.error = None;
    state.overlay = None;
    state.view = View::default();
    state.selected = None;
    state.tab_rows = [0; 5];
    state.whatif = WhatIf::default();
    state.whatif_findings = None;
    state.detail_open = false;
}

/// The findings the dashboard shows: the what-if adjusted slice while an
/// override is active, the scan's own findings otherwise. Split into fields
/// so callers can mutate `state.view` while reading it (disjoint fields).
#[must_use]
fn active_findings<'a>(
    adjusted: Option<&'a Vec<ScoredFinding>>,
    outcome: Option<&'a Outcome>,
) -> &'a [ScoredFinding] {
    match (adjusted, outcome) {
        (Some(adjusted), _) => adjusted.as_slice(),
        (None, Some(outcome)) => outcome.report.findings.as_slice(),
        (None, None) => &[],
    }
}

/// The findings of the completed scan, or an empty slice before one arrives.
fn findings_of(state: &AppState) -> &[ScoredFinding] {
    active_findings(state.whatif_findings.as_ref(), state.outcome.as_deref())
}

/// The display row of the selected finding, if it is currently visible.
fn selected_row(state: &AppState) -> Option<usize> {
    let id = state.selected.as_deref()?;
    let findings = findings_of(state);
    state.view.indices.iter().position(|&index| {
        findings
            .get(index)
            .is_some_and(|scored| scored.finding.id == id)
    })
}

/// Point the selection at a display row of the current view.
fn set_selected_row(state: &mut AppState, row: usize) {
    let next = state
        .view
        .indices
        .get(row)
        .and_then(|&index| findings_of(state).get(index))
        .map(|scored| scored.finding.id.clone());
    state.selected = next;
}

/// Move the selection by `delta` rows, clamped to the visible range. With no
/// selection yet, any move lands on row zero.
fn move_selection(state: &mut AppState, delta: isize) {
    if state.view.indices.is_empty() {
        return;
    }
    let last = isize::try_from(state.view.indices.len() - 1).unwrap_or(isize::MAX);
    let current = isize::try_from(selected_row(state).unwrap_or(0)).unwrap_or(0);
    let target = usize::try_from(current.saturating_add(delta).clamp(0, last)).unwrap_or(0);
    set_selected_row(state, target);
}

/// Move the selection by one table page (`direction` ±1). The page size is
/// the row count the dashboard renderer actually paints at this size.
fn move_page(state: &mut AppState, direction: isize) {
    let page =
        isize::try_from(findings_rows(state.width, state.height).max(1)).unwrap_or(isize::MAX / 2);
    match current_tab(state) {
        Some(Tab::Findings) | None => move_selection(state, direction.saturating_mul(page)),
        Some(tab @ (Tab::Algorithms | Tab::Files | Tab::Rules)) => {
            let current = i64::try_from(summary_row(state, tab)).unwrap_or(i64::MAX);
            let step = i64::try_from(direction.saturating_mul(page)).unwrap_or(i64::MAX);
            let target = current.saturating_add(step).max(0);
            set_summary_row(state, tab, usize::try_from(target).unwrap_or(usize::MAX));
        }
        Some(Tab::Mosca) => {}
    }
}

/// The active tab; an out-of-range index behaves like Findings.
fn current_tab(state: &AppState) -> Option<Tab> {
    if state.screen == Screen::Dashboard {
        Tab::from_index(state.tab)
    } else {
        None
    }
}

/// One row down: findings rows on Findings, summary rows on the summary
/// tabs, slider focus on Mosca.
fn move_down(state: &mut AppState) {
    match current_tab(state) {
        Some(Tab::Findings) | None => move_selection(state, 1),
        Some(Tab::Mosca) => state.whatif.focus = state.whatif.focus.toggled(),
        Some(tab @ (Tab::Algorithms | Tab::Files | Tab::Rules)) => move_summary(state, tab, 1),
    }
}

/// One row up, mirroring [`move_down`].
fn move_up(state: &mut AppState) {
    match current_tab(state) {
        Some(Tab::Findings) | None => move_selection(state, -1),
        Some(Tab::Mosca) => state.whatif.focus = state.whatif.focus.toggled(),
        Some(tab @ (Tab::Algorithms | Tab::Files | Tab::Rules)) => move_summary(state, tab, -1),
    }
}

/// The stored row of one summary tab.
fn summary_row(state: &AppState, tab: Tab) -> usize {
    state.tab_rows.get(tab.index()).copied().unwrap_or(0)
}

/// Rows the summary tab currently has, from the active findings slice.
fn summary_row_count(state: &AppState, tab: Tab) -> usize {
    match tab {
        Tab::Findings => state.view.indices.len(),
        Tab::Algorithms => aggregate::algorithm_rows(findings_of(state)).len(),
        Tab::Files => aggregate::file_rows(findings_of(state)).len(),
        Tab::Mosca => 0,
        Tab::Rules => state
            .outcome
            .as_deref()
            .map_or(0, |outcome| outcome.rules.len()),
    }
}

/// Store a summary row, clamped into the tab's row set.
fn set_summary_row(state: &mut AppState, tab: Tab, row: usize) {
    let last = summary_row_count(state, tab).saturating_sub(1);
    if let Some(slot) = state.tab_rows.get_mut(tab.index()) {
        *slot = row.min(last);
    }
}

/// Move a summary tab's selection by `delta`, clamped. Empty tabs do nothing.
fn move_summary(state: &mut AppState, tab: Tab, delta: isize) {
    let total = summary_row_count(state, tab);
    if total == 0 {
        return;
    }
    let current = i64::try_from(summary_row(state, tab)).unwrap_or(0);
    let last = i64::try_from(total - 1).unwrap_or(i64::MAX);
    let step = i64::try_from(delta).unwrap_or(i64::MAX);
    let target = current.saturating_add(step).clamp(0, last);
    set_summary_row(state, tab, usize::try_from(target).unwrap_or(0));
}

/// `Enter` on the active tab: toggle the narrow detail pane on Findings,
/// jump to Findings with the row's algorithm/path as the column filter from
/// Algorithms/Files, and do nothing on Mosca and Rules (their rows have no
/// findings-table equivalent to jump with).
fn activate(state: &mut AppState) {
    match current_tab(state) {
        Some(Tab::Findings) | None => {
            if layout_mode(state.width, state.height) == LayoutMode::Narrow
                && state.selected.is_some()
            {
                state.detail_open = !state.detail_open;
            }
        }
        Some(Tab::Algorithms) => {
            let row = summary_row(state, Tab::Algorithms);
            let algorithm = aggregate::algorithm_rows(findings_of(state))
                .get(row)
                .map(|row| row.algorithm.to_owned());
            if let Some(algorithm) = algorithm {
                state.view.filter = ColumnFilter::Algorithm(algorithm);
                state.tab = Tab::Findings.index();
                refresh_view(state);
                set_selected_row(state, 0);
            }
        }
        Some(Tab::Files) => {
            let row = summary_row(state, Tab::Files);
            let path = aggregate::file_rows(findings_of(state))
                .get(row)
                .map(|row| row.path.to_owned());
            if let Some(path) = path {
                state.view.filter = ColumnFilter::Path(path);
                state.tab = Tab::Findings.index();
                refresh_view(state);
                set_selected_row(state, 0);
            }
        }
        Some(Tab::Mosca | Tab::Rules) => {}
    }
}

/// Re-score every finding under the current sliders (or drop the adjusted
/// slice when both are at `auto`) and rebuild the view against the result.
/// This is the inline what-if recompute; [`aggregate::rescore`] is linear.
fn apply_sliders(state: &mut AppState) {
    state.whatif_findings = if state.whatif.is_active() {
        let options = state.whatif.to_options();
        state
            .outcome
            .as_deref()
            .map(|outcome| aggregate::rescore(&outcome.report.findings, &outcome.rules, &options))
    } else {
        None
    };
    refresh_view(state);
}

/// Rebuild the view rows after a filter or sort change. A selected finding
/// that stays visible keeps its highlight; a hidden one yields its place to
/// the nearest row so the selection never silently vanishes.
fn refresh_view(state: &mut AppState) {
    let previous_row = selected_row(state);
    let selected_id = state.selected.clone();
    state.view.rebuild(active_findings(
        state.whatif_findings.as_ref(),
        state.outcome.as_deref(),
    ));
    let still_visible = selected_id.as_deref().is_some_and(|id| {
        state.view.indices.iter().any(|&index| {
            findings_of(state)
                .get(index)
                .is_some_and(|scored| scored.finding.id == id)
        })
    });
    if still_visible {
        return;
    }
    if let Some(row) = previous_row {
        if state.view.indices.is_empty() {
            state.selected = None;
        } else {
            set_selected_row(state, row.min(state.view.indices.len() - 1));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::KeyCode;
    use orion_scan_core::model::{
        AssetType, Context, Finding, FindingSpec, Method, Recommendation, Risk, RiskLevel,
        ScanReport,
    };

    use crate::tui::runner::outcome_for_test;
    use crate::tui::screens::dashboard::aggregate::Slider;
    use crate::tui::screens::dashboard::view::{RiskFilter, SortMode};

    fn state_at(screen: Screen) -> AppState {
        AppState::new("repo".to_string(), false, Theme::Auto, true, 100, 30).with_screen(screen)
    }

    // Test-only screen setter; production enters screens through events.
    impl AppState {
        fn with_screen(mut self, screen: Screen) -> Self {
            self.screen = screen;
            self
        }

        fn findings(&self) -> &[ScoredFinding] {
            findings_of(self)
        }
    }

    fn press(code: KeyCode) -> AppEvent {
        AppEvent::Key(KeyEvent::new(code, KeyModifiers::NONE))
    }

    fn press_ctrl(code: KeyCode) -> AppEvent {
        AppEvent::Key(KeyEvent::new(code, KeyModifiers::CONTROL))
    }

    #[test]
    fn q_quits_from_every_screen() {
        for screen in [
            Screen::Splash,
            Screen::Scanning,
            Screen::Dashboard,
            Screen::Error,
        ] {
            let mut state = state_at(screen);
            assert_eq!(
                update(&mut state, press(KeyCode::Char('q'))),
                vec![Command::Quit],
                "q must quit on {screen:?}"
            );
            assert_eq!(
                state.interrupted,
                screen == Screen::Scanning,
                "only quitting a live scan is an interrupt"
            );
        }
    }

    #[test]
    fn ctrl_c_quits_and_marks_the_exit_as_interrupted() {
        let mut state = state_at(Screen::Dashboard);
        assert_eq!(
            update(&mut state, press_ctrl(KeyCode::Char('c'))),
            vec![Command::Quit]
        );
        assert!(state.interrupted);
    }

    #[test]
    fn resize_updates_the_size() {
        let mut state = state_at(Screen::Splash);
        assert!(update(&mut state, AppEvent::Resize(120, 40)).is_empty());
        assert_eq!((state.width, state.height), (120, 40));
        assert_eq!(state.screen, Screen::Splash, "resize never changes screens");
    }

    #[test]
    fn esc_on_the_dashboard_without_overlay_does_nothing() {
        let mut state = state_at(Screen::Dashboard);
        let commands = update(&mut state, press(KeyCode::Esc));
        assert!(commands.is_empty(), "Esc issued commands: {commands:?}");
        assert_eq!(state.screen, Screen::Dashboard);
        assert_eq!(state.overlay, None);
        assert_eq!((state.width, state.height), (100, 30));
    }

    #[test]
    fn esc_closes_an_open_overlay_on_the_dashboard() {
        let mut state = state_at(Screen::Dashboard);
        let _ = update(&mut state, press(KeyCode::Char('?')));
        assert_eq!(state.overlay, Some(Overlay::Help));
        assert!(update(&mut state, press(KeyCode::Esc)).is_empty());
        assert_eq!(state.overlay, None);
    }

    #[test]
    fn help_toggles() {
        let mut state = state_at(Screen::Dashboard);
        let _ = update(&mut state, press(KeyCode::Char('?')));
        assert_eq!(state.overlay, Some(Overlay::Help));
        let _ = update(&mut state, press(KeyCode::Char('?')));
        assert_eq!(state.overlay, None);
    }

    #[test]
    fn any_key_on_the_splash_ends_it_and_moves_to_scanning() {
        for code in [
            KeyCode::Enter,
            KeyCode::Char('d'),
            KeyCode::Char('x'),
            KeyCode::Esc,
        ] {
            let mut state = state_at(Screen::Splash);
            assert_eq!(
                update(&mut state, press(code)),
                Vec::<Command>::new(),
                "{code:?} must only end the splash"
            );
            assert_eq!(state.screen, Screen::Scanning, "{code:?} did not dismiss");
        }
    }

    #[test]
    fn a_click_on_the_splash_ends_it() {
        let mut state = state_at(Screen::Splash);
        let event = AppEvent::Mouse(crossterm::event::MouseEvent {
            kind: crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
            column: 2,
            row: 2,
            modifiers: KeyModifiers::NONE,
        });
        assert!(update(&mut state, event).is_empty());
        assert_eq!(state.screen, Screen::Scanning);
    }

    #[test]
    fn quit_still_wins_on_the_splash() {
        let mut state = state_at(Screen::Splash);
        assert_eq!(
            update(&mut state, press(KeyCode::Char('q'))),
            vec![Command::Quit]
        );
        assert_eq!(state.screen, Screen::Splash, "quit does not enter scanning");
    }

    #[test]
    fn finish_splash_is_idempotent_and_skipped_without_motion() {
        let mut state = state_at(Screen::Splash);
        finish_splash(&mut state);
        assert_eq!(state.screen, Screen::Scanning);
        finish_splash(&mut state);
        assert_eq!(state.screen, Screen::Scanning);

        let mut still = AppState::new("repo".to_owned(), false, Theme::Dark, false, 100, 30);
        assert_eq!(
            still.screen,
            Screen::Scanning,
            "motion off skips the splash"
        );
        finish_splash(&mut still);
        assert_eq!(still.screen, Screen::Scanning);
    }

    #[test]
    fn esc_while_scanning_cancels_and_quits_with_an_interrupt() {
        let mut state = state_at(Screen::Scanning);
        let _ = update(&mut state, AppEvent::ScanProgress { done: 3, total: 10 });
        assert_eq!(
            update(&mut state, press(KeyCode::Esc)),
            vec![Command::CancelScan, Command::Quit]
        );
        assert!(state.interrupted, "cancelling exits 130 like Ctrl-C");
    }

    #[test]
    fn scanning_view_waits_for_more_than_150_ms_of_ticks() {
        let mut state = state_at(Screen::Scanning);
        assert!(!state.scanning_visible(), "nothing is shown before a tick");

        for _ in 0..4 {
            let _ = update(&mut state, AppEvent::Tick);
        }
        assert_eq!(state.scan_elapsed(), Duration::from_millis(132));
        assert!(!state.scanning_visible(), "132 ms is still below the floor");

        let _ = update(&mut state, AppEvent::Tick);
        assert_eq!(state.scan_elapsed(), Duration::from_millis(165));
        assert!(state.scanning_visible(), "165 ms crosses the 150 ms floor");

        let mut idle = state_at(Screen::Dashboard);
        for _ in 0..10 {
            let _ = update(&mut idle, AppEvent::Tick);
        }
        assert_eq!(idle.scan_ticks, 0, "ticks only count while scanning");
        assert!(!idle.scanning_visible());
    }

    #[test]
    fn scan_progress_updates_counters_only_while_scanning() {
        let mut state = state_at(Screen::Scanning);
        let _ = update(&mut state, AppEvent::ScanProgress { done: 7, total: 9 });
        assert_eq!((state.scan_done, state.scan_total), (7, 9));

        let mut idle = state_at(Screen::Dashboard);
        let _ = update(&mut idle, AppEvent::ScanProgress { done: 5, total: 5 });
        assert_eq!((idle.scan_done, idle.scan_total), (0, 0));
    }

    #[test]
    fn scan_done_lands_on_the_dashboard_and_failed_opens_the_error_screen() {
        let mut state = state_at(Screen::Scanning);
        let outcome = outcome_for_test(ScanReport::new("test", "repo"));
        let _ = update(&mut state, AppEvent::ScanDone(Box::new(outcome)));
        assert_eq!(state.screen, Screen::Dashboard);
        assert_eq!(state.finding_count(), 0);

        let mut failed = state_at(Screen::Scanning);
        let _ = update(
            &mut failed,
            AppEvent::ScanFailed("permission denied".to_string()),
        );
        assert_eq!(failed.error.as_deref(), Some("permission denied"));
        assert_eq!(failed.screen, Screen::Error);

        let mut hostile = state_at(Screen::Scanning);
        let _ = update(
            &mut hostile,
            AppEvent::ScanFailed("bad \u{1b}[31mpath".to_string()),
        );
        let message = hostile.error.as_deref().expect("error message");
        assert!(
            !message.contains('\u{1b}'),
            "raw escape survived: {message:?}"
        );
        assert!(
            message.contains("^["),
            "escape must be visible: {message:?}"
        );
    }

    #[test]
    fn scan_events_on_other_screens_are_inert() {
        let mut state = state_at(Screen::Splash);
        let outcome = outcome_for_test(ScanReport::new("test", "repo"));
        let _ = update(&mut state, AppEvent::ScanDone(Box::new(outcome)));
        assert_eq!(state.screen, Screen::Splash);
        assert_eq!(state.error, None);
    }

    #[test]
    fn theme_cycles_forward() {
        let mut state = state_at(Screen::Dashboard);
        for expected in [Theme::Dark, Theme::Light, Theme::Auto] {
            let _ = update(&mut state, press(KeyCode::Char('t')));
            assert_eq!(state.theme, expected);
        }
    }

    #[test]
    fn dashboard_keys_select_tabs_and_n_returns_to_the_splash() {
        let mut state = state_at(Screen::Dashboard);
        let _ = update(&mut state, press(KeyCode::Char('1')));
        assert_eq!(state.tab, 0);
        assert!(update(&mut state, press(KeyCode::Char('n'))).is_empty());
        assert_eq!(state.screen, Screen::Splash);
    }

    #[test]
    fn tui_tabs_all_five_reachable_by_keys() {
        // E9: 1..5, Tab and Shift-Tab all reach every tab.
        for (digit, index) in [('1', 0usize), ('2', 1), ('3', 2), ('4', 3), ('5', 4)] {
            let mut state = dashboard_state();
            let _ = update(&mut state, press(KeyCode::Char(digit)));
            assert_eq!(state.tab, index, "'{digit}' must select tab {index}");
        }
        let mut state = dashboard_state();
        for expected in [1, 2, 3, 4, 0] {
            let _ = update(
                &mut state,
                AppEvent::Key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE)),
            );
            assert_eq!(state.tab, expected, "Tab cycle");
        }
        let mut state = dashboard_state();
        for expected in [4, 3, 2, 1, 0] {
            let _ = update(
                &mut state,
                AppEvent::Key(KeyEvent::new(KeyCode::BackTab, KeyModifiers::NONE)),
            );
            assert_eq!(state.tab, expected, "Shift-Tab cycle");
        }
    }

    /// Move to a tab through its number key so tests exercise the real path.
    fn go_to_tab(state: &mut AppState, index: usize) {
        let digit = char::from_digit(u32::try_from(index + 1).expect("tab index fits u32"), 10)
            .expect("tab digits are 1..5");
        let _ = update(state, press(KeyCode::Char(digit)));
        assert_eq!(state.tab, index, "go to tab {index}");
    }

    #[test]
    fn tui_tabs_algorithms_row_keys_move_the_summary_selection() {
        let mut state = dashboard_state();
        go_to_tab(&mut state, Tab::Algorithms.index());

        let _ = update(&mut state, press(KeyCode::Char('j')));
        assert_eq!(state.tab_rows[Tab::Algorithms.index()], 1);
        let _ = update(&mut state, press(KeyCode::Char('G')));
        assert_eq!(state.tab_rows[Tab::Algorithms.index()], 4);
        let _ = update(&mut state, press(KeyCode::Char('j')));
        assert_eq!(
            state.tab_rows[Tab::Algorithms.index()],
            4,
            "clamps at the last row"
        );
        let _ = update(&mut state, press(KeyCode::Char('g')));
        assert_eq!(state.tab_rows[Tab::Algorithms.index()], 0);
    }

    #[test]
    fn tui_tabs_summary_selection_survives_tab_switches() {
        let mut state = dashboard_state();
        go_to_tab(&mut state, Tab::Algorithms.index());
        for _ in 0..2 {
            let _ = update(&mut state, press(KeyCode::Char('j')));
        }
        go_to_tab(&mut state, Tab::Files.index());
        let _ = update(&mut state, press(KeyCode::Char('k')));
        let _ = update(&mut state, press(KeyCode::Char('j')));
        go_to_tab(&mut state, Tab::Algorithms.index());
        assert_eq!(state.tab_rows[Tab::Algorithms.index()], 2, "kept per tab");
        go_to_tab(&mut state, Tab::Files.index());
        assert_eq!(state.tab_rows[Tab::Files.index()], 1, "kept per tab");
    }

    #[test]
    fn tui_tabs_enter_from_algorithms_jumps_to_filtered_findings() {
        let mut state = dashboard_state();
        go_to_tab(&mut state, Tab::Algorithms.index());
        // Row 0 is the critical group (aggregate sorts worst risk first).
        let _ = update(&mut state, press(KeyCode::Enter));
        assert_eq!(state.tab, Tab::Findings.index(), "Enter jumps to Findings");
        assert_eq!(
            state.view.filter,
            ColumnFilter::Algorithm("RSA-1024".to_owned()),
            "algorithm applied as filter"
        );
        assert_eq!(
            state.view.indices.len(),
            1,
            "only the RSA-1024 finding remains"
        );
        assert_eq!(
            state.selected.as_deref(),
            Some(state.findings()[state.view.indices[0]].finding.id.as_str()),
            "selection anchors on the filtered row"
        );

        // Esc unwinds the filter and the table is whole again.
        let _ = update(&mut state, press(KeyCode::Esc));
        assert_eq!(state.view.filter, ColumnFilter::None);
        assert_eq!(state.view.indices.len(), 5);
    }

    #[test]
    fn tui_tabs_enter_from_files_filters_to_the_path() {
        let mut state = dashboard_state();
        go_to_tab(&mut state, Tab::Files.index());
        let _ = update(&mut state, press(KeyCode::Char('j')));
        let _ = update(&mut state, press(KeyCode::Enter));
        assert_eq!(state.tab, Tab::Findings.index());
        assert_eq!(
            state.view.filter,
            ColumnFilter::Path("src/high.py".to_owned())
        );
        assert_eq!(state.view.indices.len(), 1);
        // The row selection and the column filter combine.
        let _ = update(&mut state, press(KeyCode::Char('f')));
        assert_eq!(state.view.risk_filter, RiskFilter::HighPlus);
        assert_eq!(state.view.indices.len(), 1, "the high row passes both");
    }

    #[test]
    fn tui_tabs_enter_is_inert_on_mosca_and_rules() {
        for tab in [Tab::Mosca, Tab::Rules] {
            let mut state = dashboard_state();
            go_to_tab(&mut state, tab.index());
            let (before_tab, before_filter) = (state.tab, state.view.filter.clone());
            let _ = update(&mut state, press(KeyCode::Enter));
            assert_eq!(
                (state.tab, &state.view.filter),
                (before_tab, &before_filter),
                "{tab:?}"
            );
        }
    }

    #[test]
    fn tui_tabs_esc_prefers_overlays_then_the_filter() {
        let mut state = dashboard_state();
        go_to_tab(&mut state, Tab::Algorithms.index());
        let _ = update(&mut state, press(KeyCode::Enter));
        assert_ne!(state.view.filter, ColumnFilter::None);
        // Help overlay first, then the filter survives that Esc.
        let _ = update(&mut state, press(KeyCode::Char('?')));
        let _ = update(&mut state, press(KeyCode::Esc));
        assert_eq!(state.overlay, None, "overlay closed first");
        assert_ne!(state.view.filter, ColumnFilter::None, "filter still set");
        let _ = update(&mut state, press(KeyCode::Esc));
        assert_eq!(
            state.view.filter,
            ColumnFilter::None,
            "then the filter cleared"
        );
        let _ = update(&mut state, press(KeyCode::Esc));
        assert_eq!(
            state.screen,
            Screen::Dashboard,
            "a free Esc changes nothing"
        );
    }

    #[test]
    fn tui_tabs_mosca_j_k_toggle_slider_focus_not_rows() {
        let mut state = dashboard_state();
        go_to_tab(&mut state, Tab::Mosca.index());
        assert_eq!(state.whatif.focus, Slider::ShelfLife);
        let selected_before = state.selected.clone();
        let _ = update(&mut state, press(KeyCode::Char('j')));
        assert_eq!(state.whatif.focus, Slider::MigrationTime);
        let _ = update(&mut state, press(KeyCode::Char('k')));
        assert_eq!(state.whatif.focus, Slider::ShelfLife);
        assert_eq!(
            state.selected, selected_before,
            "finding selection untouched"
        );
    }

    #[test]
    fn tui_tabs_slider_keys_step_clamp_and_reset() {
        let mut state = dashboard_state();
        go_to_tab(&mut state, Tab::Mosca.index());

        let _ = update(&mut state, press(KeyCode::Right));
        assert_eq!(state.whatif.shelf_life_years, 1);
        let _ = update(&mut state, press(KeyCode::Left));
        let _ = update(&mut state, press(KeyCode::Left));
        assert_eq!(state.whatif.shelf_life_years, 0, "clamps at auto");
        assert_eq!(state.whatif_findings, None, "back at default: no slice");

        let _ = update(
            &mut state,
            AppEvent::Key(KeyEvent::new(KeyCode::Right, KeyModifiers::SHIFT)),
        );
        assert_eq!(state.whatif.shelf_life_years, 5, "shift steps by five");
        for _ in 0..40 {
            let _ = update(&mut state, press(KeyCode::Right));
        }
        assert_eq!(
            state.whatif.shelf_life_years,
            aggregate::MAX_SLIDER_YEARS,
            "clamps at the top"
        );

        let _ = update(&mut state, press(KeyCode::Char('0')));
        assert_eq!(state.whatif.shelf_life_years, 0);
        assert_eq!(
            state.whatif_findings, None,
            "reset drops the adjusted slice"
        );

        // The focused slider moves; the other one stays.
        let _ = update(&mut state, press(KeyCode::Char('j'))); // focus X
        let _ = update(&mut state, press(KeyCode::Right));
        assert_eq!(state.whatif.migration_time_years, 1);
        assert_eq!(state.whatif.shelf_life_years, 0);
        assert!(state.whatif_findings.is_some(), "override active");

        // The keys are inert off the Mosca tab.
        go_to_tab(&mut state, Tab::Findings.index());
        let _ = update(&mut state, press(KeyCode::Right));
        let _ = update(&mut state, press(KeyCode::Char('0')));
        assert_eq!(
            state.whatif.migration_time_years, 1,
            "unchanged on Findings"
        );
    }

    #[test]
    fn tui_tabs_slider_change_rescores_inline() {
        let mut state = dashboard_state();
        go_to_tab(&mut state, Tab::Mosca.index());
        assert_eq!(state.whatif_findings, None, "starts at the scan's numbers");

        let _ = update(&mut state, press(KeyCode::Right));
        let adjusted = state.whatif_findings.as_ref().expect("rescored slice");
        assert_eq!(
            adjusted.len(),
            state.findings().len(),
            "slice stays aligned"
        );
        for scored in adjusted {
            if scored.finding.quantum_vulnerable {
                assert_eq!(scored.risk.shelf_life_years, 1.0, "Y override applied");
            } else {
                // The quantum-safe short-circuit ignores overrides, exactly
                // as in the risk engine.
                assert_eq!(scored.risk.shelf_life_years, 0.0, "short-circuit kept");
                assert_eq!(
                    scored.risk.level,
                    orion_scan_core::model::RiskLevel::QuantumSafe
                );
            }
        }
        assert_eq!(
            adjusted[0].finding.id,
            state.findings()[0].finding.id,
            "ids survive the rescore (selection is by id)"
        );
    }

    #[test]
    fn tui_tabs_whatif_recompute_equals_a_direct_score() {
        use orion_scan_core::model::ScanReport;
        use orion_scan_core::risk::{RiskOptions, score};
        use orion_scan_core::rules::RuleSet;

        let rules = RuleSet::embedded().expect("embedded rules");
        let raw: Vec<orion_scan_core::model::Finding> = (0..50u32)
            .map(|n| raw_finding(&format!("src/f{n}.py"), n + 1, "RSA", Some(2048)))
            .collect();
        let baseline = score(&raw, &rules, &RiskOptions::default());

        let mut report = ScanReport::new("test", "repo");
        report.files_scanned = 50;
        report.findings = baseline;
        let mut state = state_at(Screen::Scanning);
        let _ = update(
            &mut state,
            AppEvent::ScanDone(Box::new(outcome_for_test(report))),
        );
        go_to_tab(&mut state, Tab::Mosca.index());

        // Y = 4 on the shelf-life slider, X = 9 on the migration slider.
        for _ in 0..4 {
            let _ = update(&mut state, press(KeyCode::Right));
        }
        let _ = update(&mut state, press(KeyCode::Char('j')));
        for _ in 0..9 {
            let _ = update(&mut state, press(KeyCode::Right));
        }
        let expected = score(
            &raw,
            &rules,
            &RiskOptions {
                shelf_life: Some(4.0),
                migration_time: Some(9.0),
            },
        );
        let adjusted = state.whatif_findings.as_ref().expect("adjusted slice");
        assert_eq!(adjusted.len(), expected.len());
        for (got, want) in adjusted.iter().zip(&expected) {
            assert_eq!(got.finding.id, want.finding.id);
            assert_eq!(got.recommendation, want.recommendation);
            assert_eq!(
                got.risk.migration_time_years,
                want.risk.migration_time_years
            );
            assert_eq!(got.risk.shelf_life_years, want.risk.shelf_life_years);
            assert_eq!(
                got.risk.threat_horizon_years,
                want.risk.threat_horizon_years
            );
            assert_eq!(got.risk.urgency_ratio, want.risk.urgency_ratio);
            assert_eq!(got.risk.level, want.risk.level);
        }
    }

    #[test]
    fn tui_tabs_whatif_rescores_ten_thousand_findings_fast() {
        use orion_scan_core::model::ScanReport;
        use orion_scan_core::risk::{RiskOptions, score};
        use orion_scan_core::rules::RuleSet;
        use std::time::Instant;

        let rules = RuleSet::embedded().expect("embedded rules");
        let raw: Vec<orion_scan_core::model::Finding> = (0..10_000u32)
            .map(|n| raw_finding(&format!("src/f{n}.py"), n + 1, "RSA", Some(2048)))
            .collect();
        let mut report = ScanReport::new("test", "repo");
        report.findings = score(&raw, &rules, &RiskOptions::default());
        let mut state = state_at(Screen::Scanning);
        let _ = update(
            &mut state,
            AppEvent::ScanDone(Box::new(outcome_for_test(report))),
        );
        go_to_tab(&mut state, Tab::Mosca.index());

        // One slider press re-scores the whole slice inline. Generous bound:
        // the key must feel instantaneous, a debug build may be much slower.
        let start = Instant::now();
        let _ = update(&mut state, press(KeyCode::Right));
        let elapsed = start.elapsed();
        assert!(
            state
                .whatif_findings
                .as_ref()
                .is_some_and(|slice| slice.len() == 10_000)
        );
        assert!(
            elapsed < std::time::Duration::from_millis(500),
            "10k inline rescore took {elapsed:?}"
        );
    }

    #[must_use]
    fn raw_finding(
        path: &str,
        line: u32,
        algorithm: &str,
        key_size_bits: Option<u32>,
    ) -> orion_scan_core::model::Finding {
        orion_scan_core::model::Finding::new(orion_scan_core::model::FindingSpec {
            rule_id: "ORION-ASYM-001".to_owned(),
            path: path.to_owned(),
            line,
            column: 1,
            matched_text: format!("{algorithm} call"),
            asset_type: AssetType::Algorithm,
            algorithm: algorithm.to_owned(),
            family: "asymmetric".to_owned(),
            key_size_bits,
            quantum_vulnerable: true,
            classically_broken: false,
            confidence: 1.0,
            language: "python".to_owned(),
            method: Method::Regex,
            context: Context::Code,
        })
        .expect("test finding must be valid")
    }

    #[test]
    fn unbound_keys_and_ticks_change_nothing() {
        let mut state = state_at(Screen::Dashboard);
        let before = (state.screen, state.tab, state.overlay);
        assert!(update(&mut state, AppEvent::Tick).is_empty());
        assert!(update(&mut state, press(KeyCode::Char('z'))).is_empty());
        assert_eq!((state.screen, state.tab, state.overlay), before);
    }

    #[test]
    fn reserved_actions_are_inert_until_their_phases_land() {
        // These bindings exist so help and docs-check see the full design;
        // update must accept them without corrupting anything.
        let mut state = state_at(Screen::Dashboard);
        for action in [
            Action::ShowHistory,
            Action::OpenFolderPicker,
            Action::ExportReport,
            Action::FocusSearch,
            Action::CopyLocation,
            Action::CommandPalette,
        ] {
            assert!(
                apply_action(
                    &mut state,
                    action,
                    &KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE)
                )
                .is_empty(),
                "{action:?} must not command anything yet"
            );
        }
        assert_eq!(state.screen, Screen::Dashboard);
    }

    /// Findings with one level each, for the dashboard view tests.
    fn dashboard_finding(
        path: &str,
        line: u32,
        algorithm: &str,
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
                rule_id: "ORION-ASYM-001".to_owned(),
                path: path.to_owned(),
                line,
                column: 1,
                matched_text: algorithm.to_owned(),
                asset_type: AssetType::Algorithm,
                algorithm: algorithm.to_owned(),
                family: "asymmetric".to_owned(),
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
                algorithm: "ML-KEM (FIPS 203)".to_owned(),
                fips_reference: "FIPS 203".to_owned(),
                rationale: "Quantum-resistant.".to_owned(),
                latency_note: "Comparable.".to_owned(),
                migration_note: "Replace.".to_owned(),
            },
        }
    }

    fn populated_outcome() -> Outcome {
        let mut report = ScanReport::new("test", "repo");
        report.files_scanned = 7;
        report.findings = vec![
            dashboard_finding("src/low.py", 9, "RSA-4096", RiskLevel::Low),
            dashboard_finding("src/safe.py", 2, "ML-KEM-768", RiskLevel::QuantumSafe),
            dashboard_finding("src/crit.py", 3, "RSA-1024", RiskLevel::Critical),
            dashboard_finding("src/high.py", 4, "ECDSA-256", RiskLevel::High),
            dashboard_finding("src/med.py", 5, "DH-2048", RiskLevel::Medium),
        ];
        outcome_for_test(report)
    }

    fn dashboard_state() -> AppState {
        let mut state = state_at(Screen::Scanning);
        let _ = update(
            &mut state,
            AppEvent::ScanDone(Box::new(populated_outcome())),
        );
        assert_eq!(state.screen, Screen::Dashboard);
        state
    }

    fn selected_id(state: &AppState) -> Option<&str> {
        state.selected.as_deref()
    }

    #[test]
    fn tui_dashboard_scan_done_builds_the_view_and_selects_the_first_row() {
        let state = dashboard_state();
        assert_eq!(state.view.indices.len(), 5);
        // Risk sort: critical first.
        let first = state.view.indices[0];
        assert_eq!(
            state.findings().get(first).map(|s| s.risk.level),
            Some(RiskLevel::Critical)
        );
        assert_eq!(
            selected_id(&state),
            state.findings().get(first).map(|s| s.finding.id.as_str())
        );
    }

    #[test]
    fn tui_detail_enter_toggles_the_narrow_full_screen_pane() {
        let mut narrow = AppState::new("repo".to_owned(), false, Theme::Dark, false, 60, 20)
            .with_screen(Screen::Scanning);
        let _ = update(
            &mut narrow,
            AppEvent::ScanDone(Box::new(populated_outcome())),
        );
        assert_eq!(narrow.screen, Screen::Dashboard);
        assert!(!narrow.detail_open, "the pane starts closed");

        let _ = update(&mut narrow, press(KeyCode::Enter));
        assert!(narrow.detail_open, "Enter opens the narrow pane");
        let _ = update(&mut narrow, press(KeyCode::Enter));
        assert!(!narrow.detail_open, "Enter closes it again");

        let _ = update(&mut narrow, press(KeyCode::Enter));
        let _ = update(&mut narrow, press(KeyCode::Esc));
        assert!(!narrow.detail_open, "Esc closes the pane");

        // Wide and medium show the pane inline, so Enter never toggles it.
        for (width, height) in [(120u16, 36u16), (90, 28)] {
            let mut state =
                AppState::new("repo".to_owned(), false, Theme::Dark, false, width, height)
                    .with_screen(Screen::Scanning);
            let _ = update(
                &mut state,
                AppEvent::ScanDone(Box::new(populated_outcome())),
            );
            let _ = update(&mut state, press(KeyCode::Enter));
            assert!(!state.detail_open, "{width}x{height} must stay inline");
        }
    }

    #[test]
    fn tui_dashboard_risk_filter_cycle_preserves_a_visible_selection() {
        let mut state = dashboard_state();
        // Move to the high-risk row (critical, high under risk sort).
        let _ = update(&mut state, press(KeyCode::Char('j')));
        let high_id = state.selected.clone();
        assert_eq!(
            high_id,
            state
                .findings()
                .iter()
                .find(|s| s.risk.level == RiskLevel::High)
                .map(|s| s.finding.id.clone())
        );

        // f → HighPlus keeps critical+high: the selection survives.
        let _ = update(&mut state, press(KeyCode::Char('f')));
        assert_eq!(state.view.risk_filter, RiskFilter::HighPlus);
        assert_eq!(state.view.indices.len(), 2);
        assert_eq!(
            state.selected, high_id,
            "still-visible finding keeps its highlight"
        );
    }

    #[test]
    fn tui_dashboard_risk_filter_cycle_reanchors_a_hidden_selection() {
        let mut state = dashboard_state();
        // Select the quantum-safe row by walking to the last row.
        let _ = update(&mut state, press(KeyCode::Char('G')));
        let safe_id = state.selected.clone();
        assert_eq!(
            safe_id,
            state
                .findings()
                .iter()
                .find(|s| s.risk.level == RiskLevel::QuantumSafe)
                .map(|s| s.finding.id.clone())
        );

        // f → HighPlus hides it: the selection moves to the nearest row.
        let _ = update(&mut state, press(KeyCode::Char('f')));
        assert_ne!(
            state.selected, safe_id,
            "hidden finding cannot stay selected"
        );
        assert!(
            state
                .view
                .indices
                .iter()
                .any(|&i| state.findings()[i].finding.id
                    == *state.selected.as_deref().expect("selected")),
            "selection must remain a visible row"
        );
    }

    #[test]
    fn tui_dashboard_sort_cycle_changes_rows_and_round_trips() {
        let mut state = dashboard_state();
        let risk_order = state.view.indices.clone();

        let _ = update(&mut state, press(KeyCode::Char('s')));
        assert_eq!(state.view.sort, SortMode::Path);
        let path_order = state.view.indices.clone();
        assert_ne!(risk_order, path_order);

        let _ = update(&mut state, press(KeyCode::Char('s')));
        assert_eq!(state.view.sort, SortMode::Algorithm);
        let _ = update(&mut state, press(KeyCode::Char('s')));
        assert_eq!(state.view.sort, SortMode::Risk);
        assert_eq!(
            state.view.indices, risk_order,
            "cycling back is byte-identical"
        );
    }

    #[test]
    fn tui_dashboard_movement_clamps_at_both_ends() {
        let mut state = dashboard_state();
        let _ = update(&mut state, press(KeyCode::Char('g')));
        let first = state.selected.clone();

        let _ = update(&mut state, press(KeyCode::Char('k')));
        assert_eq!(state.selected, first, "k at the top stays at the top");

        for _ in 0..10 {
            let _ = update(&mut state, press(KeyCode::Char('j')));
        }
        let last = state.view.indices.len() - 1;
        assert_eq!(
            state.selected,
            Some(
                state.findings()[state.view.indices[last]]
                    .finding
                    .id
                    .clone()
            ),
            "j clamps at the last row"
        );

        let _ = update(&mut state, press(KeyCode::Home));
        assert_eq!(state.selected, first);
        let _ = update(&mut state, press(KeyCode::End));
        assert_ne!(state.selected, first);
    }

    #[test]
    fn tui_dashboard_page_keys_use_the_rendered_table_height() {
        // 120x36 wide: 32 rows fit; 40 findings => PageDown from the top lands
        // on row 32 (0-based), not on row 1.
        let mut state = AppState::new("repo".to_owned(), false, Theme::Dark, true, 120, 36)
            .with_screen(Screen::Scanning);
        let mut report = ScanReport::new("test", "repo");
        report.findings = (0..40)
            .map(|n| {
                dashboard_finding(
                    &format!("src/f{n:02}.py"),
                    n + 1,
                    "RSA-1024",
                    RiskLevel::High,
                )
            })
            .collect();
        let _ = update(
            &mut state,
            AppEvent::ScanDone(Box::new(outcome_for_test(report))),
        );
        assert_eq!(state.view.indices.len(), 40);

        let _ = update(&mut state, press(KeyCode::PageDown));
        let page = findings_rows(120, 36);
        assert_eq!(selected_row(&state), Some(page));
        let _ = update(&mut state, press(KeyCode::PageUp));
        assert_eq!(selected_row(&state), Some(0));
    }

    #[test]
    fn tui_dashboard_resize_keeps_the_selected_id() {
        let mut state = dashboard_state();
        let _ = update(&mut state, press(KeyCode::Char('G')));
        let before = state.selected.clone();
        let _ = update(&mut state, AppEvent::Resize(64, 20));
        assert_eq!(state.selected, before, "resize never moves the selection");
        let _ = update(&mut state, AppEvent::Resize(200, 60));
        assert_eq!(state.selected, before);
    }

    #[test]
    fn tui_dashboard_keys_are_inert_off_the_dashboard() {
        // (The splash is deliberately dismissed by any key, tested above, so
        // only the non-splash screens must ignore dashboard keys.)
        for screen in [Screen::Scanning, Screen::Error] {
            let mut state = state_at(screen);
            let before = (
                state.tab,
                state.view.clone().indices,
                state.selected.clone(),
            );
            for code in ['j', 'k', 'f', 's', 'g'] {
                let _ = update(&mut state, press(KeyCode::Char(code)));
            }
            let _ = update(
                &mut state,
                AppEvent::Key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE)),
            );
            assert_eq!(
                (state.tab, state.view.indices, state.selected),
                before,
                "{screen:?}"
            );
            assert_eq!(state.screen, screen);
        }
    }

    #[test]
    fn tui_dashboard_new_scan_clears_the_view() {
        let mut state = dashboard_state();
        assert!(state.outcome.is_some() && state.selected.is_some());
        let _ = update(&mut state, press(KeyCode::Char('n')));
        assert_eq!(state.screen, Screen::Splash);
        assert!(state.view.indices.is_empty());
        assert_eq!(state.selected, None);
    }
}
