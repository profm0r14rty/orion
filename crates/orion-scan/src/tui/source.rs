//! Bounded, root-confined source context for the finding detail pane.
//!
//! The paths and file contents this module touches are attacker-controlled:
//! a scanned repository can contain symlinks, `..` components and arbitrary
//! bytes. [`read_context`] therefore canonicalises both the scan root and the
//! joined file path, rejects any path that resolves outside the root, and only
//! then reads a bounded prefix of the file. Decoding is lossy, so invalid UTF-8
//! can never panic, and the returned lines are plain data; the renderer is
//! responsible for making control characters visible.

use std::fmt;
use std::fs::File;
use std::io::Read;
use std::path::{Component, Path};

/// Maximum number of bytes read from the start of a source file.
pub const MAX_SOURCE_BYTES: u64 = 1024 * 1024;

/// The lines shown either side of a finding unless a caller asks otherwise.
pub const DEFAULT_RADIUS: u32 = 3;

/// The one message shown when source context cannot be displayed.
pub const UNAVAILABLE: &str =
    "source not available (the target may be a URL scan or the file changed)";

/// Why source context could not be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceError {
    /// The path contains a parent component or resolves outside the scan root.
    OutsideRoot,
    /// The file no longer exists.
    Missing,
    /// The file exists but could not be read (permissions, a directory, …).
    Unreadable,
}

impl SourceError {
    /// The user-facing explanation, identical for every variant.
    #[must_use]
    pub const fn message(self) -> &'static str {
        UNAVAILABLE
    }
}

impl fmt::Display for SourceError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.message())
    }
}

impl std::error::Error for SourceError {}

/// One decoded source line inside the requested window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeLine {
    /// One-based line number in the original file.
    pub number: u32,
    /// The line with tabs expanded to four spaces and CR removed.
    pub text: String,
    /// Whether this is the finding's own line.
    pub is_finding: bool,
}

/// Read up to [`MAX_SOURCE_BYTES`] of `rel_path` and return the window of
/// `radius` lines either side of `line`.
///
/// Any `..`, root or drive/UNC prefix component, and any absolute path, is
/// rejected before the filesystem is touched. The scan root and the joined
/// path are then canonicalised and the result must start with the canonical
/// root, which also catches a symlink that escapes. CR LF and LF both delimit
/// lines, tabs become four spaces, and invalid UTF-8 is replaced rather than
/// failing the read.
///
/// # Errors
///
/// Returns [`SourceError::OutsideRoot`] for a path that escapes the root,
/// [`SourceError::Missing`] when the file does not exist, and
/// [`SourceError::Unreadable`] for any other I/O failure.
pub fn read_context(
    root: &Path,
    rel_path: &str,
    line: u32,
    radius: u32,
) -> Result<Vec<CodeLine>, SourceError> {
    let relative = Path::new(rel_path);
    if is_rooted(relative) {
        return Err(SourceError::OutsideRoot);
    }

    let root = root.canonicalize().map_err(|error| classify(&error))?;
    let path = root
        .join(relative)
        .canonicalize()
        .map_err(|error| classify(&error))?;
    if !path.starts_with(&root) {
        return Err(SourceError::OutsideRoot);
    }

    let mut file = File::open(&path).map_err(|error| classify(&error))?;
    let mut bytes = Vec::new();
    file.by_ref()
        .take(MAX_SOURCE_BYTES)
        .read_to_end(&mut bytes)
        .map_err(|error| classify(&error))?;

    let text = String::from_utf8_lossy(&bytes);
    Ok(window(&text, line, radius))
}

/// Whether `path` is absolute or carries any component that can point outside
/// a scan root: a parent, a root, or a drive/UNC prefix.
///
/// This is a purely lexical check so it works the same on every platform,
/// including a Windows target reading a path written with forward slashes.
fn is_rooted(path: &Path) -> bool {
    path.is_absolute()
        || path.components().any(|component| {
            matches!(
                component,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        })
}

/// Map an I/O error onto the typed source error.
fn classify(error: &std::io::Error) -> SourceError {
    if error.kind() == std::io::ErrorKind::NotFound {
        SourceError::Missing
    } else {
        SourceError::Unreadable
    }
}

/// Extract the window around `line` from decoded file text.
fn window(text: &str, line: u32, radius: u32) -> Vec<CodeLine> {
    let mut raw: Vec<&str> = text.split('\n').collect();
    // A trailing newline does not create an extra line in the file.
    if text.ends_with('\n') {
        raw.pop();
    }

    let target = line.max(1);
    let start = target.saturating_sub(radius).max(1);
    let end = target.saturating_add(radius);
    let mut lines = Vec::new();
    for (index, raw_line) in raw.iter().enumerate() {
        let number = u32::try_from(index + 1).unwrap_or(u32::MAX);
        if number < start {
            continue;
        }
        if number > end {
            break;
        }
        let raw_line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        lines.push(CodeLine {
            number,
            text: expand_tabs(raw_line),
            is_finding: number == target,
        });
    }
    lines
}

/// Replace every tab with four spaces.
fn expand_tabs(text: &str) -> String {
    if !text.contains('\t') {
        return text.to_owned();
    }
    let mut expanded = String::with_capacity(text.len());
    for character in text.chars() {
        if character == '\t' {
            expanded.push_str("    ");
        } else {
            expanded.push(character);
        }
    }
    expanded
}

#[cfg(test)]
mod tui_detail_source {
    use std::fs;

    use super::{
        DEFAULT_RADIUS, MAX_SOURCE_BYTES, SourceError, UNAVAILABLE, expand_tabs, read_context,
    };

    #[test]
    fn tabs_and_crlf_are_normalised() {
        let directory = tempfile::tempdir().expect("temp dir");
        fs::write(directory.path().join("sample.py"), "a\tb\r\nc\r\n").expect("write source");

        let window =
            read_context(directory.path(), "sample.py", 1, DEFAULT_RADIUS).expect("read context");
        assert_eq!(window[0].text, "a    b");
        assert_eq!(window[1].text, "c");
        assert_eq!(window[0].number, 1);
        assert!(window[0].is_finding);
        assert_eq!(expand_tabs("\tx\t"), "    x    ");
    }

    #[test]
    fn window_is_centred_on_the_finding_and_clipped_to_the_file() {
        let directory = tempfile::tempdir().expect("temp dir");
        let body: String = (1..=10).map(|n| format!("line{n}\n")).collect();
        fs::write(directory.path().join("window.py"), body).expect("write source");

        let window = read_context(directory.path(), "window.py", 5, 2).expect("read context");
        let numbers: Vec<u32> = window.iter().map(|line| line.number).collect();
        assert_eq!(numbers, vec![3, 4, 5, 6, 7]);
        assert_eq!(window.iter().position(|line| line.is_finding), Some(2));

        let tail = read_context(directory.path(), "window.py", 10, 5).expect("read tail");
        assert_eq!(tail.last().map(|line| line.number), Some(10));
    }

    #[test]
    fn tui_detail_source_rejects_a_symlink_escape() {
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;

            let root = tempfile::tempdir().expect("root");
            let outside = tempfile::tempdir().expect("outside");
            fs::write(outside.path().join("secret.py"), "secret\n").expect("write outside");
            symlink(
                outside.path().join("secret.py"),
                root.path().join("link.py"),
            )
            .expect("symlink");

            let error = read_context(root.path(), "link.py", 1, 3).expect_err("escape rejected");
            assert_eq!(error, SourceError::OutsideRoot);
        }
        #[cfg(not(unix))]
        {
            // The production target is Unix; this keeps the test list portable.
            let root = tempfile::tempdir().expect("root");
            assert_eq!(
                read_context(root.path(), "missing.py", 1, 3).expect_err("missing"),
                SourceError::Missing
            );
        }
    }

    #[test]
    fn tui_detail_source_rejects_parent_components() {
        let directory = tempfile::tempdir().expect("temp dir");
        fs::create_dir_all(directory.path().join("nested")).expect("nested dir");
        fs::write(directory.path().join("inside.py"), "x\n").expect("write inside");

        // A parent component is rejected before any filesystem resolution,
        // even when the path would happen to resolve back inside the root.
        for path in ["../inside.py", "nested/../inside.py"] {
            let error = read_context(directory.path(), path, 1, 3).expect_err("path rejected");
            assert_eq!(error, SourceError::OutsideRoot, "{path}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn tui_detail_source_rejects_an_absolute_unix_path() {
        let directory = tempfile::tempdir().expect("temp dir");
        // Rooted but not under the scan root: rejected lexically, so the error
        // is OutsideRoot rather than Missing even though the file may exist.
        for path in ["/etc/passwd", "/", "//etc//passwd"] {
            let error = read_context(directory.path(), path, 1, 3).expect_err("path rejected");
            assert_eq!(error, SourceError::OutsideRoot, "{path}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn tui_detail_source_rejects_windows_rooted_paths() {
        let directory = tempfile::tempdir().expect("temp dir");
        // A drive-rooted path, a drive-relative path (prefix but no root), and a
        // UNC path: all are OutsideRoot before any filesystem call. A drive path
        // joined to a Windows root would otherwise become C:/etc/passwd, fail to
        // canonicalise and be reported as Missing.
        for path in [
            r"C:\Windows\System32\drivers\etc\hosts",
            r"C:etc\passwd",
            r"\\server\share\passwd",
        ] {
            let error = read_context(directory.path(), path, 1, 3).expect_err("path rejected");
            assert_eq!(error, SourceError::OutsideRoot, "{path}");
        }
    }

    #[test]
    fn tui_detail_source_reads_a_nested_relative_path() {
        let directory = tempfile::tempdir().expect("temp dir");
        fs::create_dir_all(directory.path().join("nested")).expect("nested dir");
        fs::write(directory.path().join("nested/inside.py"), "print(1)\n").expect("write inside");

        let window =
            read_context(directory.path(), "nested/inside.py", 1, 3).expect("read nested file");
        assert_eq!(window.len(), 1);
        assert_eq!(window[0].text, "print(1)");
        assert!(window[0].is_finding);
    }

    #[test]
    fn tui_detail_source_missing_file_is_typed_and_has_the_message() {
        let directory = tempfile::tempdir().expect("temp dir");
        let error = read_context(directory.path(), "gone.py", 1, 3).expect_err("missing");
        assert_eq!(error, SourceError::Missing);
        assert_eq!(error.message(), UNAVAILABLE);
        assert_eq!(error.to_string(), UNAVAILABLE);
        assert_eq!(
            UNAVAILABLE,
            "source not available (the target may be a URL scan or the file changed)"
        );
    }

    #[test]
    fn tui_detail_source_binary_bytes_do_not_panic() {
        let directory = tempfile::tempdir().expect("temp dir");
        let bytes = [0xff, 0xfe, 0x00, 0x1b, 0x5b, 0x33, 0x31, 0x6d, 0x80, b'\n'];
        fs::write(directory.path().join("binary.bin"), bytes).expect("write binary");

        let window =
            read_context(directory.path(), "binary.bin", 1, 3).expect("lossy decoding never fails");
        assert!(!window.is_empty());
        assert!(
            window[0].text.contains('\u{fffd}'),
            "invalid UTF-8 must become a replacement character: {:?}",
            window[0].text
        );
    }

    #[test]
    fn tui_detail_source_reads_at_most_one_mebibyte() {
        let directory = tempfile::tempdir().expect("temp dir");
        let long = "A".repeat((MAX_SOURCE_BYTES as usize) * 2);
        fs::write(directory.path().join("big.py"), long).expect("write big file");

        let window = read_context(directory.path(), "big.py", 1, 3).expect("read big file");
        assert_eq!(window.len(), 1);
        assert_eq!(window[0].text.len() as u64, MAX_SOURCE_BYTES);
    }
}
