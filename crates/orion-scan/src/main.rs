//! Orion command-line entry point.

// `pub` (rather than private modules) keeps the deliberately complete command
// surface and exit-status variants warning-free until later phases consume
// every field. A binary exports nothing, so this has no API impact.
pub mod cli;
pub mod commands;
pub mod config;
pub mod exit;
mod panic;
// Public like `cli` and `exit`: the output and colour modules are a complete
// surface whose later renderers consume piece by piece, and keeping them
// reachable avoids dead-code warnings on the not-yet-used tokens.
pub mod ui;

use std::process::ExitCode;

use clap::Parser;

fn main() -> ExitCode {
    panic::install();

    let cli = match cli::Cli::try_parse() {
        Ok(cli) => cli,
        Err(error) => {
            // clap renders help and version to stdout (exit 0); usage errors
            // go to stderr and exit 2. Rendering through `Out` keeps the
            // terminal boundary in one module, and the plain rendering means
            // no colour can reach a payload.
            let to_stderr = error.use_stderr();
            let status = if to_stderr {
                exit::ExitStatus::Usage
            } else {
                exit::ExitStatus::Ok
            };
            let rendered = error.render().to_string();
            if to_stderr {
                ui::console::Out::error(rendered.trim_end_matches('\n'));
            } else {
                ui::console::Out::payload(&rendered);
            }
            return status.code();
        }
    };

    ui::console::set_no_color(cli.no_color);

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
    let quiet = cli.quiet;
    match cli.command {
        cli::Commands::Version => {
            ui::console::version();
            exit::ExitStatus::Ok
        }
        cli::Commands::Completions(args) => {
            ui::console::completions(args.shell);
            exit::ExitStatus::Ok
        }
        cli::Commands::Scan(args) => commands::scan::run(&args, quiet),
        cli::Commands::Demo(args) => commands::demo::run(&args, quiet),
        cli::Commands::Explain(args) => commands::explain::run(&args),
        cli::Commands::Rules(args) => commands::rules::run(&args),
        cli::Commands::Mosca(args) => commands::mosca::run(&args),
        cli::Commands::Doctor | cli::Commands::About(_) => stub(),
    }
}

/// Placeholder body used until the command phases land.
fn stub() -> exit::ExitStatus {
    ui::report_error("not implemented yet");
    exit::ExitStatus::Runtime
}
