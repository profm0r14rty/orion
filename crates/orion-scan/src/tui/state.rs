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

use crate::tui::event::{AppEvent, TICK_INTERVAL};
use crate::tui::keymap::{self, Action};
use crate::tui::runner::Outcome;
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
            overlay: None,
            scan_done: 0,
            scan_total: 0,
            scan_ticks: 0,
            outcome: None,
            error: None,
            interrupted: false,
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
            state.overlay = None;
            Vec::new()
        }
        Action::CycleTheme => {
            state.theme = state.theme.next();
            Vec::new()
        }
        Action::SelectTab(index) => {
            if state.screen == Screen::Dashboard {
                state.tab = usize::from(index);
            }
            Vec::new()
        }
        // Bound in the playbook for phases that have not landed yet. Each one
        // needs state the foundation does not have (history store, folder
        // picker, export dialog, filter set, search box, sort mode, clipboard),
        // so they intentionally change nothing until their phase extends this
        // match. They must stay bound so the help table is complete and no key
        // leaks through as an unhandled press.
        Action::ShowHistory
        | Action::OpenFolderPicker
        | Action::ExportReport
        | Action::ToggleFilter(_)
        | Action::FocusSearch
        | Action::CycleSort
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::KeyCode;
    use orion_scan_core::model::{RiskLevel, ScanReport};

    use crate::tui::runner::outcome_for_test;

    fn state_at(screen: Screen) -> AppState {
        AppState::new("repo".to_string(), false, Theme::Auto, true, 100, 30).with_screen(screen)
    }

    // Test-only screen setter; production enters screens through events.
    impl AppState {
        fn with_screen(mut self, screen: Screen) -> Self {
            self.screen = screen;
            self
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
        let _ = update(&mut state, press(KeyCode::Char('3')));
        assert_eq!(state.tab, 2);
        assert!(update(&mut state, press(KeyCode::Char('n'))).is_empty());
        assert_eq!(state.screen, Screen::Splash);
    }

    #[test]
    fn tab_keys_do_not_move_off_the_dashboard() {
        let mut state = state_at(Screen::Dashboard);
        assert!(update(&mut state, press(KeyCode::Char('2'))).is_empty());
        assert_eq!(state.tab, 1);
        assert_eq!(state.screen, Screen::Dashboard);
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
            Action::ToggleFilter(RiskLevel::Critical),
            Action::FocusSearch,
            Action::CycleSort,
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
}
