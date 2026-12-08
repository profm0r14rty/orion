//! Terminal presentation for the Orion CLI.

pub mod console;
pub mod sanitize;
pub mod theme;

pub use console::emergency_line;

/// Print one `error: <message>` line to standard error, with no backtrace.
pub fn report_error(message: &str) {
    let message = sanitize::safe_display(message);
    console::Out::error(&format!("error: {message}"));
}
