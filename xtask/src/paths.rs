//! Path labels that render with forward slashes on every operating system.

use std::path::{Component, Path};

/// Render `path` as text with `/` separators, relative to `root` when possible.
///
/// The root prefix is stripped when present. The remaining components are
/// joined with `/` using each component's lossy string value. `RootDir` and
/// `Prefix` components are skipped so a label never gains a drive letter or a
/// leading separator, which keeps violation messages and generated wiki output
/// identical across platforms.
pub(crate) fn slash_label(root: &Path, path: &Path) -> String {
    let relative = path.strip_prefix(root).unwrap_or(path);
    let mut label = String::new();
    for component in relative.components() {
        match component {
            Component::RootDir | Component::Prefix(_) => {}
            other => {
                if !label.is_empty() {
                    label.push('/');
                }
                label.push_str(&other.as_os_str().to_string_lossy());
            }
        }
    }
    label
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::slash_label;

    #[test]
    fn joins_relative_components_with_forward_slashes() {
        let root = PathBuf::from("root");
        let path = root.join("docs").join("media").join("tour.tape");
        assert_eq!(slash_label(&root, &path), "docs/media/tour.tape");
    }

    #[test]
    fn returns_paths_outside_the_root_without_panicking() {
        let root = PathBuf::from("root");
        let path = PathBuf::from("elsewhere").join("media").join("x.tape");
        assert_eq!(slash_label(&root, &path), "elsewhere/media/x.tape");
    }

    #[cfg(windows)]
    #[test]
    fn strips_the_windows_root_and_uses_forward_slashes() {
        let root = PathBuf::from(r"C:\repo");
        let path = root.join("docs").join("media").join("x.tape");
        assert_eq!(slash_label(&root, &path), "docs/media/x.tape");
    }
}
