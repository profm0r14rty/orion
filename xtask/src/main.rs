//! Repository automation for Orion.

use std::process::ExitCode;

const USAGE: &str = "usage: cargo xtask <command>";

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);

    match args.next().as_deref() {
        Some(command) => {
            eprintln!("{USAGE}");
            eprintln!("unknown command: {command}");
            ExitCode::from(2)
        }
        None => {
            eprintln!("{USAGE}");
            ExitCode::from(2)
        }
    }
}
