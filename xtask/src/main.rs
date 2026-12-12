//! Repository automation for Orion.

use std::fmt::Write as _;
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use clap::{CommandFactory, Parser as _};
use clap_complete::Shell;
use orion_scan::cli::Cli;

mod badges;
mod bench;
mod commit_graph;
mod docs;
mod paths;
mod proc;
mod ribbon;
mod wiki;

/// The vendored `commit_graph` submodules reach the repository probe through
/// `crate::sample_check::git_repository_present`, so that path must exist at
/// the crate root. The function itself lives in [`commit_graph`].
use commit_graph as sample_check;

const USAGE: &str = "usage: cargo xtask <command>";

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);

    match args.next().as_deref() {
        Some("parity") if args.next().is_none() => run_parity(),
        Some("gen-assets") if args.next().is_none() => run_gen_assets(),
        Some("readme-stats") if args.next().is_none() => run_readme_stats(),
        Some("readme-badges") if args.next().is_none() => run_readme_badges(),
        Some("readme-ribbon") if args.next().is_none() => run_readme_ribbon(),
        Some("docs-check") if args.next().is_none() => run_docs_check(),
        Some("gen-wiki") => run_gen_wiki(args.collect()),
        Some("bench") => run_bench(args.collect()),
        Some("commit-graph") => run_commit_graph(args.collect()),
        Some(command) => {
            err_line(format_args!("{USAGE}"));
            err_line(format_args!("unknown command: {command}"));
            ExitCode::from(2)
        }
        None => {
            err_line(format_args!("{USAGE}"));
            ExitCode::from(2)
        }
    }
}

/// Write one line to standard error without the banned terminal macros.
fn err_line(args: std::fmt::Arguments<'_>) {
    let mut stderr = io::stderr().lock();
    let _ = stderr.write_fmt(args);
    let _ = stderr.write_all(b"\n");
}

/// Write one line to standard output without the banned terminal macros.
fn out_line(args: std::fmt::Arguments<'_>) {
    let mut stdout = io::stdout().lock();
    let _ = stdout.write_fmt(args);
    let _ = stdout.write_all(b"\n");
}

fn repo_root() -> Option<PathBuf> {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(Path::to_path_buf)
}

/// Route `cargo xtask bench [--quick]` to the performance task.
fn run_bench(rest: Vec<String>) -> ExitCode {
    let mut quick = false;
    for argument in rest {
        match argument.as_str() {
            "--quick" => quick = true,
            other => {
                err_line(format_args!("{USAGE}"));
                err_line(format_args!("unknown bench option: {other}"));
                return ExitCode::from(2);
            }
        }
    }

    let Some(root) = repo_root() else {
        err_line(format_args!("cannot locate the repository root"));
        return ExitCode::from(3);
    };
    bench::run(&root, quick)
}

/// The command-line shape of `cargo xtask commit-graph`. The flags come from
/// the vendored generator so its interface stays exactly as documented.
#[derive(clap::Parser)]
#[command(
    name = "cargo xtask commit-graph",
    about = "Generate the commit graph document and its SVG cards"
)]
struct CommitGraph {
    #[command(flatten)]
    args: commit_graph::CommitGraphArgs,
}

/// Route `cargo xtask commit-graph ...` to the vendored generator.
fn run_commit_graph(rest: Vec<String>) -> ExitCode {
    let argv = std::iter::once(String::from("cargo xtask commit-graph")).chain(rest);
    let parsed = match CommitGraph::try_parse_from(argv) {
        Ok(parsed) => parsed,
        Err(error) => {
            // `--help` and `--version` print on stdout; a usage error on stderr.
            let _ = error.print();
            return ExitCode::from(u8::try_from(error.exit_code()).unwrap_or(2));
        }
    };

    match commit_graph::cmd_commit_graph(parsed.args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            err_line(format_args!("commit-graph failed: {error:#}"));
            ExitCode::from(3)
        }
    }
}

/// Rewrite the generated statistics block in `README.md`.
fn run_readme_stats() -> ExitCode {
    run_readme_block("stats", docs::render_stats, docs::replace_stats)
}

/// Rewrite the generated badge block in `README.md`.
fn run_readme_badges() -> ExitCode {
    run_readme_block("badges", badges::render_badges, badges::replace_badges)
}

/// Write both ribbon cards and rewrite the generated ribbon block in `README.md`.
fn run_readme_ribbon() -> ExitCode {
    let Some(root) = repo_root() else {
        err_line(format_args!("cannot locate the repository root"));
        return ExitCode::from(3);
    };
    match ribbon::write(&root) {
        Ok(true) => {
            out_line(format_args!("README ribbon updated"));
            ExitCode::SUCCESS
        }
        Ok(false) => {
            out_line(format_args!("README ribbon is already current"));
            ExitCode::SUCCESS
        }
        Err(error) => {
            err_line(format_args!("cannot write the ribbon: {error:#}"));
            ExitCode::from(3)
        }
    }
}

/// Rewrite one generated block in `README.md` from a renderer and a replacer.
fn run_readme_block(
    what: &str,
    render: fn(&Path) -> anyhow::Result<String>,
    replace: fn(&str, &str) -> anyhow::Result<String>,
) -> ExitCode {
    let Some(root) = repo_root() else {
        err_line(format_args!("cannot locate the repository root"));
        return ExitCode::from(3);
    };

    let path = root.join("README.md");
    let readme = match fs::read_to_string(&path) {
        Ok(readme) => readme,
        Err(error) => {
            err_line(format_args!("cannot read {}: {error}", path.display()));
            return ExitCode::from(3);
        }
    };
    let body = match render(&root) {
        Ok(body) => body,
        Err(error) => {
            err_line(format_args!("cannot render the {what} block: {error:#}"));
            return ExitCode::from(3);
        }
    };
    let updated = match replace(&readme, &body) {
        Ok(updated) => updated,
        Err(error) => {
            err_line(format_args!("cannot update {}: {error:#}", path.display()));
            return ExitCode::from(3);
        }
    };

    if updated == readme {
        out_line(format_args!("README {what} are already current"));
        return ExitCode::SUCCESS;
    }
    if let Err(error) = fs::write(&path, updated) {
        err_line(format_args!("cannot write {}: {error}", path.display()));
        return ExitCode::from(3);
    }
    out_line(format_args!("README {what} updated"));
    ExitCode::SUCCESS
}

/// Check the README and documentation against the code and the project rules.
fn run_docs_check() -> ExitCode {
    let Some(root) = repo_root() else {
        err_line(format_args!("cannot locate the repository root"));
        return ExitCode::from(3);
    };

    let mut violations = match docs::check(&root) {
        Ok(report) => report.violations,
        Err(error) => {
            err_line(format_args!("docs-check failed: {error:#}"));
            return ExitCode::from(3);
        }
    };

    match commit_graph::check_docs(&root) {
        Ok(outcome) => {
            for warning in outcome.warnings {
                err_line(format_args!("docs-check: warning: {warning}"));
            }
            if let Some(note) = outcome.note {
                out_line(format_args!("docs-check: {note}"));
            }
            violations.extend(outcome.violations);
        }
        Err(error) => violations.push(format!("commit graph: {error:#}")),
    }

    match wiki::check(&root) {
        Ok(items) => violations.extend(items),
        Err(error) => violations.push(format!("wiki: {error:#}")),
    }

    if violations.is_empty() {
        out_line(format_args!("docs-check: ok"));
        ExitCode::SUCCESS
    } else {
        err_line(format_args!("docs-check: {} failure(s)", violations.len()));
        for violation in &violations {
            err_line(format_args!("  - {violation}"));
        }
        ExitCode::from(1)
    }
}

/// Generate the wiki pages, or check the sources when `--check` is given.
fn run_gen_wiki(rest: Vec<String>) -> ExitCode {
    let mut check = false;
    for argument in rest {
        match argument.as_str() {
            "--check" => check = true,
            other => {
                err_line(format_args!("{USAGE}"));
                err_line(format_args!("unknown gen-wiki option: {other}"));
                return ExitCode::from(2);
            }
        }
    }

    let Some(root) = repo_root() else {
        err_line(format_args!("cannot locate the repository root"));
        return ExitCode::from(3);
    };

    if check {
        match wiki::check(&root) {
            Ok(violations) if violations.is_empty() => {
                out_line(format_args!("gen-wiki --check: ok"));
                ExitCode::SUCCESS
            }
            Ok(violations) => {
                err_line(format_args!(
                    "gen-wiki --check: {} failure(s)",
                    violations.len()
                ));
                for violation in &violations {
                    err_line(format_args!("  - {violation}"));
                }
                ExitCode::from(1)
            }
            Err(error) => {
                err_line(format_args!("gen-wiki --check failed: {error:#}"));
                ExitCode::from(3)
            }
        }
    } else {
        match wiki::generate(&root) {
            Ok(paths) => {
                for path in paths {
                    out_line(format_args!("wrote {}", path.display()));
                }
                ExitCode::SUCCESS
            }
            Err(error) => {
                err_line(format_args!("gen-wiki failed: {error:#}"));
                ExitCode::from(3)
            }
        }
    }
}

fn run_gen_assets() -> ExitCode {
    let Some(root) = repo_root() else {
        err_line(format_args!("cannot locate the repository root"));
        return ExitCode::from(3);
    };

    let assets = root.join("target").join("assets");
    match generate_assets(&assets) {
        Ok(paths) => {
            for path in paths {
                out_line(format_args!("wrote {}", path.display()));
            }
            ExitCode::SUCCESS
        }
        Err(error) => {
            err_line(format_args!("gen-assets failed: {error}"));
            ExitCode::from(3)
        }
    }
}

/// Write the man page and four completion scripts below `assets`.
fn generate_assets(assets: &Path) -> io::Result<Vec<PathBuf>> {
    let man_dir = assets.join("man");
    let completion_dir = assets.join("completions");
    fs::create_dir_all(&man_dir)?;
    fs::create_dir_all(&completion_dir)?;

    let mut written = Vec::new();

    let man_path = man_dir.join("orion.1");
    let mut man = Vec::new();
    clap_mangen::Man::new(Cli::command()).render(&mut man)?;
    fs::write(&man_path, man)?;
    written.push(man_path);

    for (shell, file_name) in [
        (Shell::Bash, "orion.bash"),
        (Shell::Zsh, "orion.zsh"),
        (Shell::Fish, "orion.fish"),
        (Shell::PowerShell, "orion.ps1"),
    ] {
        let path = completion_dir.join(file_name);
        let mut file = fs::File::create(&path)?;
        clap_complete::generate(shell, &mut Cli::command(), "orion", &mut file);
        written.push(path);
    }

    Ok(written)
}

fn run_parity() -> ExitCode {
    let Some(root) = repo_root() else {
        err_line(format_args!("cannot locate the repository root"));
        return ExitCode::from(3);
    };

    let report_path = std::env::temp_dir().join(format!("orion-parity-{}.tsv", std::process::id()));

    let status = Command::new("cargo")
        .args([
            "nextest",
            "run",
            "-p",
            "orion-scan-core",
            "--test",
            "e2e_parity",
        ])
        .current_dir(&root)
        .env("ORION_PARITY_REPORT", &report_path)
        .status();

    let status = match status {
        Ok(status) => status,
        Err(error) => {
            err_line(format_args!("cannot run cargo nextest: {error}"));
            let _ = fs::remove_file(&report_path);
            return ExitCode::from(3);
        }
    };

    print_report(&report_path);
    let _ = fs::remove_file(&report_path);

    if status.success() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

fn print_report(path: &Path) {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) => {
            err_line(format_args!(
                "parity report was not produced at {}: {error}",
                path.display()
            ));
            return;
        }
    };

    let mut lines = text.lines().filter(|line| !line.trim().is_empty());
    let Some(header) = lines.next() else {
        err_line(format_args!("parity report at {} is empty", path.display()));
        return;
    };
    let header_cells: Vec<&str> = header.split('\t').collect();
    let rows: Vec<Vec<&str>> = lines
        .map(|line| line.split('\t').collect())
        .filter(|row: &Vec<&str>| row.len() == header_cells.len())
        .collect();

    let mut widths: Vec<usize> = header_cells.iter().map(|cell| cell.len()).collect();
    for row in &rows {
        for (index, cell) in row.iter().enumerate() {
            if let Some(width) = widths.get_mut(index) {
                *width = (*width).max(cell.len());
            }
        }
    }

    print_table_row(&header_cells, &widths);
    for row in &rows {
        print_table_row(row, &widths);
    }
}

fn print_table_row(cells: &[&str], widths: &[usize]) {
    let mut line = String::new();
    for (index, cell) in cells.iter().enumerate() {
        let width = widths.get(index).copied().unwrap_or(0);
        if index == 0 {
            let _ = write!(line, "{cell:<width$}");
        } else {
            let _ = write!(line, "{cell:>width$}");
        }
        if index + 1 < cells.len() {
            let _ = write!(line, "  ");
        }
    }
    out_line(format_args!("{line}"));
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::generate_assets;

    fn scratch_dir() -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |duration| duration.as_nanos());
        std::env::temp_dir().join(format!("orion-xtask-assets-{}-{nanos}", std::process::id()))
    }

    #[test]
    fn gen_assets_writes_non_empty_files() {
        let dir = scratch_dir();
        let paths = generate_assets(&dir).expect("generate assets");

        let names: Vec<String> = paths
            .iter()
            .filter_map(|path| path.file_name().and_then(|name| name.to_str()))
            .map(str::to_owned)
            .collect();
        for expected in [
            "orion.1",
            "orion.bash",
            "orion.zsh",
            "orion.fish",
            "orion.ps1",
        ] {
            assert!(
                names.iter().any(|name| name == expected),
                "missing {expected}"
            );
        }

        for path in &paths {
            let metadata = fs::metadata(path).expect("asset metadata");
            assert!(metadata.len() > 0, "{} is empty", path.display());
        }

        let _ = fs::remove_dir_all(&dir);
    }
}
