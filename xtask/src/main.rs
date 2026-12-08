//! Repository automation for Orion.

use std::fmt::Write as _;
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

const USAGE: &str = "usage: cargo xtask <command>";

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);

    match args.next().as_deref() {
        Some("parity") if args.next().is_none() => run_parity(),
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
