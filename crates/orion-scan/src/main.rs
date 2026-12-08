//! Orion command-line entry point.

mod ui;

use std::ffi::OsStr;
use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args = std::env::args_os();
    let _program = args.next();

    match args.next().as_deref() {
        Some(flag) if flag == OsStr::new("--version") && args.next().is_none() => {
            ui::console::version();
            ExitCode::SUCCESS
        }
        _ => {
            ui::console::usage();
            ExitCode::from(2)
        }
    }
}
