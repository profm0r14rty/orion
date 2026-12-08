//! Deterministic, safe discovery of scannable files.
//!
//! [`walk`] lists regular files below a root while respecting ignore files,
//! refusing to follow symlinks, and skipping binaries, oversized files and
//! unreadable entries. It never returns an error for an individual file: those
//! are recorded as counts in [`WalkReport`] instead.

use std::ffi::OsStr;
use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

use ignore::WalkBuilder;

use crate::certs::is_certificate_extension;
use crate::error::{OrionError, Result};
use crate::lang::Language;

/// Default maximum size of a scannable file: 2 MiB, matching the legacy
/// ECDAT [`_MAX_FILE_SIZE`] constant.
pub const DEFAULT_MAX_FILE_SIZE: u64 = 2 * 1024 * 1024;

/// Number of leading bytes inspected for binary content and shebangs.
const BINARY_CHECK_BYTES: u64 = 8192;

/// Directory names never descended into.
///
/// Copied verbatim from `legacy/ecdat_core/ingestion.py::_SKIP_DIRS` so Orion
/// and the Python scanner see the same source tree.
const SKIP_DIRS: &[&str] = &[
    ".git",
    ".hg",
    ".svn",
    "node_modules",
    "venv",
    ".venv",
    "__pycache__",
    "dist",
    "build",
    "target",
    ".next",
    ".tox",
    ".nox",
    ".mypy_cache",
    ".pytest_cache",
    ".ruff_cache",
    ".idea",
    ".vscode",
    "site-packages",
    ".nuxt",
];

/// Optional limits for a directory walk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WalkOptions {
    /// Files strictly larger than this many bytes are skipped.
    pub max_file_size: u64,
}

impl WalkOptions {
    /// Options using [`DEFAULT_MAX_FILE_SIZE`].
    #[must_use]
    pub const fn new() -> Self {
        Self {
            max_file_size: DEFAULT_MAX_FILE_SIZE,
        }
    }

    /// Override the maximum file size.
    #[must_use]
    pub const fn with_max_file_size(mut self, max_file_size: u64) -> Self {
        self.max_file_size = max_file_size;
        self
    }
}

impl Default for WalkOptions {
    fn default() -> Self {
        Self::new()
    }
}

/// One regular file discovered by [`walk`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileEntry {
    /// Scan-root-relative path using forward slashes.
    pub rel_path: String,
    /// Absolute path to the file.
    pub abs_path: PathBuf,
    /// Detected source language, or `None` when the file is unsupported.
    pub language: Option<Language>,
    /// File size in bytes.
    pub size: u64,
}

/// Result of a walk: the sorted entries plus skip counters.
///
/// Only files are counted as skipped. Unreadable paths and walk errors are
/// recorded in `skipped_unreadable` rather than aborting the walk.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WalkReport {
    /// Scannable files, sorted by [`FileEntry::rel_path`].
    pub files: Vec<FileEntry>,
    /// Files skipped because their leading bytes looked binary.
    pub skipped_binary: usize,
    /// Files skipped because they exceeded [`WalkOptions::max_file_size`].
    pub skipped_large: usize,
    /// Files that could not be read or inspected.
    pub skipped_unreadable: usize,
}

/// List the files below `root` without following symlinks.
///
/// `root` may be a directory or a single file. A single-file root yields at
/// most one entry whose relative path is the file's name.
///
/// # Errors
///
/// Returns [`OrionError::Io`] when `root` cannot be inspected, and
/// [`OrionError::InvalidInput`] when it is neither a regular file nor a
/// directory. Problems with files inside the tree never produce an error; they
/// are counted in [`WalkReport`] instead.
pub fn walk(root: &Path, options: &WalkOptions) -> Result<WalkReport> {
    let metadata = fs::metadata(root).map_err(|error| OrionError::io(root, error))?;
    let root = fs::canonicalize(root).map_err(|error| OrionError::io(root, error))?;

    if metadata.is_file() {
        return Ok(walk_single_file(&root, options));
    }
    if !metadata.is_dir() {
        return Err(OrionError::InvalidInput(format!(
            "scan root is neither a file nor a directory: {}",
            root.display()
        )));
    }

    walk_directory(&root, options)
}

fn walk_single_file(path: &Path, options: &WalkOptions) -> WalkReport {
    let mut report = WalkReport::default();
    let Some((language, size)) = inspect_file(path, options, &mut report) else {
        return report;
    };

    let rel_path = path.file_name().map_or_else(
        || normalized_path(path),
        |name| normalized_path(Path::new(name)),
    );
    report.files.push(FileEntry {
        rel_path,
        abs_path: path.to_path_buf(),
        language,
        size,
    });
    report
}

fn walk_directory(root: &Path, options: &WalkOptions) -> Result<WalkReport> {
    let mut report = WalkReport::default();

    let mut builder = WalkBuilder::new(root);
    builder
        // Hidden files are scannable; `.git` (and friends) is pruned by name.
        .hidden(false)
        .ignore(true)
        .git_ignore(true)
        // Never consult the user's global gitignore or ignore files above the
        // scan root: the walk must depend only on the tree being scanned.
        .git_global(false)
        .parents(false)
        .require_git(false)
        .follow_links(false)
        .add_custom_ignore_filename(".orionignore")
        .filter_entry(|entry| entry.depth() == 0 || !is_skip_dir(entry.file_name()));

    for result in builder.build() {
        let Ok(entry) = result else {
            report.skipped_unreadable += 1;
            continue;
        };

        if entry.depth() == 0 {
            continue;
        }

        let Some(file_type) = entry.file_type() else {
            continue;
        };
        if !file_type.is_file() || file_type.is_symlink() {
            continue;
        }

        let path = entry.path();
        let Some((language, size)) = inspect_file(path, options, &mut report) else {
            continue;
        };

        report.files.push(FileEntry {
            rel_path: relative_path(root, path),
            abs_path: path.to_path_buf(),
            language,
            size,
        });
    }

    report.files.sort_by(|left, right| {
        left.rel_path
            .cmp(&right.rel_path)
            .then_with(|| left.abs_path.cmp(&right.abs_path))
    });

    Ok(report)
}

/// Inspect one regular file and return its language and size.
///
/// Increments the appropriate skip counter and returns `None` when the file is
/// too large, binary or unreadable.
fn inspect_file(
    path: &Path,
    options: &WalkOptions,
    report: &mut WalkReport,
) -> Option<(Option<Language>, u64)> {
    let Ok(metadata) = fs::metadata(path) else {
        report.skipped_unreadable += 1;
        return None;
    };
    if !metadata.is_file() {
        return None;
    }

    let size = metadata.len();
    if size > options.max_file_size {
        report.skipped_large += 1;
        return None;
    }

    let Ok(file) = fs::File::open(path) else {
        report.skipped_unreadable += 1;
        return None;
    };

    let mut prefix = Vec::new();
    if (&file)
        .take(BINARY_CHECK_BYTES)
        .read_to_end(&mut prefix)
        .is_err()
    {
        report.skipped_unreadable += 1;
        return None;
    }

    // DER certificates and PKCS#12 bundles are binary by nature. Pass files
    // whose extension can hold them to the scanners so they can be parsed as
    // bytes instead of being dropped by the text heuristic.
    if is_binary(&prefix) && !is_certificate_extension(path) {
        report.skipped_binary += 1;
        return None;
    }

    Some((detect_language(path, &prefix), size))
}

/// The legacy binary heuristic: a NUL byte, or invalid UTF-8 whose lossy
/// decoding is at least 10% replacement characters. This preserves otherwise
/// valid text files that contain a lone stray byte.
fn is_binary(prefix: &[u8]) -> bool {
    if prefix.contains(&0) {
        return true;
    }
    if std::str::from_utf8(prefix).is_ok() {
        return false;
    }

    let repaired = String::from_utf8_lossy(prefix);
    let replacements = repaired
        .chars()
        .filter(|character| *character == '\u{FFFD}')
        .count();
    replacements * 10 >= repaired.chars().count()
}

fn detect_language(path: &Path, prefix: &[u8]) -> Option<Language> {
    if let Some(language) = Language::from_config_path(path) {
        return Some(language);
    }
    if let Some(language) = Language::from_extension(path) {
        return Some(language);
    }
    if path.extension().is_none() {
        Language::from_shebang(prefix)
    } else {
        None
    }
}

fn is_skip_dir(name: &OsStr) -> bool {
    name.to_str().is_some_and(|name| SKIP_DIRS.contains(&name))
}

/// Render `path` relative to `root` using forward slashes.
fn relative_path(root: &Path, path: &Path) -> String {
    let relative = path.strip_prefix(root).unwrap_or(path);
    normalized_path(relative)
}

fn normalized_path(path: &Path) -> String {
    let mut parts = Vec::new();
    for component in path.components() {
        match component {
            Component::Normal(part) => parts.push(part.to_string_lossy().into_owned()),
            Component::CurDir => {}
            Component::ParentDir => parts.push("..".to_owned()),
            Component::RootDir | Component::Prefix(_) => {}
        }
    }
    parts.join("/")
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{WalkOptions, walk};

    fn write(path: &Path, contents: &[u8]) {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("create parent directory");
        }
        std::fs::write(path, contents).expect("write fixture file");
    }

    fn rel_paths(report: &super::WalkReport) -> Vec<&str> {
        report
            .files
            .iter()
            .map(|entry| entry.rel_path.as_str())
            .collect()
    }

    #[test]
    fn gitignore_is_respected_without_a_git_repository() {
        let directory = tempfile::tempdir().expect("temp dir");
        let root = directory.path();
        write(&root.join(".gitignore"), b"ignored.py\n");
        write(&root.join("keep.py"), b"print('keep')\n");
        write(&root.join("ignored.py"), b"print('ignored')\n");

        let report = walk(root, &WalkOptions::default()).expect("walk root");

        assert!(rel_paths(&report).contains(&"keep.py"));
        assert!(!rel_paths(&report).contains(&"ignored.py"));
    }

    #[test]
    fn orionignore_is_respected() {
        let directory = tempfile::tempdir().expect("temp dir");
        let root = directory.path();
        write(&root.join(".orionignore"), b"secret.py\n");
        write(&root.join("public.py"), b"print('public')\n");
        write(&root.join("secret.py"), b"print('secret')\n");

        let report = walk(root, &WalkOptions::default()).expect("walk root");

        assert!(rel_paths(&report).contains(&"public.py"));
        assert!(!rel_paths(&report).contains(&"secret.py"));
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_outside_the_root_are_not_followed() {
        let outside = tempfile::tempdir().expect("outside dir");
        write(&outside.path().join("outside.py"), b"print('outside')\n");

        let directory = tempfile::tempdir().expect("temp dir");
        let root = directory.path();
        write(&root.join("inside.py"), b"print('inside')\n");
        std::os::unix::fs::symlink(outside.path().join("outside.py"), root.join("linked.py"))
            .expect("create symlink");

        let report = walk(root, &WalkOptions::default()).expect("walk root");

        assert!(rel_paths(&report).contains(&"inside.py"));
        assert!(!rel_paths(&report).contains(&"linked.py"));
    }

    #[test]
    fn binary_files_are_skipped() {
        let directory = tempfile::tempdir().expect("temp dir");
        write(&directory.path().join("binary.py"), b"\x00\x01\x02");

        let report = walk(directory.path(), &WalkOptions::default()).expect("walk root");

        assert_eq!(report.skipped_binary, 1);
        assert!(report.files.is_empty());
    }

    #[test]
    fn binary_certificate_files_are_passed_to_scanners() {
        let directory = tempfile::tempdir().expect("temp dir");
        let root = directory.path();
        write(&root.join("cert.der"), b"\x30\x00\x00\x00\x01");
        write(&root.join("notes.bin"), b"\x30\x00\x00\x00\x01");

        let report = walk(root, &WalkOptions::default()).expect("walk root");

        assert_eq!(rel_paths(&report), vec!["cert.der"]);
        assert_eq!(report.skipped_binary, 1);
    }

    #[test]
    fn oversized_files_are_skipped() {
        let directory = tempfile::tempdir().expect("temp dir");
        write(&directory.path().join("large.py"), b"0123456789");

        let options = WalkOptions::default().with_max_file_size(4);
        let report = walk(directory.path(), &options).expect("walk root");

        assert_eq!(report.skipped_large, 1);
        assert!(report.files.is_empty());
    }

    #[test]
    fn ordering_is_identical_across_runs() {
        let directory = tempfile::tempdir().expect("temp dir");
        let root = directory.path();
        write(&root.join("z.py"), b"z\n");
        write(&root.join("a.py"), b"a\n");
        write(&root.join("sub/b.py"), b"b\n");
        write(&root.join("sub/a.py"), b"a\n");

        let first = walk(root, &WalkOptions::default()).expect("first walk");
        let second = walk(root, &WalkOptions::default()).expect("second walk");
        let third = walk(root, &WalkOptions::default()).expect("third walk");

        assert_eq!(
            rel_paths(&first),
            vec!["a.py", "sub/a.py", "sub/b.py", "z.py"]
        );
        assert_eq!(first, second);
        assert_eq!(second, third);
    }

    #[test]
    fn a_file_root_scans_just_that_file() {
        let directory = tempfile::tempdir().expect("temp dir");
        let file = directory.path().join("only.py");
        write(&file, b"print('only')\n");

        let report = walk(&file, &WalkOptions::default()).expect("walk file");

        assert_eq!(report.files.len(), 1);
        let entry = &report.files[0];
        assert_eq!(entry.rel_path, "only.py");
        assert_eq!(entry.abs_path, file.canonicalize().expect("canonical file"));
        assert_eq!(entry.language, Some(super::Language::Python));
        assert_eq!(entry.size, 14);
    }

    #[test]
    fn relative_paths_use_forward_slashes() {
        let directory = tempfile::tempdir().expect("temp dir");
        write(&directory.path().join("a/b/c.py"), b"print('nested')\n");

        let report = walk(directory.path(), &WalkOptions::default()).expect("walk root");

        assert_eq!(rel_paths(&report), vec!["a/b/c.py"]);
        assert!(!report.files[0].rel_path.contains('\\'));
    }

    #[test]
    fn hidden_files_are_included_but_dot_git_is_not_descended() {
        let directory = tempfile::tempdir().expect("temp dir");
        let root = directory.path();
        write(&root.join(".hidden.py"), b"print('hidden')\n");
        write(&root.join(".git/config"), b"[core]\n");
        write(&root.join(".git/hooks/pre-commit.py"), b"print('hook')\n");

        let report = walk(root, &WalkOptions::default()).expect("walk root");
        let paths = rel_paths(&report);

        assert!(paths.contains(&".hidden.py"));
        assert!(!paths.iter().any(|path| path.starts_with(".git/")));
    }
}
