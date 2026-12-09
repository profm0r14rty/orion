//! Command-line surface for the `orion` binary.
//!
//! This module only describes arguments. Every command body lives in
//! [`crate::main`]'s dispatcher, and later phases replace the stub bodies
//! there without touching the parser.

use std::path::PathBuf;

use clap::{Args, Parser, Subcommand, ValueEnum};
use clap_complete::Shell;

/// Offline post-quantum cryptography scanner.
#[derive(Debug, Parser)]
#[command(
    name = "orion",
    version,
    about = "Find quantum-vulnerable cryptography in source code",
    long_about = "Orion scans source code and configuration for cryptographic \
                  algorithms, ranks each finding with Mosca's inequality and \
                  emits a CycloneDX 1.6 CBOM. It runs fully offline."
)]
pub struct Cli {
    /// Disable coloured output.
    #[arg(long, global = true)]
    pub no_color: bool,

    /// Suppress progress and status messages.
    #[arg(short, long, global = true)]
    pub quiet: bool,

    /// Increase diagnostic verbosity (repeatable).
    #[arg(short, long, global = true, action = clap::ArgAction::Count)]
    pub verbose: u8,

    /// Command to run.
    #[command(subcommand)]
    pub command: Commands,
}

/// Every top-level command.
#[derive(Debug, Subcommand)]
pub enum Commands {
    /// Scan a directory or an https:// Git repository.
    Scan(ScanArgs),

    /// Scan the bundled, deliberately insecure sample project.
    Demo(DemoArgs),

    /// Open the interactive terminal dashboard.
    Tui(TuiArgs),

    /// Check the local environment for common problems.
    Doctor,

    /// Show credits, project links and build information.
    About(AboutArgs),

    /// Explain an algorithm in plain English.
    Explain(ExplainArgs),

    /// Browse and test the detection rule packs.
    Rules(RulesArgs),

    /// Compute Mosca's inequality for a data lifetime and migration time.
    Mosca(MoscaArgs),

    /// Print version information.
    Version,

    /// Generate shell completion scripts.
    Completions(CompletionsArgs),
}

/// Supported payload formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Format {
    /// Human-readable terminal report.
    Pretty,
    /// Full scan report as JSON.
    Json,
    /// CycloneDX 1.6 CBOM.
    Cbom,
    /// SARIF 2.1.0 results.
    Sarif,
    /// Markdown report.
    Markdown,
    /// Self-contained HTML report.
    Html,
    /// Risk rollup summary.
    Summary,
}

/// Formats accepted by `orion demo`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum DemoFormat {
    /// Human-readable terminal report.
    Pretty,
    /// Full scan report as JSON.
    Json,
    /// Risk rollup summary.
    Summary,
}

/// Risk level accepted by `--fail-on`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum FailOn {
    /// Findings at critical risk or above.
    Critical,
    /// Findings at high risk or above.
    High,
    /// Findings at medium risk or above.
    Medium,
    /// Findings at low risk or above.
    Low,
}

/// Legacy compatibility mode for the CBOM exporter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Compat {
    /// Emit the `ecdat:` property mirrors alongside the `orion:` ones.
    Ecdat,
    /// Emit only the `orion:` properties.
    None,
}

/// Arguments for `orion scan`.
#[derive(Debug, Args)]
pub struct ScanArgs {
    /// Directory to scan, or an https:// Git repository URL.
    #[arg(default_value = ".")]
    pub target: String,

    /// Treat TARGET as an https:// Git repository to clone and scan.
    #[arg(long)]
    pub git_url: bool,

    /// Output format.
    #[arg(short, long, value_enum, default_value = "pretty")]
    pub format: Format,

    /// Write the payload to FILE instead of standard output.
    #[arg(short, long, value_name = "FILE")]
    pub output: Option<PathBuf>,

    /// Exit 1 when a finding is at or above LEVEL.
    #[arg(long, value_name = "LEVEL", value_enum)]
    pub fail_on: Option<FailOn>,

    /// Disable abstract-syntax-tree context refinement.
    #[arg(long)]
    pub no_ast: bool,

    /// Legacy CBOM property mirrors (default: ecdat during 0.x).
    #[arg(long, value_name = "MODE", value_enum)]
    pub compat: Option<Compat>,

    /// Shelf life (Y) in years, overriding the path heuristic.
    #[arg(long, value_name = "YEARS")]
    pub shelf_life: Option<f64>,

    /// Migration time (X) in years, overriding the asset-type heuristic.
    #[arg(long, value_name = "YEARS")]
    pub migration_years: Option<f64>,

    /// Exclude files or directories whose path matches GLOB (repeatable).
    #[arg(long, value_name = "GLOB")]
    pub exclude: Vec<String>,

    /// Skip files larger than MB mebibytes.
    #[arg(long, value_name = "MB")]
    pub max_file_size: Option<u64>,

    /// Include the rationale and migration note per finding.
    #[arg(long)]
    pub detail: bool,

    /// Never show a progress spinner.
    #[arg(long)]
    pub no_progress: bool,

    /// Maximum findings shown in the pretty report.
    #[arg(long, default_value_t = 15, value_name = "N")]
    pub limit: usize,
}

/// Arguments for `orion demo`.
#[derive(Debug, Args)]
pub struct DemoArgs {
    /// Output format.
    #[arg(short, long, value_enum, default_value = "pretty")]
    pub format: DemoFormat,

    /// Maximum findings shown in the pretty report.
    #[arg(long, default_value_t = 15, value_name = "N")]
    pub limit: usize,
}

/// Arguments for `orion tui`.
#[derive(Debug, Args)]
pub struct TuiArgs {
    /// Directory to scan, or an https:// Git repository URL.
    #[arg(default_value = ".")]
    pub path: String,

    /// Open straight at the bundled, deliberately insecure demo project.
    #[arg(long)]
    pub demo: bool,

    /// Starting colour theme.
    #[arg(long, value_enum, default_value = "auto")]
    pub theme: Theme,

    /// Disable animation and transition effects.
    #[arg(long)]
    pub no_motion: bool,

    /// Debug builds only: panic after the first frame to verify the terminal
    /// lifecycle (guard restore and crash reporting). Hidden from help.
    #[cfg(debug_assertions)]
    #[arg(long, hide = true)]
    pub debug_panic: bool,
}

/// Starting colour theme for the TUI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Theme {
    /// Ask the terminal which scheme it uses.
    Auto,
    /// The dark brand palette.
    Dark,
    /// The light brand palette.
    Light,
}

/// Arguments for `orion about`.
#[derive(Debug, Args)]
pub struct AboutArgs {
    /// Seconds to twinkle the constellation (0 disables animation).
    #[arg(long, default_value_t = 3.0, value_name = "SECONDS")]
    pub spin: f64,

    /// Never animate; print a single static frame.
    #[arg(long)]
    pub no_anim: bool,
}

/// Arguments for `orion explain`.
#[derive(Debug, Args)]
pub struct ExplainArgs {
    /// Algorithm, rule name or family to explain (case-insensitive).
    pub name: String,
}

/// Arguments for `orion rules`.
#[derive(Debug, Args)]
pub struct RulesArgs {
    /// Rule action to run.
    #[command(subcommand)]
    pub command: RulesCommand,
}

/// Subcommands of `orion rules`.
#[derive(Debug, Subcommand)]
pub enum RulesCommand {
    /// List the detection rules Orion ships with.
    List(RulesListArgs),

    /// Show one rule in detail.
    Show(RulesShowArgs),

    /// Run the positive and negative snippets embedded in the rules.
    Test(RulesTestArgs),
}

/// Arguments for `orion rules list`.
#[derive(Debug, Args)]
pub struct RulesListArgs {
    /// Case-insensitive substring over rule id, name and family.
    pub query: Option<String>,

    /// Only rules whose family contains this value.
    #[arg(long)]
    pub family: Option<String>,

    /// Only rules that detect this language.
    #[arg(long)]
    pub language: Option<String>,

    /// Emit the results as JSON on stdout.
    #[arg(long)]
    pub json: bool,
}

/// Arguments for `orion rules show`.
#[derive(Debug, Args)]
pub struct RulesShowArgs {
    /// Stable rule identifier, for example `ORION-RSA-001`.
    pub rule_id: String,
}

/// Arguments for `orion rules test`.
#[derive(Debug, Args)]
pub struct RulesTestArgs {
    /// Test only this rule; every rule when omitted.
    pub rule_id: Option<String>,

    /// Emit the results as JSON on stdout.
    #[arg(long)]
    pub json: bool,
}

/// Arguments for `orion mosca`.
#[derive(Debug, Args)]
pub struct MoscaArgs {
    /// Y: data lifetime in years (data must stay secret).
    #[arg(short = 'x', long = "shelf-life", value_name = "YEARS")]
    pub shelf_life: Option<f64>,

    /// X: migration time in years.
    #[arg(short = 'y', long = "migration", value_name = "YEARS")]
    pub migration: Option<f64>,

    /// Z: quantum threat horizon in years.
    #[arg(
        short = 'z',
        long = "horizon",
        visible_alias = "threat",
        value_name = "YEARS"
    )]
    pub horizon: Option<f64>,
}

/// Arguments for `orion completions`.
#[derive(Debug, Args)]
pub struct CompletionsArgs {
    /// Shell to generate completions for.
    pub shell: Shell,
}
