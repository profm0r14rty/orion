//! The `workflow-triggers` documentation rule.
//!
//! GitHub Actions silently skips the `release` event when the release was
//! created with `GITHUB_TOKEN` (which is what `cargo-dist` does), so a
//! workflow that waits for `release: published` never runs. The supported
//! chain is `workflow_run` on the release workflow. This check scans each
//! `.github/workflows/*.yml` file line by line, without a YAML parser, and
//! reports both mistakes:
//!
//! * any workflow other than `release.yml` that lists a `release:` trigger;
//! * a `workflow_run` `workflows:` entry that does not match the `name:` of
//!   another workflow file.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::paths::slash_label;

/// The only workflow allowed to name the `release` event.
const RELEASE_WORKFLOW: &str = "release.yml";

/// Check every workflow trigger under `.github/workflows/*.yml`.
pub(crate) fn check(root: &Path, violations: &mut Vec<String>) {
    let directory = root.join(".github").join("workflows");
    let entries = match fs::read_dir(&directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return,
        Err(error) => {
            violations.push(format!(
                "{}: cannot read directory: {error}",
                slash_label(root, &directory)
            ));
            return;
        }
    };

    let mut paths = Vec::new();
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => {
                violations.push(format!(
                    "{}: cannot read a directory entry: {error}",
                    slash_label(root, &directory)
                ));
                continue;
            }
        };
        let path = entry.path();
        if path.is_file() && path.extension().is_some_and(|extension| extension == "yml") {
            paths.push(path);
        }
    }
    paths.sort();

    let mut workflows = Vec::new();
    let mut names: BTreeMap<String, Vec<PathBuf>> = BTreeMap::new();
    for path in paths {
        let label = slash_label(root, &path);
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) => {
                violations.push(format!("{label}: cannot read: {error}"));
                continue;
            }
        };
        if let Some(name) = workflow_name(&text) {
            names.entry(name).or_default().push(path.clone());
        }
        workflows.push((path, label, text));
    }

    for (path, label, text) in &workflows {
        check_one(path, label, text, &names, violations);
    }
}

/// Check one workflow file against both trigger rules.
fn check_one(
    path: &Path,
    label: &str,
    text: &str,
    names: &BTreeMap<String, Vec<PathBuf>>,
    violations: &mut Vec<String>,
) {
    let Some(block) = on_block(text) else {
        return;
    };
    let base = block
        .iter()
        .map(|(_, line)| indentation(line))
        .min()
        .unwrap_or(0);

    let mut index = 0;
    while index < block.len() {
        let (line_number, line) = block[index];
        if indentation(line) != base {
            index += 1;
            continue;
        }

        let content = line.trim_start();
        let key = content.split_once(':').map_or("", |(key, _)| key.trim());
        let key = unquote(key);

        let mut end = index + 1;
        while end < block.len() && indentation(block[end].1) > base {
            end += 1;
        }

        if key == "release" && path.file_name().is_none_or(|name| name != RELEASE_WORKFLOW) {
            violations.push(format!(
                "{label}:{line_number}: uses the release event, which does not fire for releases created with GITHUB_TOKEN; chain with workflow_run instead"
            ));
        }

        if key == "workflow_run" {
            for (target_line, target) in workflow_run_targets(&block[index + 1..end]) {
                let found = names
                    .get(&target)
                    .is_some_and(|paths| paths.iter().any(|candidate| candidate != path));
                if !found {
                    violations.push(format!(
                        "{label}:{target_line}: workflow_run references missing workflow `{target}`; no other workflow file is named `{target}`"
                    ));
                }
            }
        }

        index = end;
    }
}

/// The lines of the top-level `on:` block, with 1-based line numbers.
///
/// Blank lines and comments are skipped. The block ends at the next
/// unindented key. A file without an `on:` key yields `None`.
fn on_block(text: &str) -> Option<Vec<(usize, &str)>> {
    let lines: Vec<&str> = text.lines().collect();
    let start = lines.iter().position(|line| is_on_key(line))?;

    let mut block = Vec::new();
    for (index, line) in lines.iter().enumerate().skip(start + 1) {
        if line.trim().is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        if !line.starts_with([' ', '\t']) {
            break;
        }
        block.push((index + 1, *line));
    }
    Some(block)
}

/// Whether `line` is an unindented `on:` key.
fn is_on_key(line: &str) -> bool {
    if line.starts_with([' ', '\t']) {
        return false;
    }
    let Some((key, _)) = line.split_once(':') else {
        return false;
    };
    unquote(key.trim()) == "on"
}

/// The `workflow_run` `workflows:` entries, with the line that names each one.
fn workflow_run_targets(lines: &[(usize, &str)]) -> Vec<(usize, String)> {
    let mut targets = Vec::new();
    for (index, (line_number, line)) in lines.iter().enumerate() {
        let content = line.trim_start();
        let Some((key, value)) = content.split_once(':') else {
            continue;
        };
        if unquote(key.trim()) != "workflows" {
            continue;
        }

        let value = inline_value(value);
        if value.is_empty() {
            let base = indentation(line);
            for (child_line, child) in lines.iter().skip(index + 1) {
                let child_indent = indentation(child);
                if child_indent <= base {
                    break;
                }
                let item = child.trim_start();
                if let Some(item) = item.strip_prefix('-') {
                    let name = unquote(inline_value(item));
                    if !name.is_empty() {
                        targets.push((*child_line, name));
                    }
                }
            }
        } else {
            let list = value
                .strip_prefix('[')
                .and_then(|value| value.strip_suffix(']'))
                .unwrap_or(value);
            for item in list.split(',') {
                let name = unquote(item);
                if !name.is_empty() {
                    targets.push((*line_number, name));
                }
            }
        }
    }
    targets
}

/// The top-level `name:` value, unquoted.
fn workflow_name(text: &str) -> Option<String> {
    for line in text.lines() {
        if line.starts_with([' ', '\t']) {
            continue;
        }
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        if unquote(key.trim()) != "name" {
            continue;
        }
        let name = unquote(inline_value(value));
        if !name.is_empty() {
            return Some(name);
        }
    }
    None
}

/// The number of leading spaces or tabs on a line.
fn indentation(line: &str) -> usize {
    line.chars()
        .take_while(|character| *character == ' ' || *character == '\t')
        .count()
}

/// Drop a trailing ` # comment` and surrounding whitespace from a YAML scalar.
fn inline_value(value: &str) -> &str {
    value
        .split_once(" #")
        .map_or(value, |(value, _)| value)
        .trim()
}

/// Strip matching single or double quotes from a YAML scalar.
fn unquote(value: &str) -> String {
    let value = value.trim();
    let value = value
        .strip_prefix('"')
        .and_then(|value| value.strip_suffix('"'))
        .or_else(|| {
            value
                .strip_prefix('\'')
                .and_then(|value| value.strip_suffix('\''))
        })
        .unwrap_or(value);
    value.trim().to_owned()
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::check;

    struct Fixture {
        root: PathBuf,
    }

    impl Fixture {
        fn new(name: &str, workflows: &[(&str, &str)]) -> Self {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |duration| duration.as_nanos());
            let root = std::env::temp_dir().join(format!(
                "orion-workflow-triggers-{name}-{}-{nanos}",
                std::process::id()
            ));
            let directory = root.join(".github").join("workflows");
            fs::create_dir_all(&directory).expect("create workflows directory");
            for (file, text) in workflows {
                fs::write(directory.join(file), text).expect("write workflow");
            }
            Self { root }
        }

        fn violations(&self) -> Vec<String> {
            let mut violations = Vec::new();
            check(&self.root, &mut violations);
            violations
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn a_passing_fixture_has_no_violations() {
        let fixture = Fixture::new(
            "pass",
            &[
                (
                    "release.yml",
                    "name: Release\non:\n  release:\n    types: [published]\n",
                ),
                (
                    "docker.yml",
                    "name: Docker\non:\n  workflow_run:\n    workflows: [\"Release\"]\n    types: [completed]\n",
                ),
            ],
        );

        assert_eq!(fixture.violations(), Vec::<String>::new());
    }

    #[test]
    fn a_release_trigger_outside_release_yml_is_reported() {
        let fixture = Fixture::new(
            "release-trigger",
            &[(
                "docker.yml",
                "name: Docker\non:\n  release:\n    types: [published]\n",
            )],
        );

        let violations = fixture.violations();
        assert_eq!(violations.len(), 1, "{violations:#?}");
        assert!(
            violations[0].contains(
                "uses the release event, which does not fire for releases created with GITHUB_TOKEN; chain with workflow_run instead"
            ),
            "{violations:#?}"
        );
        assert!(violations[0].contains("docker.yml"), "{violations:#?}");
    }

    #[test]
    fn a_workflow_run_target_must_name_another_workflow() {
        let fixture = Fixture::new(
            "missing-target",
            &[
                ("release.yml", "name: Release\non:\n  push:\n"),
                (
                    "docker.yml",
                    "name: Docker\non:\n  workflow_run:\n    workflows: [\"Releasee\"]\n",
                ),
            ],
        );

        let violations = fixture.violations();
        assert_eq!(violations.len(), 1, "{violations:#?}");
        assert!(violations[0].contains("Releasee"), "{violations:#?}");
        assert!(
            violations[0].contains("missing workflow"),
            "{violations:#?}"
        );
    }
}
