//! The single module allowed to write to the terminal.
//!
//! Every byte the binary sends to standard output or standard error goes
//! through [`Out`]. Payload formats borrow [`Out::payload`], which writes the
//! payload bytes and nothing else; progress, status and diagnostics borrow
//! [`Out::status`] or [`Out::error`], which always write to standard error.
//! Colour is never added here: the payload path is raw by construction, and
//! the status path stays plain until a renderer explicitly styles it with the
//! tokens in [`super::theme`].
//!
//! This is the one module allowed to use the standard print macros. The
//! workspace bans them (`clippy::disallowed_macros` in `clippy.toml`) so no
//! other module can bypass the payload/error split by accident. The allow is
//! therefore deliberate and module-scoped, not a blanket exception.
#![allow(clippy::disallowed_macros)] // The terminal boundary lives here.

use std::io::{self, IsTerminal, Write};
use std::sync::atomic::{AtomicBool, Ordering};

use clap::CommandFactory;
use clap_complete::Shell;

use crate::cli::Cli;

/// Width used when `COLUMNS` is absent or invalid.
pub const DEFAULT_WIDTH: usize = 80;

/// The colour capability of the current terminal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColourDepth {
    /// No colour: not a terminal, `NO_COLOR`, or `--no-color`.
    None,
    /// The 16 classic ANSI colours.
    Ansi16,
    /// The 256-colour xterm palette.
    Ansi256,
    /// 24-bit truecolour.
    TrueColor,
}

/// Set by `--no-color` before any output is written.
static NO_COLOR_FLAG: AtomicBool = AtomicBool::new(false);

/// Whether the animated cursor is currently hidden.
static CURSOR_HIDDEN: AtomicBool = AtomicBool::new(false);

/// ANSI sequence that hides the terminal cursor.
const HIDE_CURSOR: &str = "\u{1b}[?25l";

/// ANSI sequence that shows the cursor again and resets every attribute.
const SHOW_CURSOR: &str = "\u{1b}[?25h\u{1b}[0m";

/// The one sink for terminal output.
pub struct Out;

impl Out {
    /// Write raw payload bytes to standard output, adding nothing.
    ///
    /// Payload formats call this with their finished document. The bytes are
    /// not sanitised, colourised or newline-terminated: the payload contract
    /// is exact and byte-for-byte reproducible.
    pub fn payload(text: &str) {
        Self::payload_bytes(text.as_bytes());
    }

    /// Write raw payload bytes to standard output, adding nothing.
    pub fn payload_bytes(bytes: &[u8]) {
        let mut stdout = io::stdout().lock();
        let _ = stdout.write_all(bytes);
        let _ = stdout.flush();
    }

    /// Write one status line to standard error.
    pub fn status(text: &str) {
        write_line(text);
    }

    /// Write one diagnostic line to standard error.
    pub fn error(text: &str) {
        write_line(text);
    }

    /// Write a transient progress fragment to standard error, adding nothing.
    ///
    /// The caller supplies any carriage returns or padding. This is only used
    /// for the interactive spinner, which is drawn on a terminal; piped
    /// stderr receives ordinary status lines instead.
    pub fn progress(text: &str) {
        let mut stderr = io::stderr().lock();
        let _ = stderr.write_all(text.as_bytes());
        let _ = stderr.flush();
    }
}

/// An RAII cursor guard.
///
/// Creating the guard hides the terminal cursor; dropping it always shows the
/// cursor and resets SGR attributes, even when the caller unwound from a
/// panic. The writer is generic so the behaviour is unit-testable with an
/// in-memory fake. A panic that reaches the process hook is handled by
/// [`restore_hidden_cursor`], which the crash reporter calls before exiting.
pub struct TerminalGuard<W: Write> {
    writer: W,
    active: bool,
}

impl<W: Write> TerminalGuard<W> {
    /// Hide the cursor on `writer`.
    ///
    /// # Errors
    ///
    /// Returns the underlying I/O error when the hide sequence cannot be
    /// written or flushed.
    pub fn new(mut writer: W) -> io::Result<Self> {
        writer.write_all(HIDE_CURSOR.as_bytes())?;
        writer.flush()?;
        CURSOR_HIDDEN.store(true, Ordering::SeqCst);
        Ok(Self {
            writer,
            active: true,
        })
    }
}

impl<W: Write> Drop for TerminalGuard<W> {
    fn drop(&mut self) {
        if !self.active {
            return;
        }
        let _ = self.writer.write_all(SHOW_CURSOR.as_bytes());
        let _ = self.writer.flush();
        self.active = false;
        CURSOR_HIDDEN.store(false, Ordering::SeqCst);
    }
}

/// Hide the cursor on standard output for as long as the guard lives.
///
/// # Errors
///
/// Returns the underlying I/O error when the hide sequence cannot be written.
pub fn hide_cursor() -> io::Result<TerminalGuard<io::Stdout>> {
    TerminalGuard::new(io::stdout())
}

/// Restore the cursor unconditionally if a guard had hidden it.
///
/// This is the panic-safe half of [`TerminalGuard`]: the crash hook calls it
/// before the process exits, because a process exit does not run destructors.
pub fn restore_hidden_cursor() {
    if CURSOR_HIDDEN.swap(false, Ordering::SeqCst) {
        let mut stdout = io::stdout().lock();
        let _ = stdout.write_all(SHOW_CURSOR.as_bytes());
        let _ = stdout.flush();
    }
}

/// A short label for the colour capability, used by `orion doctor`.
#[must_use]
pub const fn colour_label(depth: ColourDepth) -> &'static str {
    match depth {
        ColourDepth::None => "none",
        ColourDepth::Ansi16 => "ansi16",
        ColourDepth::Ansi256 => "ansi256",
        ColourDepth::TrueColor => "truecolor",
    }
}

/// Whether the current locale advertises UTF-8.
///
/// `LC_ALL` wins over `LC_CTYPE`, which wins over `LANG`, matching the usual
/// libc precedence. An unset or non-UTF-8 locale returns `false` so callers
/// can fall back to ASCII glyphs.
#[must_use]
pub fn utf8_locale() -> bool {
    for name in ["LC_ALL", "LC_CTYPE", "LANG"] {
        if let Ok(value) = std::env::var(name)
            && !value.is_empty()
        {
            let lower = value.to_ascii_lowercase();
            return lower.contains("utf-8") || lower.contains("utf8");
        }
    }
    false
}

/// Record the global `--no-color` flag.
pub fn set_no_color(disabled: bool) {
    NO_COLOR_FLAG.store(disabled, Ordering::Relaxed);
}

/// Whether standard output is attached to a terminal.
#[must_use]
pub fn is_tty() -> bool {
    io::stdout().is_terminal()
}

/// The terminal width, or [`DEFAULT_WIDTH`] when it cannot be determined.
#[must_use]
pub fn width() -> usize {
    std::env::var("COLUMNS")
        .ok()
        .and_then(|value| value.trim().parse::<usize>().ok())
        .filter(|columns| *columns > 0)
        .unwrap_or(DEFAULT_WIDTH)
}

/// The colour capability after applying the environment and `--no-color`.
#[must_use]
pub fn colour_depth() -> ColourDepth {
    let colorterm = std::env::var("COLORTERM").ok();
    let term = std::env::var("TERM").ok();
    let no_color = NO_COLOR_FLAG.load(Ordering::Relaxed) || env_present("NO_COLOR");
    let force = env_truthy("CLICOLOR_FORCE");

    resolve_colour_depth(
        is_tty(),
        no_color,
        force,
        colorterm.as_deref(),
        term.as_deref(),
    )
}

/// Resolve the colour capability from already-read inputs.
///
/// Split out from [`colour_depth`] so the precedence rules are testable
/// without mutating the process environment.
#[must_use]
pub fn resolve_colour_depth(
    stdout_is_tty: bool,
    no_color: bool,
    force: bool,
    colorterm: Option<&str>,
    term: Option<&str>,
) -> ColourDepth {
    // An explicit --no-color or NO_COLOR wins over everything, including a
    // forced colour. CLICOLOR_FORCE may promote a pipe to colour, but it must
    // never override an explicit opt-out.
    if no_color {
        return ColourDepth::None;
    }
    if !stdout_is_tty && !force {
        return ColourDepth::None;
    }
    if colorterm.is_some_and(is_truecolor) {
        return ColourDepth::TrueColor;
    }
    match term {
        Some(value) if value.to_ascii_lowercase().contains("256color") => ColourDepth::Ansi256,
        Some(value) if value.is_empty() || value.eq_ignore_ascii_case("dumb") => ColourDepth::None,
        _ => ColourDepth::Ansi16,
    }
}

/// Print the version line to standard output.
pub fn version() {
    Out::payload(&format!("orion {}\n", orion_scan_core::VERSION));
}

/// Generate a completion script and write it to standard output.
pub fn completions(shell: Shell) {
    let mut buffer = Vec::new();
    clap_complete::generate(shell, &mut Cli::command(), "orion", &mut buffer);
    Out::payload_bytes(&buffer);
}

/// Print one line to standard error even while the process is unwinding.
pub fn emergency_line(text: &str) {
    Out::error(&super::sanitize::safe_display(text));
}

/// Write `text` to standard error as one line.
fn write_line(text: &str) {
    let mut stderr = io::stderr().lock();
    let _ = stderr.write_all(text.as_bytes());
    if !text.ends_with('\n') {
        let _ = stderr.write_all(b"\n");
    }
    let _ = stderr.flush();
}

/// Whether `COLORTERM` names a truecolour terminal.
fn is_truecolor(value: &str) -> bool {
    value.eq_ignore_ascii_case("truecolor")
        || value.eq_ignore_ascii_case("24bit")
        || value.to_ascii_lowercase().contains("truecolor")
}

/// Whether an environment variable is present and non-empty.
fn env_present(name: &str) -> bool {
    std::env::var_os(name).is_some_and(|value| !value.is_empty())
}

/// Whether an environment variable is set to a non-zero value.
fn env_truthy(name: &str) -> bool {
    std::env::var(name).is_ok_and(|value| !value.is_empty() && value != "0")
}

#[cfg(test)]
mod tests {
    use super::{
        ColourDepth, DEFAULT_WIDTH, HIDE_CURSOR, SHOW_CURSOR, TerminalGuard, resolve_colour_depth,
        width,
    };

    #[test]
    fn truecolor_beats_term() {
        let depth = resolve_colour_depth(
            true,
            false,
            false,
            Some("truecolor"),
            Some("xterm-256color"),
        );
        assert_eq!(depth, ColourDepth::TrueColor);
    }

    #[test]
    fn term_256_is_recognised() {
        let depth = resolve_colour_depth(true, false, false, None, Some("screen-256color"));
        assert_eq!(depth, ColourDepth::Ansi256);
    }

    #[test]
    fn plain_term_is_sixteen_colours() {
        let depth = resolve_colour_depth(true, false, false, None, Some("xterm"));
        assert_eq!(depth, ColourDepth::Ansi16);
    }

    #[test]
    fn pipes_have_no_colour_unless_forced() {
        assert_eq!(
            resolve_colour_depth(false, false, false, Some("truecolor"), Some("xterm")),
            ColourDepth::None
        );
        assert_eq!(
            resolve_colour_depth(false, false, true, Some("truecolor"), Some("xterm")),
            ColourDepth::TrueColor
        );
    }

    #[test]
    fn no_color_beats_a_forced_terminal() {
        assert_eq!(
            resolve_colour_depth(true, true, true, Some("truecolor"), Some("xterm-256color")),
            ColourDepth::None
        );
    }

    #[test]
    fn dumb_terminal_has_no_colour_by_default() {
        assert_eq!(
            resolve_colour_depth(true, false, false, None, Some("dumb")),
            ColourDepth::None
        );
    }

    #[test]
    fn width_defaults_to_eighty() {
        assert_eq!(DEFAULT_WIDTH, 80);
        assert!(width() > 0);
    }

    #[test]
    fn terminal_guard_restores_state_when_dropped() {
        let mut fake = Vec::new();
        {
            let _guard = TerminalGuard::new(&mut fake).expect("hide cursor");
        }

        let restored = String::from_utf8(fake).expect("ASCII escape sequences are UTF-8");
        assert_eq!(restored, format!("{HIDE_CURSOR}{SHOW_CURSOR}"));
    }
}
