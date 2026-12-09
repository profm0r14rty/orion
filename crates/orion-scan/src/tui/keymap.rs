//! The E-design keymap as data.
//!
//! Every binding the batch-E playbook defines for `orion tui` lives in this
//! table: a scoped key, its human label, and the [`Action`] it performs. The
//! help overlay and `cargo xtask docs-check` consume the same rows later, and
//! [`crate::tui::state::update`] is the only behaviour consumer, so a binding
//! can never be handled in one place and forgotten in another.
//!
//! Matching is exact on the key code and on Control/Alt; Shift is ignored
//! because terminals disagree about reporting it. A row scoped to a screen
//! wins over a [`Scope::Global`] row, which is how `h` can be history on the
//! splash while `Tab`, `f` and `s` belong to the dashboard only.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::tui::state::Screen;

/// What a bound key performs. Variants whose state arrives in a later phase
/// are already bound and routed; `update` documents them as inert.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Leave the TUI (bound to `q` and Ctrl-C).
    Quit,
    /// Start a scan of the configured target (`Enter` on the splash).
    StartScan,
    /// Start a scan of the bundled demo project (`d` on the splash).
    StartDemo,
    /// Ask the running scan to stop and return to the splash (`Esc` while scanning).
    CancelScan,
    /// Re-run the current scan after a failure (`r` on the scanning error).
    RetryScan,
    /// Leave the dashboard back to the splash (`n`, or `b` on the error panel).
    NewScan,
    /// Show or hide the help overlay (`?`).
    ToggleHelp,
    /// Dismiss the open overlay (`Esc` on the dashboard).
    CloseOverlay,
    /// Cycle the theme auto → dark → light (`t`).
    CycleTheme,
    /// Toggle animation on or off (`m`).
    ToggleMotion,
    /// Re-run the current scan, keeping the dashboard filters and tab (`r`).
    Rescan,
    /// Jump to a dashboard tab, zero-based (`1`..`5`).
    SelectTab(u8),
    /// Move to the next enabled tab (`Tab`); disabled tabs are skipped.
    NextTab,
    /// Move to the previous enabled tab (`Shift-Tab`).
    PrevTab,
    /// One finding down (`j`, Down).
    MoveDown,
    /// One finding up (`k`, Up).
    MoveUp,
    /// First finding (`g`, Home).
    MoveTop,
    /// Last finding (`G`, End).
    MoveBottom,
    /// One page up in the findings table (`PgUp`).
    PageUp,
    /// One page down in the findings table (`PgDn`).
    PageDown,
    /// Cycle the risk filter all → high+ → critical → safe (`f`).
    CycleRiskFilter,
    /// Cycle the findings sort risk → path → algorithm (`s`).
    CycleSort,
    /// Open or activate the current row (`Enter` on the dashboard): toggle
    /// the narrow detail pane on Findings, jump to Findings filtered by the
    /// row's algorithm/path on Algorithms and Files, inert on Mosca/Rules.
    Activate,
    /// Move the focused Mosca what-if slider one year down (`Left`, `Shift`
    /// moves by [`aggregate::SLIDER_STEP_FAST`]).
    WhatIfDecrease,
    /// Move the focused Mosca what-if slider one year up (`Right`).
    WhatIfIncrease,
    /// Reset both Mosca what-if sliders to `auto` (`0` on the dashboard).
    WhatIfReset,
    /// Open the scan history screen (`h` on the splash).
    ShowHistory,
    /// Open the folder picker (`Ctrl-O` on the splash).
    OpenFolderPicker,
    /// Open the export dialog (`e` on the dashboard).
    ExportReport,
    /// Edit the case-insensitive filter (`/` on the dashboard).
    FocusSearch,
    /// Copy the selected finding's `file:line` (`y` on the dashboard).
    CopyLocation,
    /// Open the command palette (`Ctrl-P`).
    CommandPalette,
}

/// The screen a row applies on; [`Scope::Global`] applies everywhere.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// Every screen.
    Global,
    /// The landing screen.
    Splash,
    /// The live scan screen.
    Scanning,
    /// The results dashboard.
    Dashboard,
    /// The scan error panel. Only the global bindings apply.
    Error,
}

impl Scope {
    /// The heading shown in the help overlay.
    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::Global => "Everywhere",
            Self::Splash => "Splash",
            Self::Scanning => "Scanning",
            Self::Dashboard => "Dashboard",
            Self::Error => "Error",
        }
    }
}

/// One physical key plus the modifiers it must be pressed with (Shift is
/// ignored when matching).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeySpec {
    /// The key code.
    pub code: KeyCode,
    /// The required modifiers.
    pub modifiers: KeyModifiers,
}

impl KeySpec {
    /// Bind a key code with exact modifiers.
    #[must_use]
    pub const fn new(code: KeyCode, modifiers: KeyModifiers) -> Self {
        Self { code, modifiers }
    }

    /// Bind a character key with no modifier.
    #[must_use]
    pub const fn char(value: char) -> Self {
        Self::new(KeyCode::Char(value), KeyModifiers::NONE)
    }

    /// Bind a character key held with Ctrl.
    #[must_use]
    pub const fn ctrl(value: char) -> Self {
        Self::new(KeyCode::Char(value), KeyModifiers::CONTROL)
    }

    /// Bind a named key (arrows, Esc, Enter, …) with no modifier.
    #[must_use]
    pub const fn named(code: KeyCode) -> Self {
        Self::new(code, KeyModifiers::NONE)
    }

    /// The human label shown in the help overlay (`Esc`, `Ctrl-C`, `Tab`, …).
    #[must_use]
    pub fn label(&self) -> String {
        let key = match self.code {
            KeyCode::Char(' ') => "Space".to_owned(),
            KeyCode::Char(value) => value.to_string(),
            KeyCode::Enter => "Enter".to_owned(),
            KeyCode::Esc => "Esc".to_owned(),
            KeyCode::Tab => "Tab".to_owned(),
            KeyCode::BackTab => "Shift-Tab".to_owned(),
            KeyCode::Left => "Left".to_owned(),
            KeyCode::Right => "Right".to_owned(),
            KeyCode::Up => "Up".to_owned(),
            KeyCode::Down => "Down".to_owned(),
            KeyCode::Home => "Home".to_owned(),
            KeyCode::End => "End".to_owned(),
            KeyCode::PageUp => "PgUp".to_owned(),
            KeyCode::PageDown => "PgDn".to_owned(),
            KeyCode::Backspace => "Backspace".to_owned(),
            KeyCode::Delete => "Delete".to_owned(),
            _ => "?".to_owned(),
        };
        if self.modifiers.contains(KeyModifiers::CONTROL) {
            format!("Ctrl-{}", key.to_ascii_uppercase())
        } else if self.modifiers.contains(KeyModifiers::ALT) {
            format!("Alt-{key}")
        } else {
            key
        }
    }
}

/// One row of the E-design table: key, label, action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyBinding {
    /// Where the row applies.
    pub scope: Scope,
    /// The physical binding.
    pub key: KeySpec,
    /// Short human description for the help overlay and docs.
    pub label: &'static str,
    /// What the press performs.
    pub action: Action,
}

/// The complete batch-E binding table, grouped by scope in playbook order.
pub const KEYMAP: &[KeyBinding] = &[
    // Global: quit, help, theme, palette.
    KeyBinding {
        scope: Scope::Global,
        key: KeySpec::char('q'),
        label: "Quit",
        action: Action::Quit,
    },
    KeyBinding {
        scope: Scope::Global,
        key: KeySpec::ctrl('c'),
        label: "Quit (interrupt)",
        action: Action::Quit,
    },
    KeyBinding {
        scope: Scope::Global,
        key: KeySpec::char('?'),
        label: "Toggle help",
        action: Action::ToggleHelp,
    },
    KeyBinding {
        scope: Scope::Global,
        key: KeySpec::char('t'),
        label: "Cycle theme",
        action: Action::CycleTheme,
    },
    KeyBinding {
        scope: Scope::Global,
        key: KeySpec::char('m'),
        label: "Toggle motion",
        action: Action::ToggleMotion,
    },
    KeyBinding {
        scope: Scope::Global,
        key: KeySpec::ctrl('p'),
        label: "Command palette",
        action: Action::CommandPalette,
    },
    // Splash (E-design Home).
    KeyBinding {
        scope: Scope::Splash,
        key: KeySpec::named(KeyCode::Enter),
        label: "Scan the target",
        action: Action::StartScan,
    },
    KeyBinding {
        scope: Scope::Splash,
        key: KeySpec::char('d'),
        label: "Scan the demo project",
        action: Action::StartDemo,
    },
    KeyBinding {
        scope: Scope::Splash,
        key: KeySpec::char('h'),
        label: "Recent scans",
        action: Action::ShowHistory,
    },
    KeyBinding {
        scope: Scope::Splash,
        key: KeySpec::ctrl('o'),
        label: "Browse folders",
        action: Action::OpenFolderPicker,
    },
    // Scanning (E-design Scan).
    KeyBinding {
        scope: Scope::Scanning,
        key: KeySpec::named(KeyCode::Esc),
        label: "Cancel the scan",
        action: Action::CancelScan,
    },
    KeyBinding {
        scope: Scope::Scanning,
        key: KeySpec::char('r'),
        label: "Retry the scan",
        action: Action::RetryScan,
    },
    KeyBinding {
        scope: Scope::Scanning,
        key: KeySpec::char('b'),
        label: "Back to the start",
        action: Action::NewScan,
    },
    // Dashboard (E-design Results and Findings): movement, filters, tabs.
    KeyBinding {
        scope: Scope::Dashboard,
        key: KeySpec::named(KeyCode::Esc),
        label: "Close the overlay",
        action: Action::CloseOverlay,
    },
    KeyBinding {
        scope: Scope::Dashboard,
        key: KeySpec::named(KeyCode::Enter),
        label: "Open row / detail pane",
        action: Action::Activate,
    },
    KeyBinding {
        scope: Scope::Dashboard,
        key: KeySpec::named(KeyCode::Left),
        label: "Slider: minus one year (Mosca)",
        action: Action::WhatIfDecrease,
    },
    KeyBinding {
        scope: Scope::Dashboard,
        key: KeySpec::named(KeyCode::Right),
        label: "Slider: plus one year (Mosca)",
        action: Action::WhatIfIncrease,
    },
    KeyBinding {
        scope: Scope::Dashboard,
        key: KeySpec::char('0'),
        label: "Reset the what-if sliders (Mosca)",
        action: Action::WhatIfReset,
    },
    KeyBinding {
        scope: Scope::Dashboard,
        key: KeySpec::char('1'),
        label: "Tab: Findings",
        action: Action::SelectTab(0),
    },
    KeyBinding {
        scope: Scope::Dashboard,
        key: KeySpec::char('2'),
        label: "Tab: Algorithms",
        action: Action::SelectTab(1),
    },
    KeyBinding {
        scope: Scope::Dashboard,
        key: KeySpec::char('3'),
        label: "Tab: Files",
        action: Action::SelectTab(2),
    },
    KeyBinding {
        scope: Scope::Dashboard,
        key: KeySpec::char('4'),
        label: "Tab: Mosca",
        action: Action::SelectTab(3),
    },
    KeyBinding {
        scope: Scope::Dashboard,
        key: KeySpec::char('5'),
        label: "Tab: Rules",
        action: Action::SelectTab(4),
    },
    KeyBinding {
        scope: Scope::Dashboard,
        key: KeySpec::char('j'),
        label: "Move down",
        action: Action::MoveDown,
    },
    KeyBinding {
        scope: Scope::Dashboard,
        key: KeySpec::named(KeyCode::Down),
        label: "Move down",
        action: Action::MoveDown,
    },
    KeyBinding {
        scope: Scope::Dashboard,
        key: KeySpec::char('k'),
        label: "Move up",
        action: Action::MoveUp,
    },
    KeyBinding {
        scope: Scope::Dashboard,
        key: KeySpec::named(KeyCode::Up),
        label: "Move up",
        action: Action::MoveUp,
    },
    KeyBinding {
        scope: Scope::Dashboard,
        key: KeySpec::char('g'),
        label: "First finding",
        action: Action::MoveTop,
    },
    KeyBinding {
        scope: Scope::Dashboard,
        key: KeySpec::named(KeyCode::Home),
        label: "First finding",
        action: Action::MoveTop,
    },
    KeyBinding {
        scope: Scope::Dashboard,
        // `G` arrives as Shift+g; matching ignores Shift (spec is `g` alone).
        key: KeySpec::char('G'),
        label: "Last finding",
        action: Action::MoveBottom,
    },
    KeyBinding {
        scope: Scope::Dashboard,
        key: KeySpec::named(KeyCode::End),
        label: "Last finding",
        action: Action::MoveBottom,
    },
    KeyBinding {
        scope: Scope::Dashboard,
        key: KeySpec::named(KeyCode::PageUp),
        label: "Page up",
        action: Action::PageUp,
    },
    KeyBinding {
        scope: Scope::Dashboard,
        key: KeySpec::named(KeyCode::PageDown),
        label: "Page down",
        action: Action::PageDown,
    },
    KeyBinding {
        scope: Scope::Dashboard,
        key: KeySpec::named(KeyCode::Tab),
        label: "Next enabled tab",
        action: Action::NextTab,
    },
    KeyBinding {
        scope: Scope::Dashboard,
        key: KeySpec::named(KeyCode::BackTab),
        label: "Previous enabled tab",
        action: Action::PrevTab,
    },
    KeyBinding {
        scope: Scope::Dashboard,
        key: KeySpec::char('f'),
        label: "Cycle the risk filter",
        action: Action::CycleRiskFilter,
    },
    KeyBinding {
        scope: Scope::Dashboard,
        key: KeySpec::char('s'),
        label: "Cycle the sort order",
        action: Action::CycleSort,
    },
    KeyBinding {
        scope: Scope::Dashboard,
        key: KeySpec::char('n'),
        label: "New scan",
        action: Action::NewScan,
    },
    KeyBinding {
        scope: Scope::Dashboard,
        key: KeySpec::char('r'),
        label: "Rescan (keep filters and tab)",
        action: Action::Rescan,
    },
    KeyBinding {
        scope: Scope::Dashboard,
        key: KeySpec::char('e'),
        label: "Export the results",
        action: Action::ExportReport,
    },
    KeyBinding {
        scope: Scope::Dashboard,
        key: KeySpec::char('/'),
        label: "Filter rows (case-insensitive)",
        action: Action::FocusSearch,
    },
    KeyBinding {
        scope: Scope::Dashboard,
        key: KeySpec::char('y'),
        label: "Copy file:line",
        action: Action::CopyLocation,
    },
];

/// The action for one key press on one screen, screen rows before global ones.
#[must_use]
pub fn action_for(screen: Screen, key: &KeyEvent) -> Option<Action> {
    let scope = match screen {
        Screen::Splash => Scope::Splash,
        Screen::Scanning => Scope::Scanning,
        Screen::Dashboard => Scope::Dashboard,
        Screen::Error => Scope::Error,
    };
    let modifiers = key.modifiers - KeyModifiers::SHIFT;
    let matches =
        |binding: &KeyBinding| binding.key.code == key.code && binding.key.modifiers == modifiers;
    KEYMAP
        .iter()
        .find(|binding| binding.scope == scope && matches(binding))
        .or_else(|| {
            KEYMAP
                .iter()
                .find(|binding| binding.scope == Scope::Global && matches(binding))
        })
        .map(|binding| binding.action)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(code: KeyCode, modifiers: KeyModifiers) -> KeyEvent {
        KeyEvent::new(code, modifiers)
    }

    #[test]
    fn quit_and_help_are_bound_on_every_screen() {
        for screen in [
            Screen::Splash,
            Screen::Scanning,
            Screen::Dashboard,
            Screen::Error,
        ] {
            assert_eq!(
                action_for(screen, &press(KeyCode::Char('q'), KeyModifiers::NONE)),
                Some(Action::Quit),
                "q must quit on {screen:?}"
            );
            assert_eq!(
                action_for(screen, &press(KeyCode::Char('c'), KeyModifiers::CONTROL)),
                Some(Action::Quit),
                "Ctrl-C must quit on {screen:?}"
            );
            assert_eq!(
                action_for(screen, &press(KeyCode::Char('?'), KeyModifiers::NONE)),
                Some(Action::ToggleHelp),
                "? must open help on {screen:?}"
            );
            assert_eq!(
                action_for(screen, &press(KeyCode::Char('t'), KeyModifiers::NONE)),
                Some(Action::CycleTheme),
                "t must cycle the theme on {screen:?}"
            );
            assert_eq!(
                action_for(screen, &press(KeyCode::Char('m'), KeyModifiers::NONE)),
                Some(Action::ToggleMotion),
                "m must toggle motion on {screen:?}"
            );
        }
    }

    #[test]
    fn screen_scoped_rows_are_screen_dependent() {
        // `h` is history on the splash and unbound on the dashboard (the old
        // risk chips are gone); `j` moves findings only on the dashboard.
        assert_eq!(
            action_for(
                Screen::Splash,
                &press(KeyCode::Char('h'), KeyModifiers::NONE)
            ),
            Some(Action::ShowHistory)
        );
        assert_eq!(
            action_for(
                Screen::Dashboard,
                &press(KeyCode::Char('h'), KeyModifiers::NONE)
            ),
            None
        );
        assert_eq!(
            action_for(
                Screen::Dashboard,
                &press(KeyCode::Char('j'), KeyModifiers::NONE)
            ),
            Some(Action::MoveDown)
        );
        assert_eq!(
            action_for(
                Screen::Scanning,
                &press(KeyCode::Char('j'), KeyModifiers::NONE)
            ),
            None
        );
    }

    #[test]
    fn escape_is_screen_dependent() {
        assert_eq!(
            action_for(Screen::Scanning, &press(KeyCode::Esc, KeyModifiers::NONE)),
            Some(Action::CancelScan)
        );
        assert_eq!(
            action_for(Screen::Dashboard, &press(KeyCode::Esc, KeyModifiers::NONE)),
            Some(Action::CloseOverlay)
        );
        assert_eq!(
            action_for(Screen::Splash, &press(KeyCode::Esc, KeyModifiers::NONE)),
            None,
            "Esc on the splash does nothing"
        );
    }

    #[test]
    fn shift_never_breaks_a_binding() {
        // Terminals disagree about reporting Shift for `?`; it must match anyway.
        assert_eq!(
            action_for(
                Screen::Dashboard,
                &press(KeyCode::Char('?'), KeyModifiers::SHIFT)
            ),
            Some(Action::ToggleHelp)
        );
        // Shift+q is still `q`; the capital itself is unbound.
        assert_eq!(
            action_for(
                Screen::Dashboard,
                &press(KeyCode::Char('Q'), KeyModifiers::SHIFT)
            ),
            None
        );
    }

    #[test]
    fn dashboard_tabs_are_five_keys() {
        for (digit, index) in [('1', 0u8), ('2', 1), ('3', 2), ('4', 3), ('5', 4)] {
            assert_eq!(
                action_for(
                    Screen::Dashboard,
                    &press(KeyCode::Char(digit), KeyModifiers::NONE)
                ),
                Some(Action::SelectTab(index)),
                "'{digit}' must select tab {index}"
            );
        }
    }

    #[test]
    fn dashboard_movement_and_filter_keys_are_bound() {
        let cases = [
            (KeyCode::Char('j'), Action::MoveDown),
            (KeyCode::Down, Action::MoveDown),
            (KeyCode::Char('k'), Action::MoveUp),
            (KeyCode::Up, Action::MoveUp),
            (KeyCode::Char('g'), Action::MoveTop),
            (KeyCode::Home, Action::MoveTop),
            (KeyCode::Char('G'), Action::MoveBottom),
            (KeyCode::End, Action::MoveBottom),
            (KeyCode::PageUp, Action::PageUp),
            (KeyCode::PageDown, Action::PageDown),
            (KeyCode::Tab, Action::NextTab),
            (KeyCode::BackTab, Action::PrevTab),
            (KeyCode::Char('f'), Action::CycleRiskFilter),
            (KeyCode::Char('s'), Action::CycleSort),
            (KeyCode::Enter, Action::Activate),
            (KeyCode::Left, Action::WhatIfDecrease),
            (KeyCode::Right, Action::WhatIfIncrease),
            (KeyCode::Char('0'), Action::WhatIfReset),
            (KeyCode::Char('r'), Action::Rescan),
            (KeyCode::Char('e'), Action::ExportReport),
            (KeyCode::Char('/'), Action::FocusSearch),
        ];
        for (code, action) in cases {
            assert_eq!(
                action_for(Screen::Dashboard, &press(code, KeyModifiers::NONE)),
                Some(action),
                "{code:?} must perform {action:?}"
            );
        }
        // Shift on `G` (and on Tab for Shift-Tab) is tolerated by matching.
        assert_eq!(
            action_for(
                Screen::Dashboard,
                &press(KeyCode::Char('g'), KeyModifiers::SHIFT)
            ),
            Some(Action::MoveTop),
            "Shift is ignored, so plain g still moves to the top"
        );
    }

    #[test]
    fn unbound_keys_are_ignored() {
        for screen in [
            Screen::Splash,
            Screen::Scanning,
            Screen::Dashboard,
            Screen::Error,
        ] {
            for code in [
                KeyCode::Char('z'),
                KeyCode::Char('x'),
                KeyCode::Char('o'),
                KeyCode::F(1),
                KeyCode::Null,
            ] {
                assert_eq!(
                    action_for(screen, &press(code, KeyModifiers::NONE)),
                    None,
                    "{code:?} must be unbound on {screen:?}"
                );
            }
        }
        // The retired chip keys are unbound everywhere after the E-design
        // dashboard replaced them with the `f` cycle.
        for screen in [
            Screen::Splash,
            Screen::Scanning,
            Screen::Dashboard,
            Screen::Error,
        ] {
            for code in ['c', 'h', 'l', 'o'] {
                if screen == Screen::Splash && code == 'h' {
                    continue; // history keeps `h` on the splash
                }
                assert_eq!(
                    action_for(screen, &press(KeyCode::Char(code), KeyModifiers::NONE)),
                    None,
                    "'{code}' must be unbound on {screen:?}"
                );
            }
        }
    }

    #[test]
    fn every_row_has_a_label() {
        for binding in KEYMAP {
            assert!(!binding.label.is_empty(), "{binding:?} has no label");
        }
    }

    #[test]
    fn no_scope_binds_the_same_key_twice() {
        for (index, left) in KEYMAP.iter().enumerate() {
            for right in &KEYMAP[index + 1..] {
                assert!(
                    left.scope != right.scope
                        || left.key.code != right.key.code
                        || left.key.modifiers != right.key.modifiers,
                    "duplicate binding for {:?} on {:?}",
                    left.key,
                    left.scope
                );
            }
        }
    }
}
