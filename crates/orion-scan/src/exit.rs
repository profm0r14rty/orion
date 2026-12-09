//! Process exit codes and the cooperative Ctrl-C flag.
//!
//! The numeric values are part of Orion's public CLI contract and are frozen
//! by `docs` and the legacy tool: `0` success, `1` findings at or above
//! `--fail-on`, `2` usage or validation error, `3` runtime or unexpected
//! error, `130` interrupted.

use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};

/// Exit status of the `orion` process.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum ExitStatus {
    /// The command completed and found nothing at or above the threshold.
    Ok = 0,
    /// At least one finding was at or above `--fail-on`.
    Findings = 1,
    /// The command line was invalid, or an input failed validation.
    Usage = 2,
    /// Scanning, I/O or an unexpected internal failure.
    Runtime = 3,
    /// The process was interrupted by Ctrl-C.
    Interrupted = 130,
}

impl ExitStatus {
    /// The numeric process exit code.
    #[must_use]
    pub const fn number(self) -> u8 {
        self as u8
    }

    /// Convert to the standard library's [`ExitCode`].
    #[must_use]
    pub fn code(self) -> ExitCode {
        ExitCode::from(self.number())
    }
}

/// Set by the Ctrl-C handler; command loops poll it and stop cooperatively.
static INTERRUPTED: AtomicBool = AtomicBool::new(false);

/// Install the Ctrl-C handler.
///
/// The handler does not exit the process itself. It sets an atomic flag that
/// long-running command bodies poll with [`interrupted`], so they can stop at
/// a safe point and return [`ExitStatus::Interrupted`].
///
/// # Errors
///
/// Returns the platform handler error when a handler cannot be installed.
pub fn install_ctrl_c() -> Result<(), ctrlc::Error> {
    ctrlc::set_handler(request_interrupt)
}

/// Set the cooperative interrupt flag.
///
/// The Ctrl-C handler calls this, and so does the TUI's cancel action, so both
/// paths stop long-running work through exactly the same flag and the process
/// exits with [`ExitStatus::Interrupted`] either way.
pub fn request_interrupt() {
    INTERRUPTED.store(true, Ordering::SeqCst);
}

/// Whether Ctrl-C has been received since the process started.
#[must_use]
pub fn interrupted() -> bool {
    INTERRUPTED.load(Ordering::SeqCst)
}

/// Clear the interrupt flag for an isolated unit test.
///
/// The flag is process-wide by design; nextest runs every test in its own
/// process, so only the in-process `cargo test` fallback needs this.
#[cfg(all(test, feature = "tui"))]
pub(crate) fn reset_interrupt() {
    INTERRUPTED.store(false, Ordering::SeqCst);
}

#[cfg(test)]
mod tests {
    use super::ExitStatus;

    #[test]
    fn numeric_codes_are_stable() {
        assert_eq!(ExitStatus::Ok.number(), 0);
        assert_eq!(ExitStatus::Findings.number(), 1);
        assert_eq!(ExitStatus::Usage.number(), 2);
        assert_eq!(ExitStatus::Runtime.number(), 3);
        assert_eq!(ExitStatus::Interrupted.number(), 130);
    }

    #[test]
    fn code_matches_number() {
        for status in [
            ExitStatus::Ok,
            ExitStatus::Findings,
            ExitStatus::Usage,
            ExitStatus::Runtime,
            ExitStatus::Interrupted,
        ] {
            assert_eq!(status.code(), std::process::ExitCode::from(status.number()));
        }
    }
}
