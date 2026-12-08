//! The single place where the CLI writes payloads and diagnostics.

use clap::CommandFactory;
use clap_complete::Shell;

use super::io;
use crate::cli::Cli;

/// Print the version line to standard output.
pub(crate) fn version() {
    io::out_line(&format!("orion {}", orion_scan_core::VERSION));
}

/// Generate a completion script and write it to standard output.
pub(crate) fn completions(shell: Shell) {
    let mut buffer = Vec::new();
    clap_complete::generate(shell, &mut Cli::command(), "orion", &mut buffer);
    io::out_bytes(&buffer);
}

/// Print one line to standard error even while the process is unwinding.
pub(crate) fn emergency_line(text: &str) {
    io::err_line(text);
}
