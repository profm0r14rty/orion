//! The single place where the CLI writes to stdout or stderr.

use std::io::{self, Write};

pub(crate) fn version() {
    let mut stdout = io::stdout().lock();
    let _ = writeln!(stdout, "orion {}", orion_scan_core::VERSION);
}

pub(crate) fn usage() {
    let mut stderr = io::stderr().lock();
    let _ = writeln!(stderr, "usage: orion [--version]");
}
