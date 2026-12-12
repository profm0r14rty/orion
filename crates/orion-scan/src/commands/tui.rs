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
        // The console cannot interpret ANSI: a usage problem the user fixes by
        // switching terminals, not an internal runtime failure.
        Err(error) if error.kind() == std::io::ErrorKind::Unsupported => {
            ui::report_error(&error.to_string());
            return ExitStatus::Usage;
        }
        Err(error) => {
            ui::report_error(&format!("could not take over the terminal: {error}"));
            return ExitStatus::Runtime;
        }
    };

    // `crossterm::terminal::size` reports (columns, rows); any failure falls
    // back to a legacy 80x24, which resize events correct immediately.
    let (width, height) = crossterm::terminal::size().unwrap_or((80, 24));
    let env = crate::ui::env::UiEnv::from_process();
    // `--no-motion`, ORION_ANIM=0 and ORION_REDUCED_MOTION=1 all turn the
    // animation (and the splash) off.
    let motion = !args.no_motion && env.anim && !env.reduced_motion;
    let mut state = AppState::new(
        args.path.clone(),
        args.demo,
        theme_of(args.theme),
        motion,
        width,
        height,
    );

    // Only Auto needs the terminal query; an explicit theme never pays for it.
    let detected_scheme = if args.theme == crate::cli::Theme::Auto {
        crate::ui::theme::detect_scheme()
    } else {
        None
    };
    let mut splash = Splash::new(motion);
    let ascii = env.ascii;
    let hints = !env.no_hints;

    let events = EventHandler::start(crate::tui::event::TICK_INTERVAL);
    let status = event_loop(
        &events,
        &mut state,
        args,
        &mut splash,
        detected_scheme,
        ascii,
        hints,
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

/// Draw the current screen. The splash is drawn separately by its own widget;
/// the dashboard keeps its animation clock in `dashboard`, reset on splash.
#[cfg(feature = "tui")]
fn draw_screen(
    frame: &mut ratatui::Frame,
    state: &AppState,
    theme: &crate::ui::theme::Theme,
    dt: std::time::Duration,
    dashboard: &mut Option<crate::tui::screens::dashboard::Dashboard>,
    hints: bool,
    version: &str,
) {
    use crate::tui::screens::{dashboard, error as error_screen, overlay, scanning};

    match state.screen {
        Screen::Splash => {
            // The next scan gets a fresh animation clock.
            *dashboard = None;
        }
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
        Screen::Dashboard => {
            let handle = dashboard.get_or_insert_with(|| dashboard::Dashboard::new(state.motion));
            handle.set_motion(state.motion);
            let outcome = state.outcome.as_deref();
            let adjusted = state.whatif_findings.as_deref();
            let findings = state.findings_slice();
            let data = dashboard::DashboardData {
                header: dashboard::widgets::header::HeaderInfo {
                    target: outcome.map_or(state.target.as_str(), |outcome| outcome.label.as_str()),
                    files: outcome.map_or(0, |outcome| outcome.report.files_scanned),
                    duration: outcome.map_or(std::time::Duration::ZERO, |outcome| outcome.duration),
                    theme_tag: theme.id.label(),
                    // The counts ride in the header's right-hand block;
                    // they follow the what-if slice while it is active.
                    findings: findings.len(),
                    quantum_vulnerable: findings
                        .iter()
                        .filter(|scored| scored.finding.quantum_vulnerable)
                        .count(),
                },
                // While a what-if override is active the dashboard shows the
                // rescored slice; the originals stay as the comparison base.
                findings,
                view: &state.view,
                root: outcome.map_or(std::path::Path::new("."), |outcome| outcome.root.as_path()),
                selected: state.selected.as_deref(),
                detail_open: state.detail_open,
                tab: state.tab,
                rules: outcome.map(|outcome| outcome.rules.as_ref()),
                whatif: dashboard::WhatIfData {
                    sliders: state.whatif,
                    baseline: if adjusted.is_some() {
                        outcome.map(|outcome| outcome.report.findings.as_slice())
                    } else {
                        None
                    },
                },
                summary_selected: state.tab_rows.get(state.tab).copied().unwrap_or(0),
            };
            handle.frame(frame, &data, theme, dt);
        }
        Screen::Error => error_screen::draw(
            frame,
            state.error.as_deref().unwrap_or("scan failed"),
            theme,
        ),
    }

    let area = frame.area();
    if state.screen == Screen::Dashboard {
        if let Some(edit) = &state.filter_edit {
            overlay::draw_filter(frame, area, theme, edit);
        } else {
            overlay::draw_applied_filter(frame, area, theme, &state.view.text);
        }
    }

    if let Some(toast) = &state.toast {
        let reserve = state.screen == Screen::Dashboard
            && (state.filter_edit.is_some() || !state.view.text.is_empty());
        overlay::draw_toast(frame, area, theme, toast, state.motion, reserve);
    }

    match state.overlay {
        Some(crate::tui::state::Overlay::Help) => {
            overlay::draw_help(frame, area, theme, hints, version);
        }
        Some(crate::tui::state::Overlay::Export { selected }) => {
            overlay::draw_export(frame, area, theme, selected);
        }
        Some(crate::tui::state::Overlay::ExportConfirm) => {
            if let Some(pending) = &state.pending_export {
                overlay::draw_export_confirm(frame, area, theme, &pending.path, pending.format);
            }
        }
        None => {}
    }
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
    hints: bool,
) -> ExitStatus {
    use std::io::stdout;
    use std::sync::mpsc::RecvTimeoutError;
    use std::time::Instant;

    use ratatui::Terminal;
    use ratatui::backend::CrosstermBackend;

    use crate::tui::event::AppEvent;
    use crate::tui::runner::{RunnerHandle, ScanOptions, start_scan};
    use crate::tui::state::{Command, Screen, finish_splash};
    use crate::tui::terminal::shutdown_requested;

    /// Theme cross-fade window when motion is on.
    const THEME_FADE: std::time::Duration = std::time::Duration::from_millis(150);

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
    let mut dashboard: Option<crate::tui::screens::dashboard::Dashboard> = None;
    let mut last_theme = resolved_theme(state.theme, scheme, ascii);
    let mut theme_fade: Option<(crate::ui::theme::Theme, std::time::Duration)> = None;
    // The first frame is always painted; afterwards only input, worker events
    // and animation ticks make the screen dirty.
    let mut dirty = true;

    // `args` is only read by the debug-build panic hook below.
    #[cfg(not(debug_assertions))]
    let _ = args;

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

        if dirty {
            let now = Instant::now();
            let dt = now.duration_since(last_frame).min(MAX_STEP);
            last_frame = now;

            // A theme change starts a short cross-fade when motion is on; with
            // motion off the new palette is used immediately.
            let target = resolved_theme(state.theme, scheme, ascii);
            if target.id != last_theme.id {
                theme_fade = if state.motion {
                    Some((last_theme, std::time::Duration::ZERO))
                } else {
                    None
                };
                last_theme = target;
            }
            if !state.motion {
                theme_fade = None;
            }
            let theme = match &mut theme_fade {
                Some((from, elapsed)) => {
                    *elapsed = elapsed.saturating_add(dt);
                    let progress = if THEME_FADE.is_zero() {
                        1.0
                    } else {
                        f64::from(u32::try_from(elapsed.as_millis()).unwrap_or(u32::MAX))
                            / f64::from(u32::try_from(THEME_FADE.as_millis()).unwrap_or(1))
                    };
                    if progress >= 1.0 {
                        theme_fade = None;
                        target
                    } else {
                        from.cross_fade(target, progress)
                    }
                }
                None => target,
            };

            if state.screen == Screen::Splash {
                if let Err(error) = terminal.draw(|frame| {
                    let area = frame.area();
                    splash.frame(
                        frame.buffer_mut(),
                        area,
                        &theme,
                        env!("CARGO_PKG_VERSION"),
                        dt,
                    );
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
                if let Err(error) = terminal.draw(|frame| {
                    draw_screen(
                        frame,
                        state,
                        &theme,
                        dt,
                        &mut dashboard,
                        hints,
                        env!("CARGO_PKG_VERSION"),
                    );
                }) {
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
        }

        // Only an effect needs frames; an idle dashboard waits for input and
        // redraws nothing when the timeout expires.
        let active = effects_active(state, splash, dashboard.as_ref(), theme_fade.is_some());
        events.set_active(active);
        match events.recv_timeout(crate::tui::event::poll_timeout(active)) {
            Ok(event) => {
                let tick = matches!(event, AppEvent::Tick);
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
                        Command::CheckExport { path } => {
                            let event = if path.exists() {
                                AppEvent::ExportExists(path)
                            } else {
                                AppEvent::ExportAllowed(path)
                            };
                            let _ = events.sender().send(event);
                        }
                        Command::WriteExport { path, payload } => {
                            let result = std::env::current_dir()
                                .map_err(|error| {
                                    format!("could not resolve the current directory: {error}")
                                })
                                .and_then(|root| write_export(&root, &path, &payload));
                            let event = match result {
                                Ok(bytes) => AppEvent::ExportWritten { path, bytes },
                                Err(message) => AppEvent::ExportFailed(message),
                            };
                            let _ = events.sender().send(event);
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

                // Ticks only advance effects; input always repaints.
                dirty = !tick || active;
            }
            Err(RecvTimeoutError::Timeout) => dirty = false,
            Err(RecvTimeoutError::Disconnected) => {
                ui::report_error("the dashboard event pump stopped unexpectedly");
                return ExitStatus::Runtime;
            }
        }
    }
}

/// Whether the current screen has an animation, fade or aged toast that needs
/// the 33 ms frame clock. A settled dashboard is idle.
#[cfg(feature = "tui")]
fn effects_active(
    state: &AppState,
    splash: &crate::tui::splash::Splash,
    dashboard: Option<&crate::tui::screens::dashboard::Dashboard>,
    theme_fading: bool,
) -> bool {
    match state.screen {
        Screen::Splash => splash.is_animating(),
        // Progress counters move on every tick until the worker reports.
        Screen::Scanning => true,
        Screen::Dashboard => {
            state.toast.is_some()
                || theme_fading
                || (state.motion
                    && dashboard
                        .is_some_and(crate::tui::screens::dashboard::Dashboard::is_animating))
        }
        Screen::Error => false,
    }
}

/// Write an export payload inside `root` and return the byte count.
///
/// `relative` must be exactly one normal file name: no parent directory, no
/// absolute path, no `.`/`..`. A symlink at the destination is refused so a
/// planted link cannot redirect the write outside the current directory.
#[cfg(feature = "tui")]
pub(crate) fn write_export(
    root: &std::path::Path,
    relative: &std::path::Path,
    payload: &str,
) -> Result<u64, String> {
    let mut components = relative.components();
    let Some(std::path::Component::Normal(name)) = components.next() else {
        return Err("refusing to write outside the current directory".to_owned());
    };
    if components.next().is_some() || relative.is_absolute() {
        return Err("refusing to write outside the current directory".to_owned());
    }
    let path = root.join(name);
    if path
        .symlink_metadata()
        .is_ok_and(|metadata| metadata.file_type().is_symlink())
    {
        return Err(format!(
            "refusing to write through the symlink {}",
            path.display()
        ));
    }
    std::fs::write(&path, payload)
        .map_err(|error| format!("could not write {}: {error}", path.display()))?;
    Ok(u64::try_from(payload.len()).unwrap_or(u64::MAX))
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
    use crossterm::event::{KeyEvent, KeyModifiers};
    use orion_scan_core::model::{ScanReport, ScoredFinding};
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    use crate::tui::event::AppEvent;
    use crate::tui::runner::outcome_for_test;
    use crate::tui::state::{AppState, Screen, Theme, update};
    use crate::ui::console::ColourDepth;
    use crate::ui::theme::{Theme as UiTheme, ThemeId};

    use super::draw_screen;

    /// Fixed version so any frame that renders the help overlay never depends
    /// on the crate version.
    const TEST_VERSION: &str = "0.0.0-test";

    fn theme(id: ThemeId) -> UiTheme {
        UiTheme::resolve(id, None, ColourDepth::TrueColor, false, false)
    }

    fn line(buffer: &ratatui::buffer::Buffer, y: u16, width: u16) -> String {
        (0..width)
            .map(|x| buffer[(x, y)].symbol())
            .collect::<String>()
    }

    fn dashboard_with(findings: Vec<ScoredFinding>) -> AppState {
        let mut state = AppState::new("repo".to_owned(), false, Theme::Dark, false, 120, 36);
        let mut report = ScanReport::new("test", "repo");
        report.files_scanned = 7;
        report.findings = findings;
        let _ = update(
            &mut state,
            AppEvent::ScanDone(Box::new(outcome_for_test(report))),
        );
        assert_eq!(state.screen, Screen::Dashboard);
        state
    }

    #[test]
    fn draw_dashboard_paints_the_real_main_screen() {
        let state = dashboard_with(crate::tui::screens::dashboard::test_support::sample_findings());
        let mut terminal = Terminal::new(TestBackend::new(120, 36)).expect("test terminal");
        let mut dashboard = None;
        terminal
            .draw(|frame| {
                draw_screen(
                    frame,
                    &state,
                    &theme(ThemeId::Dark),
                    std::time::Duration::ZERO,
                    &mut dashboard,
                    true,
                    TEST_VERSION,
                );
            })
            .expect("draw the dashboard");
        let buffer = terminal.backend().buffer();
        let header = line(buffer, 0, 120);
        assert!(header.contains("{o}rion."), "wordmark missing: {header:?}");
        assert!(header.contains("? help"), "help hint missing: {header:?}");
        let tabs = line(buffer, 1, 120);
        assert!(tabs.contains("Findings"), "tabs missing: {tabs:?}");
        assert!(tabs.contains("Rules"), "tabs missing: {tabs:?}");
        assert!(
            !tabs.contains("soon"),
            "stale disabled-tab marker: {tabs:?}"
        );
        let table_header = line(buffer, 3, 120);
        assert!(
            table_header.contains("RISK") && table_header.contains("ALGORITHM"),
            "table header missing: {table_header:?}"
        );
    }

    #[test]
    fn draw_dashboard_too_small_paints_only_the_resize_message() {
        let state = dashboard_with(Vec::new());
        let mut terminal = Terminal::new(TestBackend::new(59, 17)).expect("test terminal");
        let mut dashboard = None;
        terminal
            .draw(|frame| {
                draw_screen(
                    frame,
                    &state,
                    &theme(ThemeId::Dark),
                    std::time::Duration::ZERO,
                    &mut dashboard,
                    true,
                    TEST_VERSION,
                );
            })
            .expect("draw");
        let buffer = terminal.backend().buffer();
        let text: String = (0..17)
            .map(|y| line(buffer, y, 59))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(text.contains("too small"), "no resize message: {text}");
        assert!(!text.contains("Findings"), "chrome leaked: {text}");
    }

    #[test]
    fn draw_dashboard_esc_and_quit_still_work_after_scan_done() {
        // The screen wiring must not swallow the global bindings: a `q` press
        // on the dashboard returns Quit through update().
        let mut state = dashboard_with(Vec::new());
        let commands = update(
            &mut state,
            AppEvent::Key(KeyEvent::new(
                crossterm::event::KeyCode::Char('q'),
                KeyModifiers::NONE,
            )),
        );
        assert_eq!(commands, vec![crate::tui::state::Command::Quit]);
    }
}

#[cfg(all(test, feature = "tui"))]
mod tui_actions_export_files {
    use std::path::Path;

    use super::write_export;

    #[test]
    fn tui_actions_write_export_stays_in_the_current_directory() {
        let directory = tempfile::tempdir().expect("temp dir");
        let payload = "{\"bomFormat\":\"CycloneDX\"}\n";
        let bytes = write_export(
            directory.path(),
            Path::new("orion-report.cbom.json"),
            payload,
        )
        .expect("write inside the root");
        assert_eq!(
            bytes,
            u64::try_from(payload.len()).expect("payload length fits u64")
        );
        assert_eq!(
            std::fs::read_to_string(directory.path().join("orion-report.cbom.json"))
                .expect("written report"),
            payload
        );

        for escaping in [
            Path::new("../escape.json"),
            Path::new("nested/escape.json"),
            Path::new("/tmp/escape.json"),
            Path::new("."),
        ] {
            assert!(
                write_export(directory.path(), escaping, "x").is_err(),
                "{escaping:?} must be refused"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn tui_actions_write_export_refuses_a_symlink_destination() {
        use std::os::unix::fs::symlink;

        let directory = tempfile::tempdir().expect("temp dir");
        let outside = tempfile::tempdir().expect("outside dir");
        let target = outside.path().join("outside.json");
        symlink(&target, directory.path().join("orion-report.cbom.json")).expect("plant symlink");

        assert!(
            write_export(
                directory.path(),
                Path::new("orion-report.cbom.json"),
                "payload"
            )
            .is_err(),
            "a planted symlink must not redirect the write"
        );
        assert!(!target.exists(), "the outside target must stay untouched");
    }
}
