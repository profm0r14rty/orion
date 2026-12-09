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
use crate::tui::{
    event::EventHandler,
    state::{AppState, Screen},
};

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
    use crate::tui::splash::Splash;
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

    // Only Auto needs the terminal query; an explicit theme never pays for it.
    let detected_scheme = if args.theme == crate::cli::Theme::Auto {
        crate::ui::theme::detect_scheme()
    } else {
        None
    };
    let mut splash = Splash::new(!args.no_motion);
    let ascii = crate::ui::env::UiEnv::from_process().ascii;

    let events = EventHandler::start(crate::tui::event::TICK_INTERVAL);
    let status = event_loop(
        &events,
        &mut state,
        args,
        &mut splash,
        detected_scheme,
        ascii,
    );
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

/// Resolve the state's theme against the terminal's colour capabilities.
#[cfg(feature = "tui")]
fn resolved_theme(
    theme: crate::tui::state::Theme,
    scheme: Option<crate::ui::theme::Scheme>,
    ascii: bool,
) -> crate::ui::theme::Theme {
    use crate::ui::theme::{Theme as UiTheme, ThemeId};

    let id = match theme {
        crate::tui::state::Theme::Auto => ThemeId::Auto,
        crate::tui::state::Theme::Dark => ThemeId::Dark,
        crate::tui::state::Theme::Light => ThemeId::Light,
    };
    let depth = crate::ui::console::colour_depth();
    UiTheme::resolve(id, scheme, depth, ascii, false)
}

/// Draw the current screen. The splash is drawn separately by its own widget.
#[cfg(feature = "tui")]
fn draw_screen(frame: &mut ratatui::Frame, state: &AppState, theme: &crate::ui::theme::Theme) {
    use crate::tui::screens::{error as error_screen, scanning};

    match state.screen {
        Screen::Scanning if state.scanning_visible() => {
            let view = scanning::ScanningView {
                done: state.scan_done,
                total: state.scan_total,
                elapsed: state.scan_elapsed(),
                motion: state.motion,
                tick: state.scan_ticks,
            };
            scanning::draw(frame, &view, theme);
        }
        // The 150 ms floor keeps a fast scan from flashing progress; until it
        // is crossed the alternate screen stays clear.
        Screen::Scanning => {
            let area = frame.area();
            frame.render_widget(ratatui::widgets::Clear, area);
        }
        Screen::Dashboard => draw_dashboard(frame, state, theme),
        Screen::Error => error_screen::draw(
            frame,
            state.error.as_deref().unwrap_or("scan failed"),
            theme,
        ),
        Screen::Splash => {}
    }
}

/// The E7 dashboard placeholder: exactly one line with the finding count.
#[cfg(feature = "tui")]
fn draw_dashboard(frame: &mut ratatui::Frame, state: &AppState, theme: &crate::ui::theme::Theme) {
    use ratatui::layout::{Alignment, Constraint, Layout};
    use ratatui::widgets::{Block, Paragraph};

    let area = frame.area();
    frame.render_widget(Block::new().style(theme.panel()), area);
    let [_, centre, _] = Layout::vertical([
        Constraint::Fill(1),
        Constraint::Length(1),
        Constraint::Fill(1),
    ])
    .areas(area);
    let text = Paragraph::new(format!("{} findings", state.finding_count()))
        .style(theme.text())
        .alignment(Alignment::Center);
    frame.render_widget(text, centre);
}

/// Pump frames until a command, signal or failure ends the session.
#[cfg(feature = "tui")]
fn event_loop(
    events: &EventHandler,
    state: &mut AppState,
    args: &TuiArgs,
    splash: &mut crate::tui::splash::Splash,
    scheme: Option<crate::ui::theme::Scheme>,
    ascii: bool,
) -> ExitStatus {
    use std::io::stdout;
    use std::sync::mpsc::RecvTimeoutError;
    use std::time::Instant;

    use ratatui::Terminal;
    use ratatui::backend::CrosstermBackend;

    use crate::tui::event::TICK_INTERVAL;
    use crate::tui::runner::{RunnerHandle, ScanOptions, start_scan};
    use crate::tui::state::{Command, Screen, finish_splash};
    use crate::tui::terminal::shutdown_requested;

    let backend = CrosstermBackend::new(stdout());
    let mut terminal = match Terminal::new(backend) {
        Ok(terminal) => terminal,
        Err(error) => {
            ui::report_error(&format!("could not initialise the renderer: {error}"));
            return ExitStatus::Runtime;
        }
    };

    // The dashboard loop owns the clock, not the effects: every frame gets the
    // elapsed wall time as an explicit `dt`. Capped so a suspended terminal
    // does not jump over the whole splash timeline.
    let mut last_frame = Instant::now();
    const MAX_STEP: std::time::Duration = std::time::Duration::from_millis(100);

    let mut runner: Option<RunnerHandle> = None;

    loop {
        // An external SIGINT/SIGTERM (or the process-wide Ctrl-C flag) stops
        // the loop; the guard restores the screen on the way out.
        if shutdown_requested() {
            state.interrupted = true;
            if let Some(handle) = runner.take() {
                handle.cancel();
                handle.join();
            }
            return ExitStatus::Interrupted;
        }

        // Entering the scanning screen always starts its worker. A completed
        // or failed scan has left the screen by the time it reports, so this
        // never restarts itself.
        if state.screen == Screen::Scanning
            && runner.is_none()
            && state.outcome.is_none()
            && state.error.is_none()
        {
            runner = Some(start_scan(
                ScanOptions {
                    target: state.target.clone(),
                    demo: state.demo,
                },
                events.sender(),
            ));
        }

        let now = Instant::now();
        let dt = now.duration_since(last_frame).min(MAX_STEP);
        last_frame = now;
        let theme = resolved_theme(state.theme, scheme, ascii);

        if state.screen == Screen::Splash {
            if let Err(error) = terminal.draw(|frame| {
                let area = frame.area();
                splash.frame(frame.buffer_mut(), area, &theme, dt);
            }) {
                ui::report_error(&format!("could not draw the splash: {error}"));
                return ExitStatus::Runtime;
            }
            if splash.is_finished() {
                finish_splash(state);
                splash.dismiss();
            }
        } else {
            splash.dismiss();
            if let Err(error) = terminal.draw(|frame| draw_screen(frame, state, &theme)) {
                ui::report_error(&format!("could not draw the screen: {error}"));
                return ExitStatus::Runtime;
            }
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
                            if let Some(handle) = runner.take() {
                                if !handle.is_finished() {
                                    handle.cancel();
                                }
                                drop(handle);
                            }
                            return if state.interrupted {
                                ExitStatus::Interrupted
                            } else {
                                ExitStatus::Ok
                            };
                        }
                        Command::CancelScan => {
                            if let Some(handle) = runner.as_ref() {
                                handle.cancel();
                            }
                        }
                        Command::StartScan => {
                            // A retry while the current worker is still running
                            // must not set the one-way Ctrl-C flag; the running
                            // scan keeps ownership until it reports.
                            if runner.as_ref().is_none_or(RunnerHandle::is_finished) {
                                if let Some(handle) = runner.take() {
                                    drop(handle);
                                }
                                runner = Some(start_scan(
                                    ScanOptions {
                                        target: state.target.clone(),
                                        demo: state.demo,
                                    },
                                    events.sender(),
                                ));
                            }
                        }
                    }
                }

                // A terminal report has already set the worker's finished flag;
                // joining here keeps the handle from suppressing a later scan.
                if matches!(state.screen, Screen::Dashboard | Screen::Error)
                    && let Some(handle) = runner.take()
                {
                    drop(handle);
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

    use crate::tui::state::{AppState, Theme};
    use crate::ui::console::ColourDepth;
    use crate::ui::theme::{Theme as UiTheme, ThemeId};

    use super::draw_dashboard;

    /// The E7 placeholder: one centred line with the finding count.
    #[test]
    fn draw_dashboard_paints_one_centred_line() {
        let state = AppState::new("repo".to_owned(), false, Theme::Dark, false, 21, 3);
        let theme = UiTheme::resolve(ThemeId::Dark, None, ColourDepth::TrueColor, false, false);
        let mut terminal = Terminal::new(TestBackend::new(21, 3)).expect("test terminal");
        terminal
            .draw(|frame| draw_dashboard(frame, &state, &theme))
            .expect("draw to the test backend");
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
        assert_eq!(rows[1], "0 findings", "the line must sit centred: {rows:?}");
        assert!(
            rows[0].is_empty() && rows[2].is_empty(),
            "the placeholder must draw nothing else: {rows:?}"
        );
    }
}
