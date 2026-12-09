//! Terminal lifecycle safety for `orion tui`.
//!
//! [`TerminalGuard`] owns raw mode, the alternate screen, mouse capture and
//! the hidden cursor, and restores all four in `Drop`, including on early
//! return from `?` or an unwinding panic. [`install_panic_hook`] composes a
//! terminal restore with the crash-reporting hook from [`crate::panic`]: the
//! screen is handed back to the shell *before* the crash message is printed,
//! and the existing hook still writes its crash log. [`install_signal_handlers`]
//! watches SIGINT and SIGTERM on Unix so an external `kill` cannot leave the
//! shell in a broken alternate screen.

use std::io::{self, Stdout, Write, stdout};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

use crossterm::cursor::{Hide, Show};
use crossterm::event::{DisableMouseCapture, EnableMouseCapture};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};

/// Whether [`install_panic_hook`] has run in this process.
static PANIC_HOOK_INSTALLED: AtomicBool = AtomicBool::new(false);

/// Set by the SIGINT/SIGTERM handlers; the event loop polls it each frame.
#[cfg(unix)]
static SHUTDOWN: OnceLock<Arc<AtomicBool>> = OnceLock::new();

/// Owns the terminal modes the TUI needs for the lifetime of the session.
///
/// The writer is generic so the leave-sequences are unit-testable against an
/// in-memory fake; production always uses [`Stdout`] through [`TerminalGuard::enter`].
pub struct TerminalGuard<W: Write> {
    writer: W,
    active: bool,
}

impl TerminalGuard<Stdout> {
    /// Take over the terminal: raw mode, alternate screen, mouse capture,
    /// cursor hidden.
    ///
    /// Every mode the mouse, screen and cursor sequences belong to is entered
    /// together, so [`TerminalGuard::restore`] always undoes the full set.
    ///
    /// # Errors
    ///
    /// Returns the underlying I/O or terminal error. A failure at any step
    /// rolls back raw mode, so a failed entry never leaves the terminal in a
    /// half-owned state.
    pub fn enter() -> io::Result<Self> {
        enable_raw_mode()?;
        let mut writer = stdout();
        if let Err(error) = write_enter_sequences(&mut writer) {
            let _ = disable_raw_mode();
            return Err(error);
        }
        Ok(Self {
            writer,
            active: true,
        })
    }
}

impl<W: Write> TerminalGuard<W> {
    /// Build a guard over an arbitrary writer for tests; assumes the caller
    /// owns the real terminal modes and entered them with
    /// [`write_enter_sequences`].
    #[cfg(test)]
    pub(crate) fn on_writer(writer: W) -> Self {
        Self {
            writer,
            active: true,
        }
    }

    /// Restore the terminal: mouse capture off, alternate screen left, cursor
    /// shown, raw mode off. Idempotent; also called from `Drop`.
    ///
    /// Errors are deliberately ignored: restoration is best-effort teardown,
    /// and a terminal that refuses the sequences cannot be repaired here.
    pub fn restore(&mut self) {
        if self.active {
            let _ = write_restore_sequences(&mut self.writer);
            let _ = self.writer.flush();
            let _ = disable_raw_mode();
            self.active = false;
        }
    }

    /// Whether the terminal is currently owned by the guard.
    #[must_use]
    pub const fn is_active(&self) -> bool {
        self.active
    }
}

impl<W: Write> Drop for TerminalGuard<W> {
    fn drop(&mut self) {
        self.restore();
    }
}

/// Write the take-over sequences: alternate screen, mouse capture, cursor hidden.
///
/// # Errors
///
/// Propagates writer errors.
pub fn write_enter_sequences<W: Write>(writer: &mut W) -> io::Result<()> {
    execute!(writer, EnterAlternateScreen, EnableMouseCapture, Hide)
}

/// Write the leave sequences, in the inverse order of [`write_enter_sequences`]:
/// mouse capture off, alternate screen left, cursor shown.
///
/// # Errors
///
/// Propagates writer errors.
pub fn write_restore_sequences<W: Write>(writer: &mut W) -> io::Result<()> {
    execute!(writer, DisableMouseCapture, LeaveAlternateScreen, Show)
}

/// Restore the terminal unconditionally on the process standard output.
///
/// Used by the panic hook; every failure is ignored because a broken terminal
/// is exactly the situation this runs in.
pub fn restore_terminal() {
    let mut writer = stdout();
    let _ = write_restore_sequences(&mut writer);
    let _ = writer.flush();
    let _ = disable_raw_mode();
}

/// Install a panic hook that restores the terminal *before* the existing
/// crash-reporting hook runs.
///
/// This composes with [`crate::panic::install`]: the previously installed hook
/// (the crash logger) is called after the restore with the original panic
/// information, so the user gets the crash summary and crash log on their
/// normal screen instead of raw-mode garbage in the alternate screen.
/// Idempotent: repeated calls are no-ops, so it is safe from any entry point.
pub fn install_panic_hook() {
    if PANIC_HOOK_INSTALLED.swap(true, Ordering::SeqCst) {
        return;
    }
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        restore_terminal();
        previous(info);
    }));
}

/// Make SIGINT and SIGTERM stop the TUI cooperatively (Unix only).
///
/// Raw mode clears `ISIG`, so the terminal's Ctrl-C arrives as a key event
/// instead of a signal, but an external `kill`, a service manager or a dying
/// parent still delivers these signals. Without a handler the process would
/// die with the alternate screen active and the cursor hidden.
///
/// The handlers only set a flag; the event loop polls [`shutdown_requested`]
/// each frame and exits through `TerminalGuard::drop`, which keeps the single
/// writer-to-the-screen rule intact. `signal-hook` chains to the Ctrl-C flag
/// handler that [`crate::exit::install_ctrl_c`] installed first, so the
/// process-wide exit-code contract (130 when interrupted) still applies.
///
/// On Windows this is a no-op: the `ctrlc` handler installed by `main` already
/// receives console Ctrl-C.
///
/// # Errors
///
/// Returns the OS error when a handler cannot be registered.
#[cfg(unix)]
pub fn install_signal_handlers() -> io::Result<()> {
    use signal_hook::consts::{SIGINT, SIGTERM};

    let flag = SHUTDOWN.get_or_init(|| Arc::new(AtomicBool::new(false)));
    signal_hook::flag::register(SIGINT, Arc::clone(flag))?;
    signal_hook::flag::register(SIGTERM, Arc::clone(flag))?;
    Ok(())
}

/// Make SIGINT and SIGTERM stop the TUI cooperatively (Windows: no-op).
///
/// # Errors
///
/// Always succeeds; present so callers do not need `cfg`.
#[cfg(not(unix))]
pub fn install_signal_handlers() -> io::Result<()> {
    Ok(())
}

/// Whether a signal, or the process-wide Ctrl-C flag, asked the TUI to stop.
#[must_use]
pub fn shutdown_requested() -> bool {
    #[cfg(unix)]
    let signalled = SHUTDOWN
        .get()
        .is_some_and(|flag| flag.load(Ordering::SeqCst));
    #[cfg(not(unix))]
    let signalled = false;
    signalled || crate::exit::interrupted()
}

#[cfg(test)]
mod tests {
    use std::io::{self, Write};
    use std::sync::{Arc, Mutex};

    use super::{TerminalGuard, write_enter_sequences, write_restore_sequences};

    /// crossterm's enter-alternate-screen sequence.
    const ENTER_ALT_SCREEN: &[u8] = b"\x1b[?1049h";
    /// crossterm's leave-alternate-screen sequence.
    const LEAVE_ALT_SCREEN: &[u8] = b"\x1b[?1049l";
    /// crossterm's hide-cursor sequence.
    const HIDE_CURSOR: &[u8] = b"\x1b[?25l";
    /// crossterm's show-cursor sequence.
    const SHOW_CURSOR: &[u8] = b"\x1b[?25h";
    /// The first sequence crossterm writes to enable mouse capture.
    const ENABLE_MOUSE: &[u8] = b"\x1b[?1000h";
    /// The first sequence crossterm writes to disable mouse capture.
    const DISABLE_MOUSE: &[u8] = b"\x1b[?1006l";

    fn contains(haystack: &[u8], needle: &[u8]) -> bool {
        haystack
            .windows(needle.len())
            .any(|window| window == needle)
    }

    /// A cloneable in-memory writer so tests can inspect the bytes while the
    /// guard still holds the borrow.
    #[derive(Clone, Default)]
    struct SharedWriter(Arc<Mutex<Vec<u8>>>);

    impl SharedWriter {
        fn written(&self) -> Vec<u8> {
            self.0.lock().expect("test lock").clone()
        }
    }

    impl Write for SharedWriter {
        fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
            self.0.lock().expect("test lock").write(buffer)
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn guard_writes_leave_sequences_on_drop() {
        let writer = SharedWriter::default();
        {
            let guard = TerminalGuard::on_writer(writer.clone());
            assert!(guard.is_active());
        }

        let fake = writer.written();
        assert!(
            contains(&fake, LEAVE_ALT_SCREEN),
            "drop did not write the leave-alternate-screen sequence: {fake:?}"
        );
        assert!(
            contains(&fake, SHOW_CURSOR),
            "drop did not write the show-cursor sequence: {fake:?}"
        );
        assert!(
            contains(&fake, DISABLE_MOUSE),
            "drop did not disable mouse capture: {fake:?}"
        );
    }

    #[test]
    fn restore_is_idempotent() {
        let writer = SharedWriter::default();
        let mut guard = TerminalGuard::on_writer(writer.clone());
        guard.restore();
        assert!(!guard.is_active());
        let written_once = writer.written();
        guard.restore();
        drop(guard);
        assert_eq!(
            writer.written(),
            written_once,
            "a restored guard must not write sequences again"
        );
    }

    #[test]
    fn enter_and_restore_sequences_are_inverse() {
        let mut enter = Vec::new();
        write_enter_sequences(&mut enter).expect("writing to a Vec cannot fail");
        let mut restore = Vec::new();
        write_restore_sequences(&mut restore).expect("writing to a Vec cannot fail");

        // Take-over turns the alternate screen, mouse and hidden cursor on;
        // leave turns exactly those three back off.
        assert!(contains(&enter, ENTER_ALT_SCREEN));
        assert!(contains(&enter, HIDE_CURSOR));
        assert!(contains(&enter, ENABLE_MOUSE));
        assert!(contains(&restore, LEAVE_ALT_SCREEN));
        assert!(contains(&restore, SHOW_CURSOR));
        assert!(contains(&restore, DISABLE_MOUSE));
    }
}
