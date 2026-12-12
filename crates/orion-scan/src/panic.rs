//! Last-resort crash reporting.
//!
//! A panic hook replaces the default hook so a bug prints one actionable
//! stderr line, writes the full report and backtrace to a crash log, and
//! exits with [`ExitStatus::Runtime`]. It never prints a backtrace to the
//! terminal and never touches the network.

use std::backtrace::Backtrace;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::exit::ExitStatus;
use crate::ui;

/// Where users should report a crash.
const ISSUES_URL: &str = "https://github.com/profm0r14rty/orion/issues";

/// Install the crash-reporting panic hook.
pub fn install() {
    std::panic::set_hook(Box::new(|info| {
        // A process exit skips destructors, so an active animation guard
        // cannot restore the cursor itself. Do it before the process dies.
        ui::console::restore_hidden_cursor();

        let report = crash_report(info);
        let path = write_crash_log(&report);

        let line = path.map_or_else(
            || {
                format!(
                    "orion hit a bug and could not write a crash log; \
                     please report it at {ISSUES_URL}"
                )
            },
            |path| {
                format!(
                    "orion hit a bug; the crash log is at {}; \
                     please report it at {ISSUES_URL}",
                    path.display()
                )
            },
        );

        // The hook must not use the normal report_error path: this runs while
        // the process is unwinding and stderr may already be in a bad state.
        ui::emergency_line(&line);
        std::process::exit(i32::from(ExitStatus::Runtime.number()));
    }));
}

/// Render the panic report that is written to the crash log.
fn crash_report(info: &std::panic::PanicHookInfo<'_>) -> String {
    let mut report = String::new();

    let _ = writeln!(report, "orion {} crash report", orion_scan_core::VERSION);
    let _ = writeln!(report, "os: {}", std::env::consts::OS);
    let _ = writeln!(report, "arch: {}", std::env::consts::ARCH);
    let _ = writeln!(
        report,
        "thread: {}",
        std::thread::current().name().unwrap_or("<unnamed>")
    );

    if let Some(location) = info.location() {
        let _ = writeln!(
            report,
            "location: {}:{}:{}",
            location.file(),
            location.line(),
            location.column()
        );
    } else {
        let _ = writeln!(report, "location: <unknown>");
    }

    let _ = writeln!(report, "message: {}", panic_message(info));
    let _ = writeln!(report, "\nbacktrace:\n{}", Backtrace::force_capture());

    report
}

/// Borrow the panic payload as text without assuming it is a string.
fn panic_message<'a>(info: &'a std::panic::PanicHookInfo<'_>) -> &'a str {
    if let Some(message) = info.payload().downcast_ref::<&'static str>() {
        message
    } else if let Some(message) = info.payload().downcast_ref::<String>() {
        message.as_str()
    } else {
        "<non-string panic payload>"
    }
}

/// Write the report to the state directory, falling back to the temp dir.
fn write_crash_log(report: &str) -> Option<PathBuf> {
    let state_path = crash_log_path(&state_directory());
    if fs::create_dir_all(parent_of(&state_path)).is_ok() && fs::write(&state_path, report).is_ok()
    {
        return Some(state_path);
    }

    let temp_path = std::env::temp_dir().join(crash_log_file_name());
    if fs::write(&temp_path, report).is_ok() {
        return Some(temp_path);
    }

    None
}

/// The platform state directory, when the OS provides one.
fn state_directory() -> PathBuf {
    directories::ProjectDirs::from("io", "Meridian Labs", "orion")
        .and_then(|dirs| dirs.state_dir().map(Path::to_path_buf))
        .unwrap_or_else(std::env::temp_dir)
}

/// A unique crash log path below `base`.
fn crash_log_path(base: &Path) -> PathBuf {
    base.join("crashes").join(crash_log_file_name())
}

/// A unique crash log file name for this process.
fn crash_log_file_name() -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs());

    format!("orion-crash-{}-{seconds}.log", std::process::id())
}

/// Parent directory of `path`, or `None` for a root path.
fn parent_of(path: &Path) -> &Path {
    path.parent().unwrap_or_else(|| Path::new("."))
}

#[cfg(test)]
mod tests {
    use super::{crash_log_path, parent_of};
    use std::path::Path;

    #[test]
    fn crash_log_path_is_below_the_base() {
        let path = crash_log_path(Path::new("/state"));
        assert!(path.starts_with("/state/crashes"));
        assert!(
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("orion-crash-") && name.ends_with(".log"))
        );
    }

    #[test]
    fn parent_of_root_is_the_current_directory() {
        assert_eq!(parent_of(Path::new("/")), Path::new("."));
    }
}
