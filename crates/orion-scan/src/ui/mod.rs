//! Terminal presentation for the Orion CLI.

pub(crate) mod console;
mod io;

pub(crate) use console::emergency_line;

/// Print one `error: <message>` line to standard error, with no backtrace.
pub(crate) fn report_error(message: &str) {
    io::err_line(&format!("error: {message}"));
}
