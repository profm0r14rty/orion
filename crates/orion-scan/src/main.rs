//! Orion command-line entry point.

// `pub` (rather than private modules) keeps the deliberately complete command
// surface and exit-status variants warning-free until later phases consume
// every field. A binary exports nothing, so this has no API impact.
pub mod cli;
pub mod exit;
mod panic;
mod ui;

use std::process::ExitCode;

use clap::Parser;

fn main() -> ExitCode {
    panic::install();

    let cli = match cli::Cli::try_parse() {
        Ok(cli) => cli,
        Err(error) => {
            // clap prints help and version to stdout (exit 0); usage errors go
            // to stderr and exit 2.
            let status = if error.use_stderr() {
                exit::ExitStatus::Usage
            } else {
                exit::ExitStatus::Ok
            };
            let _ = error.print();
            return status.code();
        }
    };

    if !matches!(
        &cli.command,
        cli::Commands::Version | cli::Commands::Completions(_)
    ) && let Err(error) = exit::install_ctrl_c()
    {
        ui::report_error(&format!("could not install the Ctrl-C handler: {error}"));
        return exit::ExitStatus::Runtime.code();
    }

    let status = dispatch(cli);
    if exit::interrupted() {
        exit::ExitStatus::Interrupted.code()
    } else {
        status.code()
    }
}

/// Route a parsed command line to its implementation.
///
/// Only `version` and `completions` have bodies in this phase. Every other
/// command reports that it is not implemented and exits with
/// [`exit::ExitStatus::Runtime`].
fn dispatch(cli: cli::Cli) -> exit::ExitStatus {
    match cli.command {
        cli::Commands::Version => {
            ui::console::version();
            exit::ExitStatus::Ok
        }
        cli::Commands::Completions(args) => {
            ui::console::completions(args.shell);
            exit::ExitStatus::Ok
        }
        cli::Commands::Scan(_)
        | cli::Commands::Demo(_)
        | cli::Commands::Doctor
        | cli::Commands::About(_)
        | cli::Commands::Explain(_)
        | cli::Commands::Rules(_)
        | cli::Commands::Mosca(_) => stub(),
    }
}

/// Placeholder body used until the command phases land.
fn stub() -> exit::ExitStatus {
    ui::report_error("not implemented yet");
    exit::ExitStatus::Runtime
}
