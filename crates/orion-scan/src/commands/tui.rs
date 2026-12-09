//! `orion tui`: the interactive dashboard entry point.
//!
//! This module is the thin shell between the clap surface and the pure state
//! machine in [`crate::tui::state`]. It gates on an interactive terminal,
//! installs the lifecycle pieces (signal handlers, composed panic hook,
//! [`crate::tui::terminal::TerminalGuard`]), runs the event loop and maps the
//! outcome to the process exit-code contract. The screen itself is the
//! deliberate placeholder of the foundation phase: one centred line.
//!
//! While the loop owns the screen it writes there directly through the
//! terminal backend; every diagnostic still goes through [`crate::ui`].

use std::io::IsTerminal;

use crate::cli::TuiArgs;
use crate::exit::ExitStatus;
use crate::ui;

#[cfg(feature = "tui")]
use crate::tui::{event::EventHandler, state::AppState};

/// Run `orion tui` and return its exit status.
pub fn run(args: &TuiArgs) -> ExitStatus {
    // The whole command is a screen; without two TTYs there is nothing to
    // draw and nothing to read. Same message, same exit code, with or
    // without the `tui` feature compiled in.
    if !std::io::stdin().is_terminal() || !std::io::stdout().is_terminal() {
        ui::report_error("orion tui needs an interactive terminal");
        return ExitStatus::Usage;
    }

    #[cfg(feature = "tui")]
    {
        run_tui(args)
    }
    #[cfg(not(feature = "tui"))]
    {
        let _ = args;
        ui::report_error("orion was built without the tui feature");
        ExitStatus::Runtime
    }
}

/// The feature-gated session: take the terminal, run the loop, restore it.
#[cfg(feature = "tui")]
fn run_tui(args: &TuiArgs) -> ExitStatus {
    use crate::tui::terminal::{TerminalGuard, install_panic_hook, install_signal_handlers};

    if let Err(error) = install_signal_handlers() {
        ui::report_error(&format!("could not install the signal handlers: {error}"));
        return ExitStatus::Runtime;
    }
    // Composes with the crash hook `main` installed: the screen is restored
    // first, then the crash log message reaches the normal terminal.
    install_panic_hook();

    // The guard owns the modes for the whole session; every later return
    // path restores the terminal through its `Drop`.
    let guard = match TerminalGuard::enter() {
        Ok(guard) => guard,
        Err(error) => {
            ui::report_error(&format!("could not take over the terminal: {error}"));
            return ExitStatus::Runtime;
        }
    };

    // `crossterm::terminal::size` reports (columns, rows); any failure falls
    // back to a legacy 80x24, which resize events correct immediately.
    let (width, height) = crossterm::terminal::size().unwrap_or((80, 24));
    let mut state = AppState::new(
        args.path.clone(),
        args.demo,
        theme_of(args.theme),
        !args.no_motion,
        width,
        height,
    );

    let events = EventHandler::start(crate::tui::event::TICK_INTERVAL);
    let status = event_loop(&events, &mut state, args);
    // Dropping the pump joins its thread before the guard returns the screen.
    drop(events);
    drop(guard);
    status
}

/// Map the parsed CLI theme onto the state machine's theme.
#[cfg(feature = "tui")]
fn theme_of(theme: crate::cli::Theme) -> crate::tui::state::Theme {
    match theme {
        crate::cli::Theme::Auto => crate::tui::state::Theme::Auto,
        crate::cli::Theme::Dark => crate::tui::state::Theme::Dark,
        crate::cli::Theme::Light => crate::tui::state::Theme::Light,
    }
}

/// Draw one frame: the foundation renders exactly one centred line.
#[cfg(feature = "tui")]
fn draw(frame: &mut ratatui::Frame) {
    use ratatui::layout::{Alignment, Constraint, Layout};
    use ratatui::widgets::Paragraph;

    // Fill above and below so the single line sits dead centre; the
    // paragraph's own alignment centres it horizontally.
    let [_, centre, _] = Layout::vertical([
        Constraint::Fill(1),
        Constraint::Length(1),
        Constraint::Fill(1),
    ])
    .areas(frame.area());
    let text = Paragraph::new("Orion TUI").alignment(Alignment::Center);
    frame.render_widget(text, centre);
}

/// Pump frames until a command, signal or failure ends the session.
#[cfg(feature = "tui")]
fn event_loop(events: &EventHandler, state: &mut AppState, args: &TuiArgs) -> ExitStatus {
    use std::io::stdout;
    use std::sync::mpsc::RecvTimeoutError;

    use ratatui::Terminal;
    use ratatui::backend::CrosstermBackend;

    use crate::tui::event::TICK_INTERVAL;
    use crate::tui::state::Command;
    use crate::tui::terminal::shutdown_requested;

    let backend = CrosstermBackend::new(stdout());
    let mut terminal = match Terminal::new(backend) {
        Ok(terminal) => terminal,
        Err(error) => {
            ui::report_error(&format!("could not initialise the renderer: {error}"));
            return ExitStatus::Runtime;
        }
    };

    loop {
        // An external SIGINT/SIGTERM (or the process-wide Ctrl-C flag) stops
        // the loop; the guard restores the screen on the way out.
        if shutdown_requested() {
            state.interrupted = true;
            return ExitStatus::Interrupted;
        }
        if let Err(error) = terminal.draw(draw) {
            ui::report_error(&format!("could not draw the dashboard: {error}"));
            return ExitStatus::Runtime;
        }
        #[cfg(debug_assertions)]
        if args.debug_panic {
            // The only deliberate panic outside tests, required by the TUI
            // lifecycle design: it must prove the composed hook restores the
            // terminal before `crate::panic` reports the crash and exits 3.
            panic!("orion tui --debug-panic: deliberately panicking after the first frame");
        }
        match events.recv_timeout(TICK_INTERVAL) {
            Ok(event) => {
                for command in crate::tui::state::update(state, event) {
                    match command {
                        Command::Quit => {
                            return if state.interrupted {
                                ExitStatus::Interrupted
                            } else {
                                ExitStatus::Ok
                            };
                        }
                        // The scan worker phase spawns and cancels threads for
                        // these; the state machine has already moved screens, so
                        // the foundation loop accepts them as no-ops.
                        Command::StartScan | Command::CancelScan => {}
                    }
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                ui::report_error("the dashboard event pump stopped unexpectedly");
                return ExitStatus::Runtime;
            }
        }
    }
}

#[cfg(all(test, feature = "tui"))]
mod tests {
    use crate::cli::Theme as CliTheme;
    use crate::tui::state::Theme;

    use super::theme_of;

    #[test]
    fn cli_theme_maps_onto_state_theme() {
        assert_eq!(theme_of(CliTheme::Auto), Theme::Auto);
        assert_eq!(theme_of(CliTheme::Dark), Theme::Dark);
        assert_eq!(theme_of(CliTheme::Light), Theme::Light);
    }
}

#[cfg(all(test, feature = "tui"))]
mod draw_tests {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    use super::draw;

    /// The foundation screen: one centred line, nothing else.
    #[test]
    fn draw_paints_one_centred_line() {
        let mut terminal = Terminal::new(TestBackend::new(21, 3)).expect("test terminal");
        terminal.draw(draw).expect("draw to the test backend");
        let rows: Vec<String> = terminal
            .backend()
            .buffer()
            .content()
            .chunks(21)
            .map(|row| {
                row.iter()
                    .map(|cell| cell.symbol())
                    .collect::<String>()
                    .trim()
                    .to_owned()
            })
            .collect();
        assert_eq!(rows[1], "Orion TUI", "the line must sit centred: {rows:?}");
        assert!(
            rows[0].is_empty() && rows[2].is_empty(),
            "the placeholder must draw nothing else: {rows:?}"
        );
        // Centring is exact, not incidental: the 21-column row leaves 6 cells
        // of padding on each side of the 9-column line.
        let line: String = terminal
            .backend()
            .buffer()
            .content()
            .chunks(21)
            .nth(1)
            .expect("row 1 exists")
            .iter()
            .map(|cell| cell.symbol())
            .collect();
        assert_eq!(
            line, "      Orion TUI      ",
            "unexpected padding: {line:?}"
        );
    }
}
