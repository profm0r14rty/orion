//! `cargo xtask bench`: measured performance numbers for Orion.
//!
//! The task clones the pinned corpus into `target/bench-corpus`, builds the
//! release binary, times Orion and the legacy Python ECDAT with hyperfine and
//! writes two generated files:
//!
//! * `docs/PERFORMANCE.json` — the machine-readable source of truth.
//! * `docs/PERFORMANCE.md` — rendered from the JSON that was just written.
//!
//! Network access belongs to xtask only; the `orion` binary itself stays
//! offline.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use serde::{Deserialize, Serialize};

/// A corpus is a TOML table of `name = { url, rev }` entries.
#[derive(Debug, Deserialize)]
struct CorpusFile {
    #[serde(flatten)]
    repos: BTreeMap<String, CorpusEntry>,
}

/// One pinned repository in the benchmark corpus.
#[derive(Debug, Clone, Deserialize)]
struct CorpusEntry {
    url: String,
    rev: String,
}

/// Location of the legacy Python environment, when it can be measured.
struct LegacyEnv {
    ecdat: PathBuf,
    python_version: String,
}

/// Everything written to `docs/PERFORMANCE.json`.
#[derive(Debug, Serialize, Deserialize)]
struct PerformanceReport {
    schema_version: u32,
    generated_by: String,
    date: String,
    machine: Machine,
    orion: OrionBuild,
    benchmark: BenchmarkConfig,
    startup: Timing,
    legacy: LegacyStatus,
    repos: Vec<RepoReport>,
}

/// Fixed properties of the machine that produced the numbers.
#[derive(Debug, Serialize, Deserialize)]
struct Machine {
    cpu_model: String,
    physical_cores: u64,
    logical_cores: u64,
    ram_bytes: u64,
    ram_gib: f64,
    os: String,
    kernel: String,
    arch: String,
    rustc: String,
}

/// The exact Orion build that was measured.
#[derive(Debug, Serialize, Deserialize)]
struct OrionBuild {
    version: String,
    git_revision: String,
    git_dirty: bool,
    binary_path: String,
    binary_size_bytes: u64,
    binary_size_mib: f64,
}

/// How the measurements were taken.
#[derive(Debug, Serialize, Deserialize)]
struct BenchmarkConfig {
    tool: String,
    hyperfine_version: String,
    warmup_runs: u32,
    orion_runs: u32,
    legacy_runs: u32,
    scan_command: String,
    startup_command: String,
    rss_method: String,
    quick: bool,
}

/// One command's measured wall-clock time and peak memory.
#[derive(Debug, Serialize, Deserialize)]
struct Timing {
    command: String,
    runs: u32,
    warmup: u32,
    mean_ms: f64,
    stddev_ms: f64,
    median_ms: f64,
    min_ms: f64,
    max_ms: f64,
    peak_rss_bytes: u64,
    peak_rss_mib: f64,
}

/// Measurement status of the legacy Python scanner.
#[derive(Debug, Serialize, Deserialize)]
struct LegacyStatus {
    status: String,
    command: Option<String>,
    python: Option<String>,
    reason: Option<String>,
}

/// Results for one pinned repository.
#[derive(Debug, Serialize, Deserialize)]
struct RepoReport {
    name: String,
    url: String,
    rev: String,
    files_scanned: u64,
    orion: Timing,
    legacy: Option<Timing>,
    speedup_legacy_over_orion: Option<f64>,
}

/// Shape of the JSON that `orion scan --format json` writes.
#[derive(Debug, Deserialize)]
struct ScanJson {
    files_scanned: u64,
}

/// Shape of a hyperfine `--export-json` document (only the parts we use).
#[derive(Debug, Deserialize)]
struct HyperfineExport {
    results: Vec<HyperfineResult>,
}

#[derive(Debug, Deserialize)]
struct HyperfineResult {
    measurements: Vec<HyperfineMeasurement>,
    summary: HyperfineSummary,
}

#[derive(Debug, Deserialize)]
struct HyperfineMeasurement {
    memory_peak_resident: Option<HyperfineMetric>,
}

#[derive(Debug, Deserialize)]
struct HyperfineMetric {
    value: f64,
}

#[derive(Debug, Deserialize)]
struct HyperfineSummary {
    time_wall_clock: HyperfineStats,
    memory_peak_resident: Option<HyperfineStats>,
}

#[derive(Debug, Deserialize)]
struct HyperfineStats {
    mean: f64,
    stddev: f64,
    median: f64,
    min: f64,
    max: f64,
}

/// Run `cargo xtask bench [--quick]` and return the process exit code.
pub fn run(root: &Path, quick: bool) -> ExitCode {
    match execute(root, quick) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            crate::err_line(format_args!("bench failed: {message}"));
            ExitCode::from(3)
        }
    }
}

fn execute(root: &Path, quick: bool) -> Result<(), String> {
    let corpus = load_corpus(root)?;
    let hyperfine_version = hyperfine_version()?;
    let orion_runs = if quick { 3 } else { 10 };
    let legacy_runs = 3;
    let warmup = 2;

    crate::err_line(format_args!("building release binary"));
    build_release(root)?;
    let binary = root.join("target").join("release").join("orion");
    if !binary.is_file() {
        return Err(format!("release binary not found at {}", binary.display()));
    }
    let binary_size = fs::metadata(&binary)
        .map_err(|error| format!("cannot stat {}: {error}", binary.display()))?
        .len();
    let orion_version = command_stdout(&binary, &["version"], root)?
        .split_whitespace()
        .nth(1)
        .unwrap_or("unknown")
        .to_owned();

    let legacy = legacy_environment(root);
    let mut legacy_status = LegacyStatus {
        status: "skipped".to_owned(),
        command: None,
        python: None,
        reason: None,
    };
    if let Some(env) = &legacy {
        legacy_status.status = "measured".to_owned();
        legacy_status.python = Some(env.python_version.clone());
    } else {
        legacy_status.reason = Some(skip_reason(root));
    }

    let mut repos = Vec::new();
    for (name, entry) in &corpus.repos {
        crate::err_line(format_args!(
            "preparing corpus repository '{name}' at {}",
            entry.rev
        ));
        let repo = ensure_repo(root, name, entry)?;

        crate::err_line(format_args!("counting files in '{name}'"));
        let files_scanned = count_files(&binary, &repo)?;

        crate::err_line(format_args!("timing orion on '{name}'"));
        let orion_command = format!(
            "{} scan {} --format json -q",
            shell_quote(&binary.to_string_lossy()),
            shell_quote(&repo.to_string_lossy())
        );
        let export = root.join("target").join(format!("bench-{name}-orion.json"));
        let orion = measure(
            root,
            &orion_command,
            &binary,
            &["scan", &repo.to_string_lossy(), "--format", "json", "-q"],
            warmup,
            orion_runs,
            &export,
        )?;

        let legacy_timing = match &legacy {
            Some(env) => {
                crate::err_line(format_args!("timing legacy ECDAT on '{name}'"));
                let command = format!(
                    "{} scan {}",
                    shell_quote(&env.ecdat.to_string_lossy()),
                    shell_quote(&repo.to_string_lossy())
                );
                let export = root
                    .join("target")
                    .join(format!("bench-{name}-legacy.json"));
                let cwd = root.join("target").join("bench-legacy-cwd").join(name);
                if cwd.exists() {
                    fs::remove_dir_all(&cwd)
                        .map_err(|error| format!("cannot clear {}: {error}", cwd.display()))?;
                }
                fs::create_dir_all(&cwd)
                    .map_err(|error| format!("cannot create {}: {error}", cwd.display()))?;
                let timing = measure(
                    &cwd,
                    &command,
                    &env.ecdat,
                    &["scan", &repo.to_string_lossy()],
                    warmup,
                    legacy_runs,
                    &export,
                )?;
                if legacy_status.command.is_none() {
                    legacy_status.command = Some(command.clone());
                }
                Some(timing)
            }
            None => None,
        };

        let speedup = legacy_timing
            .as_ref()
            .map(|legacy| round2(legacy.mean_ms / orion.mean_ms));

        repos.push(RepoReport {
            name: name.clone(),
            url: entry.url.clone(),
            rev: entry.rev.clone(),
            files_scanned,
            orion,
            legacy: legacy_timing,
            speedup_legacy_over_orion: speedup,
        });
    }

    repos.sort_by_key(|repo| repo.files_scanned);

    crate::err_line(format_args!("timing startup"));
    let startup_command = format!("{} version", shell_quote(&binary.to_string_lossy()));
    let startup_export = root.join("target").join("bench-startup.json");
    let startup = measure(
        root,
        &startup_command,
        &binary,
        &["version"],
        warmup,
        orion_runs,
        &startup_export,
    )?;

    let (physical_cores, logical_cores, ram_bytes) = machine_cores_and_ram();
    let rustc = command_stdout(Path::new("rustc"), &["--version"], root)?;
    let kernel = read_first_line(Path::new("/proc/sys/kernel/osrelease"))
        .unwrap_or_else(|| "unknown".to_owned());
    let cpu_model = cpu_model().unwrap_or_else(|| "unknown".to_owned());
    let os = os_name().unwrap_or_else(|| std::env::consts::OS.to_owned());
    let date = command_stdout(Path::new("date"), &["+%Y-%m-%d"], root)?;
    let git_revision = command_stdout(Path::new("git"), &["rev-parse", "HEAD"], root)?;
    let git_dirty = git_dirty(root);

    let report = PerformanceReport {
        schema_version: 1,
        generated_by: "cargo xtask bench".to_owned(),
        date,
        machine: Machine {
            cpu_model,
            physical_cores,
            logical_cores,
            ram_bytes,
            ram_gib: round1(bytes_to_gib(ram_bytes)),
            os,
            kernel,
            arch: std::env::consts::ARCH.to_owned(),
            rustc,
        },
        orion: OrionBuild {
            version: orion_version,
            git_revision,
            git_dirty,
            binary_path: "target/release/orion".to_owned(),
            binary_size_bytes: binary_size,
            binary_size_mib: round2(bytes_to_mib(binary_size)),
        },
        benchmark: BenchmarkConfig {
            tool: "hyperfine".to_owned(),
            hyperfine_version,
            warmup_runs: warmup,
            orion_runs,
            legacy_runs,
            scan_command: "orion scan <repo> --format json -q".to_owned(),
            startup_command: "orion version".to_owned(),
            rss_method: rss_method(),
            quick,
        },
        startup,
        legacy: legacy_status,
        repos,
    };

    let json_path = root.join("docs").join("PERFORMANCE.json");
    let markdown_path = root.join("docs").join("PERFORMANCE.md");
    let json = serde_json::to_string_pretty(&report)
        .map_err(|error| format!("cannot serialise the report: {error}"))?;
    fs::write(&json_path, format!("{json}\n"))
        .map_err(|error| format!("cannot write {}: {error}", json_path.display()))?;

    // Render the markdown from the file that was just written, never from the
    // in-memory report, so the two artefacts cannot drift apart.
    let written = fs::read_to_string(&json_path)
        .map_err(|error| format!("cannot read {}: {error}", json_path.display()))?;
    let parsed: PerformanceReport = serde_json::from_str(&written)
        .map_err(|error| format!("cannot parse {}: {error}", json_path.display()))?;
    let markdown = render_markdown(&parsed);
    fs::write(&markdown_path, markdown)
        .map_err(|error| format!("cannot write {}: {error}", markdown_path.display()))?;

    crate::out_line(format_args!("wrote {}", json_path.display()));
    crate::out_line(format_args!("wrote {}", markdown_path.display()));
    Ok(())
}

fn load_corpus(root: &Path) -> Result<CorpusFile, String> {
    let path = root.join("bench").join("corpus.toml");
    let text = fs::read_to_string(&path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    let corpus: CorpusFile = toml::from_str(&text)
        .map_err(|error| format!("cannot parse {}: {error}", path.display()))?;
    if corpus.repos.is_empty() {
        return Err(format!("{} contains no repositories", path.display()));
    }
    Ok(corpus)
}

fn build_release(root: &Path) -> Result<(), String> {
    let status = Command::new("cargo")
        .args(["build", "--release", "-p", "orion-scan", "--bin", "orion"])
        .current_dir(root)
        .status()
        .map_err(|error| format!("cannot run cargo: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("cargo build --release failed with {status}"))
    }
}

fn hyperfine_version() -> Result<String, String> {
    let output = Command::new("hyperfine")
        .arg("--version")
        .output()
        .map_err(|error| format!("hyperfine is required but could not be run: {error}"))?;
    if !output.status.success() {
        return Err(format!("hyperfine --version failed with {}", output.status));
    }
    let text = String::from_utf8_lossy(&output.stdout);
    Ok(text
        .split_whitespace()
        .nth(1)
        .unwrap_or("unknown")
        .to_owned())
}

/// Clone `entry` into `target/bench-corpus/<name>` at its pinned revision.
fn ensure_repo(root: &Path, name: &str, entry: &CorpusEntry) -> Result<PathBuf, String> {
    let dir = root.join("target").join("bench-corpus").join(name);
    if dir.join(".git").is_dir() {
        if let Ok(head) = git_head(&dir)
            && head == entry.rev
        {
            return Ok(dir);
        }
        fs::remove_dir_all(&dir)
            .map_err(|error| format!("cannot remove {}: {error}", dir.display()))?;
    } else if dir.exists() {
        fs::remove_dir_all(&dir)
            .map_err(|error| format!("cannot remove {}: {error}", dir.display()))?;
    }
    if let Some(parent) = dir.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
    }

    run_checked(
        Path::new("git"),
        &[
            "clone",
            "--quiet",
            "--depth",
            "1",
            &entry.url,
            &dir.to_string_lossy(),
        ],
        root,
    )?;
    run_checked(
        Path::new("git"),
        &[
            "-C",
            &dir.to_string_lossy(),
            "fetch",
            "--quiet",
            "--depth",
            "1",
            "origin",
            &entry.rev,
        ],
        root,
    )?;
    run_checked(
        Path::new("git"),
        &[
            "-C",
            &dir.to_string_lossy(),
            "checkout",
            "--quiet",
            &entry.rev,
        ],
        root,
    )?;

    let head = git_head(&dir)?;
    if head == entry.rev {
        Ok(dir)
    } else {
        Err(format!(
            "{} checked out {head}, expected {}",
            dir.display(),
            entry.rev
        ))
    }
}

fn git_head(dir: &Path) -> Result<String, String> {
    command_stdout(Path::new("git"), &["rev-parse", "HEAD"], dir)
}

fn count_files(binary: &Path, repo: &Path) -> Result<u64, String> {
    let output = Command::new(binary)
        .args(["scan"])
        .arg(repo)
        .args(["--format", "json", "-q"])
        .output()
        .map_err(|error| format!("cannot run {}: {error}", binary.display()))?;
    if !output.status.success() {
        return Err(format!(
            "orion scan failed for {} with {}",
            repo.display(),
            output.status
        ));
    }
    let report: ScanJson = serde_json::from_slice(&output.stdout)
        .map_err(|error| format!("cannot parse orion JSON output: {error}"))?;
    Ok(report.files_scanned)
}

/// Time `command` with hyperfine and read the exported JSON.
#[allow(clippy::too_many_arguments)]
fn measure(
    workdir: &Path,
    command_label: &str,
    program: &Path,
    args: &[&str],
    warmup: u32,
    runs: u32,
    export: &Path,
) -> Result<Timing, String> {
    // Exercise the command once directly so a broken invocation is reported
    // with the program's own exit status rather than a hyperfine failure.
    let probe = Command::new(program)
        .args(args)
        .current_dir(workdir)
        .output()
        .map_err(|error| format!("cannot run {}: {error}", program.display()))?;
    if !probe.status.success() {
        return Err(format!(
            "{} exited with {} before benchmarking",
            program.display(),
            probe.status
        ));
    }

    let status = Command::new("hyperfine")
        .args(["--warmup", &warmup.to_string()])
        .args(["--runs", &runs.to_string()])
        .args(["--style", "basic"])
        .arg("--export-json")
        .arg(export)
        .arg(command_label)
        .current_dir(workdir)
        .status()
        .map_err(|error| format!("cannot run hyperfine: {error}"))?;
    if !status.success() {
        return Err(format!(
            "hyperfine failed for '{command_label}' with {status}"
        ));
    }

    let text = fs::read_to_string(export)
        .map_err(|error| format!("cannot read {}: {error}", export.display()))?;
    let parsed: HyperfineExport = serde_json::from_str(&text)
        .map_err(|error| format!("cannot parse {}: {error}", export.display()))?;
    let result = parsed
        .results
        .first()
        .ok_or_else(|| format!("{} contains no results", export.display()))?;
    let stats = &result.summary.time_wall_clock;
    let hyperfine_peak = result
        .summary
        .memory_peak_resident
        .as_ref()
        .map(|stats| stats.max)
        .or_else(|| {
            result
                .measurements
                .iter()
                .filter_map(|m| m.memory_peak_resident.as_ref())
                .map(|m| m.value)
                .reduce(f64::max)
        })
        .unwrap_or(0.0)
        .max(0.0);
    let peak_bytes =
        gnu_time_peak_rss(workdir, program, args).map_or(hyperfine_peak, |bytes| bytes as f64);

    Ok(Timing {
        command: command_label.to_owned(),
        runs,
        warmup,
        mean_ms: round3(stats.mean * 1000.0),
        stddev_ms: round3(stats.stddev * 1000.0),
        median_ms: round3(stats.median * 1000.0),
        min_ms: round3(stats.min * 1000.0),
        max_ms: round3(stats.max * 1000.0),
        peak_rss_bytes: peak_bytes.round() as u64,
        peak_rss_mib: round1(bytes_to_mib(peak_bytes.round() as u64)),
    })
}

fn gnu_time_path() -> Option<PathBuf> {
    let path = Path::new("/usr/bin/time");
    path.is_file().then(|| path.to_path_buf())
}

fn rss_method() -> String {
    if gnu_time_path().is_some() {
        "GNU /usr/bin/time -v (Maximum resident set size)".to_owned()
    } else {
        "hyperfine memory_peak_resident (getrusage RUSAGE_CHILDREN); \
         GNU /usr/bin/time is not installed on this machine"
            .to_owned()
    }
}

/// Peak RSS from one extra run under GNU time, when it is installed.
fn gnu_time_peak_rss(workdir: &Path, program: &Path, args: &[&str]) -> Option<u64> {
    let time = gnu_time_path()?;
    let output = Command::new(&time)
        .arg("-v")
        .arg("--")
        .arg(program)
        .args(args)
        .current_dir(workdir)
        .env("LC_ALL", "C")
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    stderr.lines().find_map(|line| {
        let rest = line
            .trim()
            .strip_prefix("Maximum resident set size (kbytes):")?;
        rest.trim()
            .parse::<u64>()
            .ok()
            .map(|kib| kib.saturating_mul(1024))
    })
}

fn legacy_environment(root: &Path) -> Option<LegacyEnv> {
    let legacy = root.join("legacy");
    let venv = root.join("test_virt_env");
    if !legacy.is_dir() || !venv.is_dir() {
        return None;
    }
    let ecdat = venv.join("bin").join("ecdat");
    if !ecdat.is_file() {
        return None;
    }
    let python = venv.join("bin").join("python");
    let python_version = command_stdout(&python, &["--version"], root).ok()?;
    Some(LegacyEnv {
        ecdat,
        python_version,
    })
}

fn skip_reason(root: &Path) -> String {
    if !root.join("legacy").is_dir() {
        return "legacy/ directory is missing".to_owned();
    }
    if !root.join("test_virt_env").is_dir() {
        return "test_virt_env/ directory is missing".to_owned();
    }
    "test_virt_env/bin/ecdat is missing".to_owned()
}

fn run_checked(program: &Path, args: &[&str], cwd: &Path) -> Result<(), String> {
    let output = Command::new(program)
        .args(args)
        .current_dir(cwd)
        .output()
        .map_err(|error| format!("cannot run {}: {error}", program.display()))?;
    if output.status.success() {
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        Err(format!(
            "{} {} failed with {}: {}",
            program.display(),
            args.join(" "),
            output.status,
            stderr.trim()
        ))
    }
}

fn command_stdout(program: &Path, args: &[&str], cwd: &Path) -> Result<String, String> {
    let output = Command::new(program)
        .args(args)
        .current_dir(cwd)
        .output()
        .map_err(|error| format!("cannot run {}: {error}", program.display()))?;
    if !output.status.success() {
        return Err(format!(
            "{} {} failed with {}",
            program.display(),
            args.join(" "),
            output.status
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

fn machine_cores_and_ram() -> (u64, u64, u64) {
    let logical = std::thread::available_parallelism()
        .map(|count| count.get() as u64)
        .unwrap_or(0);
    let cpuinfo = fs::read_to_string("/proc/cpuinfo").unwrap_or_default();
    let physical = cpuinfo
        .lines()
        .find_map(|line| {
            let (key, value) = line.split_once(':')?;
            if key.trim() == "cpu cores" {
                value.trim().parse::<u64>().ok()
            } else {
                None
            }
        })
        .filter(|cores| *cores > 0)
        .unwrap_or(logical);
    let ram_bytes = fs::read_to_string("/proc/meminfo")
        .ok()
        .and_then(|text| {
            text.lines().find_map(|line| {
                let rest = line.strip_prefix("MemTotal:")?;
                let kib = rest.split_whitespace().next()?.parse::<u64>().ok()?;
                Some(kib.saturating_mul(1024))
            })
        })
        .unwrap_or(0);
    (physical, logical, ram_bytes)
}

fn cpu_model() -> Option<String> {
    let text = fs::read_to_string("/proc/cpuinfo").ok()?;
    text.lines().find_map(|line| {
        let (key, value) = line.split_once(':')?;
        if key.trim() == "model name" {
            Some(value.trim().to_owned())
        } else {
            None
        }
    })
}

fn os_name() -> Option<String> {
    let text = fs::read_to_string("/etc/os-release").ok()?;
    text.lines().find_map(|line| {
        let value = line.strip_prefix("PRETTY_NAME=")?;
        Some(value.trim_matches('"').to_owned())
    })
}

fn read_first_line(path: &Path) -> Option<String> {
    let text = fs::read_to_string(path).ok()?;
    text.lines().next().map(|line| line.trim().to_owned())
}

fn git_dirty(root: &Path) -> bool {
    Command::new("git")
        .args(["status", "--porcelain", "--untracked-files=no"])
        .current_dir(root)
        .output()
        .map(|output| !output.stdout.is_empty())
        .unwrap_or(false)
}

fn bytes_to_mib(bytes: u64) -> f64 {
    bytes as f64 / (1024.0 * 1024.0)
}

fn bytes_to_gib(bytes: u64) -> f64 {
    bytes as f64 / (1024.0 * 1024.0 * 1024.0)
}

fn round1(value: f64) -> f64 {
    (value * 10.0).round() / 10.0
}

fn round2(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

fn round3(value: f64) -> f64 {
    (value * 1000.0).round() / 1000.0
}

/// Quote one argument for hyperfine's shell-word splitting.
fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

/// Render the performance page from the committed `docs/PERFORMANCE.json`.
///
/// The wiki directive uses the same renderer as `cargo xtask bench`, so the
/// page cannot drift from the machine-readable report.
///
/// # Errors
///
/// Returns an error when the report is missing, cannot be read or is not a
/// valid performance report.
pub(crate) fn render_markdown_from_json(root: &Path) -> Result<String, String> {
    let path = root.join("docs").join("PERFORMANCE.json");
    let text = fs::read_to_string(&path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    let report: PerformanceReport = serde_json::from_str(&text).map_err(|error| {
        format!(
            "{} is not a valid performance report: {error}",
            path.display()
        )
    })?;
    Ok(render_markdown(&report))
}

/// Render `docs/PERFORMANCE.md` from the parsed JSON report.
fn render_markdown(report: &PerformanceReport) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "# Orion performance");
    let _ = writeln!(out);
    let _ = writeln!(
        out,
        "Generated by `{}`. The machine-readable source is \
         [`PERFORMANCE.json`](PERFORMANCE.json); this page is rendered from it.",
        report.generated_by
    );
    let _ = writeln!(out);
    let _ = writeln!(out, "## Machine");
    let _ = writeln!(out);
    let _ = writeln!(out, "| Property | Value |");
    let _ = writeln!(out, "| --- | --- |");
    let _ = writeln!(out, "| CPU | {} |", report.machine.cpu_model);
    let _ = writeln!(
        out,
        "| Cores (physical / logical) | {} / {} |",
        report.machine.physical_cores, report.machine.logical_cores
    );
    let _ = writeln!(out, "| RAM | {} GiB |", report.machine.ram_gib);
    let _ = writeln!(out, "| OS | {} |", report.machine.os);
    let _ = writeln!(out, "| Kernel | {} |", report.machine.kernel);
    let _ = writeln!(out, "| Architecture | {} |", report.machine.arch);
    let _ = writeln!(out, "| rustc | {} |", report.machine.rustc);
    let _ = writeln!(out, "| Orion revision | `{}` |", report.orion.git_revision);
    let _ = writeln!(out, "| Orion version | {} |", report.orion.version);
    let _ = writeln!(out, "| Date | {} |", report.date);
    let _ = writeln!(out);

    let _ = writeln!(out, "## Method");
    let _ = writeln!(out);
    let _ = writeln!(
        out,
        "- Benchmark tool: {} {}.",
        report.benchmark.tool, report.benchmark.hyperfine_version
    );
    let _ = writeln!(
        out,
        "- Warmup: {} runs per command.",
        report.benchmark.warmup_runs
    );
    let _ = writeln!(
        out,
        "- Orion: {} measured runs per command.",
        report.benchmark.orion_runs
    );
    let _ = writeln!(
        out,
        "- Legacy ECDAT: {} measured runs per command.",
        report.benchmark.legacy_runs
    );
    let _ = writeln!(out, "- Scan command: `{}`.", report.benchmark.scan_command);
    let _ = writeln!(
        out,
        "- Startup command: `{}`.",
        report.benchmark.startup_command
    );
    let _ = writeln!(out, "- Peak RSS: {}.", report.benchmark.rss_method);
    let _ = writeln!(
        out,
        "- Release binary: {} MiB ({} bytes).",
        report.orion.binary_size_mib, report.orion.binary_size_bytes
    );
    match &report.legacy.reason {
        Some(reason) => {
            let _ = writeln!(
                out,
                "- Legacy ECDAT: {} ({}).",
                report.legacy.status, reason
            );
        }
        None => {
            let _ = writeln!(out, "- Legacy ECDAT: {}.", report.legacy.status);
        }
    }
    if let Some(python) = &report.legacy.python {
        let _ = writeln!(out, "- Legacy Python: {python}.");
    }
    let _ = writeln!(out);

    let _ = writeln!(out, "## Corpus results");
    let _ = writeln!(out);
    let _ = writeln!(
        out,
        "| Repository | Pinned revision | Files | Orion mean (ms) | Orion stddev (ms) \
         | Peak RSS (MiB) | Legacy mean (ms) | Speedup |"
    );
    let _ = writeln!(
        out,
        "| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |"
    );
    for repo in &report.repos {
        let legacy_mean = repo.legacy.as_ref().map_or_else(
            || "not measured".to_owned(),
            |timing| format!("{}", timing.mean_ms),
        );
        let speedup = repo.speedup_legacy_over_orion.map_or_else(
            || "not measured".to_owned(),
            |value| format!("{value}\u{00d7}"),
        );
        let _ = writeln!(
            out,
            "| {} | `{}` | {} | {} | {} | {} | {} | {} |",
            repo.name,
            repo.rev,
            repo.files_scanned,
            repo.orion.mean_ms,
            repo.orion.stddev_ms,
            repo.orion.peak_rss_mib,
            legacy_mean,
            speedup
        );
    }
    let _ = writeln!(out);

    let _ = writeln!(out, "## Startup");
    let _ = writeln!(out);
    let _ = writeln!(
        out,
        "| Command | Runs | Mean (ms) | Stddev (ms) | Median (ms) | Min (ms) | Max (ms) |"
    );
    let _ = writeln!(out, "| --- | ---: | ---: | ---: | ---: | ---: | ---: |");
    let _ = writeln!(
        out,
        "| `{}` | {} | {} | {} | {} | {} | {} |",
        report.benchmark.startup_command,
        report.startup.runs,
        report.startup.mean_ms,
        report.startup.stddev_ms,
        report.startup.median_ms,
        report.startup.min_ms,
        report.startup.max_ms
    );
    let _ = writeln!(out);

    let _ = writeln!(out, "## Honest limits");
    let _ = writeln!(out);
    let _ = writeln!(
        out,
        "These numbers come from a single machine in an ordinary desktop session. \
         Wall-clock time moves with CPU frequency scaling, thermal throttling, \
         background load and page-cache state; warmup runs reduce that variance but \
         cannot remove it. Peak RSS is the largest resident set observed across the \
         measured runs and includes the benchmark harness's own fork image, so very \
         small processes read slightly high. The legacy ECDAT figures use its \
         default settings and write its JSON artefacts to a scratch directory. The \
         corpus pins immutable commits, so the revisions and file counts are \
         reproducible, but a different machine or compiler will produce different \
         timings. Treat the speedup column as a direction, not a guarantee."
    );
    let _ = writeln!(out);
    out
}

#[cfg(test)]
mod tests {
    use super::{
        CorpusFile, PerformanceReport, render_markdown, round1, round2, round3, shell_quote,
    };

    #[test]
    fn corpus_tables_parse() {
        let text = r#"
[small]
url = "https://example.test/small.git"
rev = "0123456789abcdef0123456789abcdef01234567"

[large]
url = "https://example.test/large.git"
rev = "89abcdef0123456789abcdef0123456789abcdef"
"#;
        let corpus: CorpusFile = toml::from_str(text).expect("parse corpus");
        assert_eq!(corpus.repos.len(), 2);
        let small = corpus.repos.get("small").expect("small");
        assert_eq!(small.url, "https://example.test/small.git");
    }

    #[test]
    fn markdown_uses_json_values() {
        let json = serde_json::json!({
            "schema_version": 1,
            "generated_by": "cargo xtask bench",
            "date": "2026-12-08",
            "machine": {
                "cpu_model": "Test CPU",
                "physical_cores": 2,
                "logical_cores": 4,
                "ram_bytes": 8589934592_u64,
                "ram_gib": 8.0,
                "os": "Test OS",
                "kernel": "test-kernel",
                "arch": "x86_64",
                "rustc": "rustc test"
            },
            "orion": {
                "version": "0.1.0-dev",
                "git_revision": "deadbeef",
                "git_dirty": false,
                "binary_path": "target/release/orion",
                "binary_size_bytes": 1048576_u64,
                "binary_size_mib": 1.0
            },
            "benchmark": {
                "tool": "hyperfine",
                "hyperfine_version": "2.0.0",
                "warmup_runs": 2,
                "orion_runs": 3,
                "legacy_runs": 3,
                "scan_command": "orion scan <repo> --format json -q",
                "startup_command": "orion version",
                "rss_method": "test method",
                "quick": true
            },
            "startup": {
                "command": "orion version",
                "runs": 3,
                "warmup": 2,
                "mean_ms": 1.234,
                "stddev_ms": 0.1,
                "median_ms": 1.2,
                "min_ms": 1.1,
                "max_ms": 1.4,
                "peak_rss_bytes": 1048576_u64,
                "peak_rss_mib": 1.0
            },
            "legacy": {
                "status": "skipped",
                "command": null,
                "python": null,
                "reason": "test reason"
            },
            "repos": [{
                "name": "small",
                "url": "https://example.test/small.git",
                "rev": "0123456789abcdef0123456789abcdef01234567",
                "files_scanned": 42,
                "orion": {
                    "command": "orion scan repo",
                    "runs": 3,
                    "warmup": 2,
                    "mean_ms": 123.456,
                    "stddev_ms": 4.5,
                    "median_ms": 120.0,
                    "min_ms": 118.0,
                    "max_ms": 130.0,
                    "peak_rss_bytes": 52428800_u64,
                    "peak_rss_mib": 50.0
                },
                "legacy": null,
                "speedup_legacy_over_orion": null
            }]
        });
        let report: PerformanceReport = serde_json::from_value(json).expect("parse report");
        let markdown = render_markdown(&report);
        assert!(markdown.contains("| RAM | 8 GiB |"));
        assert!(markdown.contains("| 42 | 123.456 |"));
        assert!(markdown.contains("| 50 |"));
        assert!(markdown.contains("not measured"));
        assert!(markdown.contains("test reason"));
    }

    #[test]
    fn rounding_is_stable() {
        assert_eq!(round1(1.25), 1.3);
        assert_eq!(round2(1.234), 1.23);
        assert_eq!(round3(1.2344), 1.234);
    }

    #[test]
    fn shell_quote_handles_spaces_and_quotes() {
        assert_eq!(shell_quote("/tmp/a b"), "'/tmp/a b'");
        assert_eq!(shell_quote("/tmp/a'b"), "'/tmp/a'\\''b'");
    }
}
