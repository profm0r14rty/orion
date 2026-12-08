//! Small buffered write helpers.
//!
//! Every terminal write in the binary goes through this module until the
//! dedicated output layer arrives in Phase 6.2. Keeping the raw
//! `std::io::Write` calls here means the rest of the crate cannot bypass the
//! payload/standard-error contract by accident.

use std::io::{self, Write};

/// Write one line to standard output.
pub(crate) fn out_line(text: &str) {
    let mut stdout = io::stdout().lock();
    let _ = writeln!(stdout, "{text}");
    let _ = stdout.flush();
}

/// Write raw bytes to standard output without adding a newline.
pub(crate) fn out_bytes(bytes: &[u8]) {
    let mut stdout = io::stdout().lock();
    let _ = stdout.write_all(bytes);
    let _ = stdout.flush();
}

/// Write one line to standard error.
pub(crate) fn err_line(text: &str) {
    let mut stderr = io::stderr().lock();
    let _ = writeln!(stderr, "{text}");
    let _ = stderr.flush();
}
