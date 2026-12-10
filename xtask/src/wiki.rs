//! Wiki page generation and validation.
//!
//! `cargo xtask gen-wiki` expands the directives in every `docs/wiki/*.md`
//! source page and writes the finished pages to `target/wiki/`.
//! `cargo xtask gen-wiki --check` renders the same pages in memory and reports
//! unresolved directives, broken page links, missing images, stale sidebar
//! entries, invalid `orion` examples, banned phrases and oversized pages.
//!
//! Rendering is deterministic: the source pages are read in path order, the
//! generated text carries no timestamp and every directive is a pure function
//! of the repository. Two runs over unchanged inputs produce identical bytes.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use clap::CommandFactory as _;
use orion_scan::cli::Cli;
use orion_scan_core::{Rule, RuleSet};

use crate::docs;
use crate::proc;

/// Source page directory, relative to the repository root.
const SOURCE_DIR: &str = "docs/wiki";
/// Generated page directory, relative to the repository root.
const OUTPUT_DIR: &str = "target/wiki";
/// Maximum number of lines inside one `{{run: ...}}` block.
pub(crate) const MAX_RUN_LINES: usize = 60;
/// Maximum size of one rendered page.
pub(crate) const MAX_PAGE_BYTES: usize = 500 * 1024;
/// Deadline for one `{{run: ...}}` command.
const RUN_TIMEOUT: Duration = Duration::from_secs(20);
/// Deadline for the release build that `{{run: ...}}` may need.
const BUILD_TIMEOUT: Duration = Duration::from_secs(600);
/// Repository and artifact names in generated asset URLs.
const RAW_REPOSITORY: &str = "https://raw.githubusercontent.com/profm0r14rty/orion";

/// The exit-code table that `{{cli-reference}}` appends.
const EXIT_CODE_TABLE: &str = "### Exit codes

| Exit code | Meaning |
| ---: | --- |
| `0` | Success, and no finding at or above `--fail-on` when it is set. |
| `1` | At least one finding at or above `--fail-on`. |
| `2` | Usage or validation error. |
| `3` | Scan, runtime or unexpected error. |
| `130` | Interrupted with `Ctrl-C`. |";

/// Everything a page renderer needs, loaded once per command.
struct WikiContext {
    root: PathBuf,
    binary: PathBuf,
    version: String,
    asset_ref: String,
    readme: String,
    keymap_source: String,
    rules: RuleSet,
    subcommands: Vec<Vec<String>>,
}

impl WikiContext {
    fn load(root: &Path) -> Result<Self> {
        Ok(Self {
            root: root.to_path_buf(),
            binary: root
                .join("target/release")
                .join(format!("orion{}", std::env::consts::EXE_SUFFIX)),
            version: workspace_version(root)?,
            asset_ref: read_asset_ref(root)?,
            readme: fs::read_to_string(root.join("README.md")).context("cannot read README.md")?,
            keymap_source: fs::read_to_string(root.join("crates/orion-scan/src/tui/keymap.rs"))
                .context("cannot read crates/orion-scan/src/tui/keymap.rs")?,
            rules: RuleSet::embedded().map_err(|error| anyhow::anyhow!("{error}"))?,
            subcommands: cli_subcommands(),
        })
    }
}

/// Render every source page into `target/wiki/`, returning the written paths.
pub(crate) fn generate(root: &Path) -> Result<Vec<PathBuf>> {
    let pages = read_pages(root)?;
    let context = WikiContext::load(root)?;
    let output_dir = root.join(OUTPUT_DIR);
    if output_dir.exists() {
        fs::remove_dir_all(&output_dir)
            .with_context(|| format!("cannot clear {}", output_dir.display()))?;
    }
    fs::create_dir_all(&output_dir)
        .with_context(|| format!("cannot create {}", output_dir.display()))?;

    let mut written = Vec::new();
    for (path, source) in pages {
        let label = relative_label(root, &path);
        let rendered =
            render_text(&context, &source).with_context(|| format!("cannot render {label}"))?;
        let name = path
            .file_name()
            .ok_or_else(|| anyhow::anyhow!("{} has no file name", path.display()))?;
        let destination = output_dir.join(name);
        fs::write(&destination, rendered)
            .with_context(|| format!("cannot write {}", destination.display()))?;
        written.push(destination);
    }
    Ok(written)
}

/// Check every source page and return one message per violation.
pub(crate) fn check(root: &Path) -> Result<Vec<String>> {
    let pages = read_pages(root)?;
    if pages.is_empty() {
        return Ok(Vec::new());
    }

    let context = WikiContext::load(root)?;
    let page_names: BTreeSet<String> = pages
        .iter()
        .filter_map(|(path, _)| path.file_stem().and_then(|stem| stem.to_str()))
        .map(str::to_owned)
        .collect();
    let help = docs::HelpIndex::from_cli();
    let mut violations = Vec::new();

    for (path, source) in &pages {
        let label = relative_label(root, path);
        let rendered = match render_text(&context, source) {
            Ok(rendered) => rendered,
            Err(error) => {
                violations.push(format!("{label}: {error:#}"));
                source.clone()
            }
        };

        if rendered.len() > MAX_PAGE_BYTES {
            violations.push(format!(
                "{label}: page is {} bytes; the limit is {MAX_PAGE_BYTES}",
                rendered.len()
            ));
        }
        docs::check_banned_phrases(&label, &rendered, &mut violations);
        docs::check_commands(&label, &rendered, &help, &mut violations);
        check_links(root, path, &label, &rendered, &page_names, &mut violations);
        check_images(root, path, &label, source, &mut violations);
        check_assets(root, &label, source, &mut violations);
    }
    check_sidebar(&pages, &mut violations);

    Ok(violations)
}

/// Expand every directive in `text`.
fn render_text(context: &WikiContext, text: &str) -> Result<String> {
    let mut rendered = String::with_capacity(text.len());
    for raw in text.split_inclusive('\n') {
        let (line, ending) = split_ending(raw);
        let trimmed = line.trim();
        if trimmed.starts_with("{{") && trimmed.ends_with("}}") {
            let inner = trimmed[2..trimmed.len() - 2].trim();
            rendered.push_str(&render_directive(context, inner)?);
        } else {
            rendered.push_str(line);
        }
        rendered.push_str(ending);
    }
    // `{{version}}` is also allowed inside a line, so navigation footers can
    // carry the version without a second paragraph. Other directives still
    // occupy their own line because their output is a block.
    Ok(rendered.replace("{{version}}", &context.version))
}

fn split_ending(line: &str) -> (&str, &str) {
    if let Some(rest) = line.strip_suffix("\r\n") {
        (rest, "\r\n")
    } else if let Some(rest) = line.strip_suffix('\n') {
        (rest, "\n")
    } else {
        (line, "")
    }
}

fn render_directive(context: &WikiContext, directive: &str) -> Result<String> {
    match directive {
        "version" => Ok(context.version.clone()),
        "keymap" => render_keymap(&context.keymap_source),
        "rules" => render_rules(&context.rules),
        "performance" => render_performance(context),
        "cli-reference" => render_cli_reference(context),
        _ if directive.starts_with("run:") => render_run(context, directive),
        _ if directive.starts_with("readme-block:") => render_readme_block(context, directive),
        _ if directive.starts_with("asset:") => render_asset(context, directive),
        _ => {
            let shown = format!("{{{{{directive}}}}}");
            bail!("unresolved directive `{shown}`")
        }
    }
}

fn render_run(context: &WikiContext, directive: &str) -> Result<String> {
    let command = directive
        .strip_prefix("run:")
        .map(str::trim)
        .ok_or_else(|| anyhow::anyhow!("run directive is missing its command"))?;
    if !command.starts_with("orion ") {
        bail!("run directive must start with `orion `: {command}");
    }
    let tokens = command.split_whitespace().collect::<Vec<_>>();
    let (program, arguments) = tokens
        .split_first()
        .ok_or_else(|| anyhow::anyhow!("run directive is empty"))?;
    if *program != "orion" {
        bail!("run directive must start with `orion `: {command}");
    }
    let output = run_orion(context, arguments)?;
    Ok(format_run_block(command, &output))
}

fn render_keymap(source: &str) -> Result<String> {
    let rows = docs::keymap_rows(source);
    if rows.is_empty() {
        bail!("tui/keymap.rs contains no key bindings");
    }

    let mut table = String::from("| Scope | Key | Action |\n| --- | --- | --- |\n");
    for row in rows {
        let _ = writeln!(
            table,
            "| {} | `{}` | {} |",
            markdown_cell(&row.scope),
            markdown_cell(&row.key),
            markdown_cell(&row.label)
        );
    }
    Ok(table.trim_end_matches('\n').to_owned())
}

fn render_rules(rules: &RuleSet) -> Result<String> {
    let mut families: BTreeMap<&str, Vec<&Rule>> = BTreeMap::new();
    for rule in rules.rules() {
        families.entry(rule.family.as_str()).or_default().push(rule);
    }
    if families.is_empty() {
        bail!("the embedded rule set is empty");
    }

    let mut tables = String::new();
    for (family, rules) in families {
        let _ = writeln!(tables, "### {}\n", markdown_cell(family));
        tables.push_str(
            "| ID | Name | Languages | Quantum-vulnerable | Classically broken | NIST target |\n\
             | --- | --- | --- | --- | --- | --- |\n",
        );
        for rule in rules {
            let _ = writeln!(
                tables,
                "| {} | {} | {} | {} | {} | {} |",
                markdown_cell(&rule.id),
                markdown_cell(&rule.name),
                markdown_cell(&rule_languages(rule)),
                yes_no(rule.quantum_vulnerable),
                yes_no(rule.classically_broken),
                markdown_cell(&rule.recommendation.algorithm)
            );
        }
        tables.push('\n');
    }
    Ok(tables.trim_end_matches('\n').to_owned())
}

fn rule_languages(rule: &Rule) -> String {
    let mut seen = BTreeSet::new();
    let mut languages = Vec::new();
    for pattern in &rule.patterns {
        let language = pattern.language.as_str();
        if seen.insert(language) {
            languages.push(language);
        }
    }
    if languages.is_empty() {
        "—".to_owned()
    } else {
        languages.join(", ")
    }
}

fn yes_no(value: bool) -> &'static str {
    if value { "yes" } else { "no" }
}

/// Render the body of `docs/PERFORMANCE.md` from the committed JSON report.
///
/// The source page supplies its own heading and introduction, so the generated
/// level-one heading is removed. The relative `PERFORMANCE.json` link is
/// rewritten to the raw repository URL because a wiki page has no sibling
/// `docs/` directory.
fn render_performance(context: &WikiContext) -> Result<String> {
    let markdown = crate::bench::render_markdown_from_json(&context.root)
        .map_err(|error| anyhow::anyhow!("{error}"))?;
    let body = markdown
        .strip_prefix("# Orion performance\n\n")
        .ok_or_else(|| {
            anyhow::anyhow!("docs/PERFORMANCE.json rendered without the expected heading")
        })?;
    let report_url = format!(
        "{RAW_REPOSITORY}/{}/docs/PERFORMANCE.json",
        context.asset_ref
    );
    Ok(body
        .replace("(PERFORMANCE.json)", &format!("({report_url})"))
        .trim_end_matches('\n')
        .to_owned())
}

fn render_cli_reference(context: &WikiContext) -> Result<String> {
    if context.subcommands.is_empty() {
        bail!("the CLI exposes no subcommands");
    }

    let mut reference = String::new();
    for path in &context.subcommands {
        let command = format!("orion help {}", path.join(" "));
        let mut arguments: Vec<&str> = vec!["help"];
        arguments.extend(path.iter().map(String::as_str));
        let output = run_orion(context, &arguments)?;
        let _ = writeln!(reference, "### `{command}`\n");
        reference.push_str(&format_run_block(&command, &output));
        reference.push_str("\n\n");
    }
    reference.push_str(EXIT_CODE_TABLE);
    Ok(reference)
}

fn render_readme_block(context: &WikiContext, directive: &str) -> Result<String> {
    let name = directive
        .strip_prefix("readme-block:")
        .map(str::trim)
        .ok_or_else(|| anyhow::anyhow!("readme-block directive is missing its name"))?;
    if name.is_empty()
        || !name
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '_' | '-'))
    {
        bail!("invalid README block name `{name}`");
    }

    let begin = format!("<!-- {name}:begin -->");
    let end = format!("<!-- {name}:end -->");
    let body = docs::block_body(&context.readme, &begin, &end)
        .with_context(|| format!("README.md has no `{name}` block"))?;
    Ok(body.trim_end_matches(['\r', '\n']).to_owned())
}

fn render_asset(context: &WikiContext, directive: &str) -> Result<String> {
    let path = directive
        .strip_prefix("asset:")
        .map(str::trim)
        .ok_or_else(|| anyhow::anyhow!("asset directive is missing its path"))?;
    validate_asset_path(path)?;
    Ok(format!("{RAW_REPOSITORY}/{}/{path}", context.asset_ref))
}

fn validate_asset_path(path: &str) -> Result<()> {
    if path.is_empty() {
        bail!("asset path is empty");
    }
    if path.starts_with('/') || path.starts_with('\\') || path.contains(':') {
        bail!("asset path must be repository-relative: {path}");
    }
    if path
        .split('/')
        .any(|part| part.is_empty() || matches!(part, "." | ".."))
    {
        bail!("asset path must not escape the repository: {path}");
    }
    if path
        .chars()
        .any(|character| character.is_control() || character.is_whitespace())
    {
        bail!("asset path must not contain whitespace or control characters: {path}");
    }
    Ok(())
}

fn run_orion(context: &WikiContext, arguments: &[&str]) -> Result<String> {
    ensure_binary(context)?;
    let mut command = Command::new(&context.binary);
    command
        .args(arguments)
        .current_dir(&context.root)
        .env("NO_COLOR", "1")
        .env("ORION_ASCII", "1")
        .env("SOURCE_DATE_EPOCH", "0");
    let label = format!("orion {}", arguments.join(" "));
    let output = proc::run_raw(&mut command, RUN_TIMEOUT, &label)?;

    let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr);
    if !stderr.trim().is_empty() {
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(&stderr);
    }
    Ok(text)
}

fn ensure_binary(context: &WikiContext) -> Result<()> {
    if context.binary.is_file() {
        return Ok(());
    }
    let mut command = Command::new("cargo");
    command
        .args(["build", "--release", "-p", "orion-scan", "--bin", "orion"])
        .current_dir(&context.root);
    proc::run(&mut command, BUILD_TIMEOUT, "cargo build --release")
        .context("cannot build the release binary")?;
    if !context.binary.is_file() {
        bail!(
            "the release build did not produce {}",
            context.binary.display()
        );
    }
    Ok(())
}

fn format_run_block(command: &str, output: &str) -> String {
    let lines = output.lines().collect::<Vec<_>>();
    let available = MAX_RUN_LINES.saturating_sub(1);
    let mut body = format!("$ {command}\n");
    if lines.len() <= available {
        for line in &lines {
            let _ = writeln!(body, "{line}");
        }
    } else {
        let kept = available.saturating_sub(1);
        for line in lines.iter().take(kept) {
            let _ = writeln!(body, "{line}");
        }
        let omitted = lines.len() - kept;
        let _ = writeln!(body, "… ({omitted} more lines)");
    }
    format!("```text\n{}\n```", body.trim_end_matches('\n'))
}

fn markdown_cell(value: &str) -> String {
    value.replace('|', "\\|").replace(['\r', '\n'], " ")
}

fn cli_subcommands() -> Vec<Vec<String>> {
    let command = Cli::command();
    let mut subcommands = Vec::new();
    collect_subcommands(&command, &mut Vec::new(), &mut subcommands);
    subcommands
}

fn collect_subcommands(
    command: &clap::Command,
    prefix: &mut Vec<String>,
    collected: &mut Vec<Vec<String>>,
) {
    for subcommand in command.get_subcommands() {
        prefix.push(subcommand.get_name().to_owned());
        collected.push(prefix.clone());
        collect_subcommands(subcommand, prefix, collected);
        prefix.pop();
    }
}

fn workspace_version(root: &Path) -> Result<String> {
    let path = root.join("Cargo.toml");
    let text =
        fs::read_to_string(&path).with_context(|| format!("cannot read {}", path.display()))?;
    let manifest: toml::Value =
        toml::from_str(&text).with_context(|| format!("{} is not valid TOML", path.display()))?;
    let version = manifest
        .get("workspace")
        .and_then(|workspace| workspace.get("package"))
        .and_then(|package| package.get("version"))
        .or_else(|| {
            manifest
                .get("package")
                .and_then(|package| package.get("version"))
        })
        .and_then(toml::Value::as_str)
        .ok_or_else(|| anyhow::anyhow!("{} has no workspace version", path.display()))?;
    Ok(version.to_owned())
}

fn read_asset_ref(root: &Path) -> Result<String> {
    let path = root.join("docs/readme-config.toml");
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok("rust".to_owned()),
        Err(error) => bail!("cannot read {}: {error}", path.display()),
    };
    let config: toml::Value =
        toml::from_str(&text).with_context(|| format!("{} is not valid TOML", path.display()))?;
    let asset_ref = config
        .get("wiki")
        .and_then(|wiki| wiki.get("asset_ref"))
        .and_then(toml::Value::as_str)
        .unwrap_or("rust");
    if asset_ref.trim().is_empty() {
        bail!("wiki.asset_ref must not be empty");
    }
    if !asset_ref.chars().all(|character| {
        character.is_ascii_alphanumeric() || matches!(character, '.' | '_' | '-' | '/')
    }) {
        bail!("wiki.asset_ref contains an invalid character: {asset_ref}");
    }
    Ok(asset_ref.to_owned())
}

fn read_pages(root: &Path) -> Result<Vec<(PathBuf, String)>> {
    let directory = root.join(SOURCE_DIR);
    let entries = match fs::read_dir(&directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => bail!("cannot read {}: {error}", directory.display()),
    };

    let mut paths = Vec::new();
    for entry in entries {
        let entry = entry.with_context(|| format!("cannot read {}", directory.display()))?;
        let path = entry.path();
        if path.is_file() && path.extension().is_some_and(|extension| extension == "md") {
            paths.push(path);
        }
    }
    paths.sort();

    let mut pages = Vec::new();
    for path in paths {
        let text =
            fs::read_to_string(&path).with_context(|| format!("cannot read {}", path.display()))?;
        pages.push((path, text));
    }
    Ok(pages)
}

/// Check that the sidebar lists every content page exactly once.
///
/// `_Sidebar.md` and `_Footer.md` are navigation and metadata, not content
/// pages, so their leading underscore keeps them out of the required set. The
/// check only runs when a sidebar exists; missing or broken link targets are
/// reported by [`check_links`].
fn check_sidebar(pages: &[(PathBuf, String)], violations: &mut Vec<String>) {
    let Some((_, sidebar)) = pages
        .iter()
        .find(|(path, _)| path.file_name().is_some_and(|name| name == "_Sidebar.md"))
    else {
        return;
    };

    let mut listed = BTreeSet::new();
    for target in docs::link_targets(sidebar) {
        if docs::is_external(&target) {
            continue;
        }
        let without_fragment = target.split('#').next().unwrap_or("");
        let without_query = without_fragment.split('?').next().unwrap_or("");
        let decoded = docs::percent_decode(without_query);
        let normalized = decoded.strip_prefix("./").unwrap_or(&decoded);
        if normalized.is_empty()
            || normalized.starts_with('/')
            || normalized.starts_with('\\')
            || normalized.contains('/')
        {
            continue;
        }
        let page = normalized
            .strip_suffix(".md")
            .unwrap_or(normalized)
            .to_owned();
        if !listed.insert(page.clone()) {
            violations.push(format!(
                "docs/wiki/_Sidebar.md: page `{page}` is listed more than once"
            ));
        }
    }

    let content = pages.iter().filter_map(|(path, _)| {
        let stem = path.file_stem().and_then(|stem| stem.to_str())?;
        (!stem.starts_with('_')).then(|| stem.to_owned())
    });
    for page in content {
        if !listed.contains(&page) {
            violations.push(format!(
                "docs/wiki/_Sidebar.md: page `{page}` is not listed"
            ));
        }
    }
}

fn check_links(
    root: &Path,
    path: &Path,
    label: &str,
    text: &str,
    pages: &BTreeSet<String>,
    violations: &mut Vec<String>,
) {
    let directory = path.parent().unwrap_or(root);
    let sidebar = path.file_name().is_some_and(|name| name == "_Sidebar.md");
    for target in docs::link_targets(text) {
        if docs::is_external(&target) {
            continue;
        }
        let without_fragment = target.split('#').next().unwrap_or("");
        let without_query = without_fragment.split('?').next().unwrap_or("");
        let decoded = docs::percent_decode(without_query);
        if decoded.is_empty() || decoded.starts_with('/') || decoded.starts_with('\\') {
            continue;
        }
        if is_image_path(&decoded) {
            continue;
        }

        let normalized = decoded.strip_prefix("./").unwrap_or(&decoded);
        if normalized.contains('/') {
            if !directory.join(normalized).exists() && !root.join(normalized).exists() {
                violations.push(format!(
                    "{label}: internal link points at a missing page or file: {target}"
                ));
            }
            continue;
        }

        let page = normalized.strip_suffix(".md").unwrap_or(normalized);
        if !pages.contains(page) {
            if sidebar {
                violations.push(format!(
                    "{label}: sidebar entry points at a missing page: {target}"
                ));
            } else {
                violations.push(format!(
                    "{label}: internal link points at a missing page: {target}"
                ));
            }
        }
    }
}

fn check_images(root: &Path, path: &Path, label: &str, text: &str, violations: &mut Vec<String>) {
    let directory = path.parent().unwrap_or(root);
    let mut targets = docs::markdown_image_targets(text);
    targets.extend(docs::html_image_targets(text));
    for target in targets {
        if docs::is_external(&target) {
            continue;
        }
        let without_fragment = target.split('#').next().unwrap_or("");
        let without_query = without_fragment.split('?').next().unwrap_or("");
        let decoded = docs::percent_decode(without_query);
        if decoded.is_empty() || decoded.starts_with('/') || decoded.starts_with('\\') {
            continue;
        }
        if !directory.join(&decoded).exists() && !root.join(&decoded).exists() {
            violations.push(format!(
                "{label}: image path does not exist in the repository: {target}"
            ));
        }
    }
}

fn check_assets(root: &Path, label: &str, text: &str, violations: &mut Vec<String>) {
    for line in text.lines() {
        let trimmed = line.trim();
        let Some(inner) = trimmed
            .strip_prefix("{{")
            .and_then(|rest| rest.strip_suffix("}}"))
        else {
            continue;
        };
        let Some(path) = inner.trim().strip_prefix("asset:") else {
            continue;
        };
        let path = path.trim();
        if validate_asset_path(path).is_err() {
            continue;
        }
        if !root.join(path).exists() {
            violations.push(format!(
                "{label}: asset path does not exist in the repository: {path}"
            ));
        }
    }
}

fn is_image_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    [".png", ".gif", ".svg", ".jpg", ".jpeg", ".webp", ".ico"]
        .iter()
        .any(|extension| lower.ends_with(extension))
}

fn relative_label(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .display()
        .to_string()
}

#[cfg(test)]
mod tests {
    use std::fs;
    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt as _;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    use orion_scan_core::RuleSet;

    use super::{MAX_RUN_LINES, WikiContext, check, format_run_block, generate, render_text};

    struct Fixture {
        root: PathBuf,
    }

    impl Fixture {
        fn new(name: &str) -> Self {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |duration| duration.as_nanos());
            let root = std::env::temp_dir()
                .join(format!("orion-wiki-{name}-{}-{nanos}", std::process::id()));
            fs::create_dir_all(root.join("docs/wiki")).expect("create wiki directory");
            fs::create_dir_all(root.join("crates/orion-scan/src/tui"))
                .expect("create keymap directory");
            fs::write(
                root.join("Cargo.toml"),
                "[workspace.package]\nversion = \"9.9.9\"\n",
            )
            .expect("write Cargo.toml");
            fs::write(
                root.join("docs/readme-config.toml"),
                "[wiki]\nasset_ref = \"rust\"\n",
            )
            .expect("write wiki configuration");
            fs::write(
                root.join("README.md"),
                "# Fixture\n\n<!-- install:begin -->\ninstall body\n<!-- install:end -->\n",
            )
            .expect("write README");
            fs::write(
                root.join("crates/orion-scan/src/tui/keymap.rs"),
                keymap_source(),
            )
            .expect("write keymap");
            Self { root }
        }

        fn write_page(&self, name: &str, text: &str) {
            fs::write(self.root.join("docs/wiki").join(name), text).expect("write page");
        }

        fn context(&self) -> WikiContext {
            WikiContext::load(&self.root).expect("load context")
        }

        #[cfg(unix)]
        fn fake_binary(&self, body: &str) -> PathBuf {
            let path = self.root.join("target/release/orion");
            fs::create_dir_all(path.parent().expect("binary parent"))
                .expect("create binary directory");
            fs::write(&path, format!("#!/bin/sh\n{body}\n")).expect("write fake binary");
            let mut permissions = fs::metadata(&path).expect("binary metadata").permissions();
            permissions.set_mode(0o755);
            fs::set_permissions(&path, permissions).expect("make binary executable");
            path
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    fn keymap_source() -> &'static str {
        "pub const KEYMAP: &[KeyBinding] = &[\n\
         KeyBinding {\n\
         scope: Scope::Global,\n\
         key: KeySpec::char('q'),\n\
         label: \"Quit\",\n\
         action: Action::Quit,\n\
         },\n\
         KeyBinding {\n\
         scope: Scope::Dashboard,\n\
         key: KeySpec::named(KeyCode::Tab),\n\
         label: \"Next tab\",\n\
         action: Action::NextTab,\n\
         },\n\
         ];\n"
    }

    fn performance_json() -> &'static str {
        r#"{
  "schema_version": 1,
  "generated_by": "cargo xtask bench",
  "date": "2026-12-09",
  "machine": {
    "cpu_model": "Test CPU",
    "physical_cores": 2,
    "logical_cores": 4,
    "ram_bytes": 8589934592,
    "ram_gib": 8.0,
    "os": "Test OS",
    "kernel": "test-kernel",
    "arch": "x86_64",
    "rustc": "rustc test"
  },
  "orion": {
    "version": "9.9.9",
    "git_revision": "0000000",
    "git_dirty": false,
    "binary_path": "target/release/orion",
    "binary_size_bytes": 1048576,
    "binary_size_mib": 1.0
  },
  "benchmark": {
    "tool": "hyperfine",
    "hyperfine_version": "2.0.0",
    "warmup_runs": 1,
    "orion_runs": 2,
    "legacy_runs": 2,
    "scan_command": "orion scan <repo> --format json -q",
    "startup_command": "orion version",
    "rss_method": "test method",
    "quick": true
  },
  "startup": {
    "command": "orion version",
    "runs": 2,
    "warmup": 1,
    "mean_ms": 1.0,
    "stddev_ms": 0.1,
    "median_ms": 1.0,
    "min_ms": 0.9,
    "max_ms": 1.1,
    "peak_rss_bytes": 1048576,
    "peak_rss_mib": 1.0
  },
  "legacy": {
    "status": "skipped",
    "command": null,
    "python": null,
    "reason": "not installed"
  },
  "repos": []
}"#
    }

    fn rule_set() -> RuleSet {
        let source = r#"
[[rule]]
id = "ORION-TEST-001"
name = "RSA"
family = "asymmetric-encryption"
asset_type = "algorithm"
quantum_vulnerable = true
classically_broken = false
threat_horizon_years = 15
needles = ["rsa"]
[[rule.pattern]]
language = "python"
regex = 'rsa\.generate'
[rule.recommendation]
algorithm = "ML-KEM (FIPS 203)"
fips_reference = "FIPS 203"
rationale = "Because."
latency_note = "None."
migration_note = "Soon."
[[rule.test]]
language = "python"
code = "rsa.generate(2048)"
expect = [{ line = 1 }]
[[rule.test]]
language = "python"
code = "aes.generate(256)"
expect_none = true
"#;
        RuleSet::from_toml_strs(&[("fixture.toml", source)]).expect("load fixture rules")
    }

    fn context(fixture: &Fixture) -> WikiContext {
        let mut context = fixture.context();
        context.rules = rule_set();
        context.subcommands = vec![
            vec!["scan".to_owned()],
            vec!["rules".to_owned(), "list".to_owned()],
        ];
        context
    }

    #[test]
    fn version_directive_reads_the_workspace_version() {
        let fixture = Fixture::new("version");
        let context = context(&fixture);
        assert_eq!(
            render_text(&context, "Orion\n\n{{version}}\n").expect("render"),
            "Orion\n\n9.9.9\n"
        );
    }

    #[test]
    fn version_directive_expands_inside_a_line() {
        let fixture = Fixture::new("inline-version");
        let context = context(&fixture);
        assert_eq!(
            render_text(&context, "Orion {{version}} footer\n").expect("render"),
            "Orion 9.9.9 footer\n"
        );
    }

    #[test]
    fn readme_block_directive_copies_the_marked_body() {
        let fixture = Fixture::new("readme-block");
        let context = context(&fixture);
        assert_eq!(
            render_text(&context, "{{readme-block: install}}\n").expect("render"),
            "install body\n"
        );
    }

    #[test]
    fn asset_directive_builds_the_raw_url() {
        let fixture = Fixture::new("asset");
        let context = context(&fixture);
        assert_eq!(
            render_text(&context, "{{asset: docs/media/logo.png}}\n").expect("render"),
            "https://raw.githubusercontent.com/profm0r14rty/orion/rust/docs/media/logo.png\n"
        );
    }

    #[test]
    fn keymap_directive_renders_the_source_rows() {
        let fixture = Fixture::new("keymap");
        let context = context(&fixture);
        let rendered = render_text(&context, "{{keymap}}\n").expect("render");
        assert!(
            rendered.contains("| Everywhere | `q` | Quit |"),
            "{rendered}"
        );
        assert!(
            rendered.contains("| Dashboard | `Tab` | Next tab |"),
            "{rendered}"
        );
    }

    #[test]
    fn rules_directive_renders_one_table_per_family() {
        let fixture = Fixture::new("rules");
        let context = context(&fixture);
        let rendered = render_text(&context, "{{rules}}\n").expect("render");
        assert!(rendered.contains("### asymmetric-encryption"), "{rendered}");
        assert!(
            rendered.contains("| ORION-TEST-001 | RSA | python | yes | no | ML-KEM (FIPS 203) |"),
            "{rendered}"
        );
    }

    #[test]
    fn performance_directive_renders_the_report_body() {
        let fixture = Fixture::new("performance");
        let context = context(&fixture);
        fs::write(
            fixture.root.join("docs/PERFORMANCE.json"),
            performance_json(),
        )
        .expect("write performance report");
        let rendered = render_text(&context, "{{performance}}\n").expect("render");
        assert!(rendered.contains("## Machine"), "{rendered}");
        assert!(rendered.contains("## Honest limits"), "{rendered}");
        assert!(!rendered.contains("# Orion performance"), "{rendered}");
        assert!(
            rendered.contains(
                "raw.githubusercontent.com/profm0r14rty/orion/rust/docs/PERFORMANCE.json"
            ),
            "{rendered}"
        );
    }

    #[test]
    fn performance_directive_requires_the_benchmark_report() {
        let fixture = Fixture::new("performance-missing");
        let context = context(&fixture);
        let error = render_text(&context, "{{performance}}\n").expect_err("must reject");
        assert!(format!("{error:#}").contains("cannot read"), "{error:#}");
    }

    #[cfg(unix)]
    #[test]
    fn cli_reference_directive_runs_help_and_adds_exit_codes() {
        let fixture = Fixture::new("cli-reference");
        let context = context(&fixture);
        fixture.fake_binary("printf 'help for %s\\n' \"$*\"");
        let rendered = render_text(&context, "{{cli-reference}}\n").expect("render");
        assert!(rendered.contains("### `orion help scan`"), "{rendered}");
        assert!(rendered.contains("help for help scan"), "{rendered}");
        assert!(
            rendered.contains("| `130` | Interrupted with `Ctrl-C`. |"),
            "{rendered}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn run_directive_renders_the_command_and_its_output() {
        let fixture = Fixture::new("run");
        let context = context(&fixture);
        fixture.fake_binary("printf 'orion says hello\\n'");
        let rendered = render_text(&context, "{{run: orion version}}\n").expect("render");
        assert_eq!(
            rendered,
            "```text\n$ orion version\norion says hello\n```\n"
        );
    }

    #[test]
    fn run_directive_rejects_a_non_orion_command() {
        let fixture = Fixture::new("run-reject");
        let context = context(&fixture);
        let error = render_text(&context, "{{run: cargo test}}\n").expect_err("must reject");
        assert!(
            format!("{error:#}").contains("must start with `orion `"),
            "{error:#}"
        );
    }

    #[test]
    fn unresolved_directives_are_reported() {
        let fixture = Fixture::new("unresolved");
        let context = context(&fixture);
        let error = render_text(&context, "{{nonsense}}\n").expect_err("must reject");
        assert!(
            format!("{error:#}").contains("unresolved directive"),
            "{error:#}"
        );
    }

    #[test]
    fn run_blocks_are_capped_at_sixty_lines() {
        let output = (0..100)
            .map(|line| format!("line {line}"))
            .collect::<Vec<_>>()
            .join("\n");
        let block = format_run_block("orion version", &output);
        assert_eq!(block.lines().count(), MAX_RUN_LINES + 2);
        assert!(block.contains("… (42 more lines)"), "{block}");
    }

    #[cfg(unix)]
    #[test]
    fn rendering_twice_produces_identical_bytes() {
        let fixture = Fixture::new("deterministic");
        let context = context(&fixture);
        fixture.fake_binary("printf 'stable\\n'");
        let source = "{{version}}\n\n{{keymap}}\n\n{{rules}}\n\n{{run: orion version}}\n";
        let first = render_text(&context, source).expect("first render");
        let second = render_text(&context, source).expect("second render");
        assert_eq!(first, second);
    }

    #[test]
    fn directive_expansion_is_deterministic() {
        let fixture = Fixture::new("deterministic-directives");
        let context = context(&fixture);
        let source = "{{version}}\n\n{{keymap}}\n\n{{rules}}\n";
        let first = render_text(&context, source).expect("first render");
        let second = render_text(&context, source).expect("second render");
        assert_eq!(first, second);
    }

    #[test]
    fn check_reports_a_missing_internal_page() {
        let fixture = Fixture::new("missing-page");
        fixture.write_page("Home.md", "# Home\n\n[Missing](Nowhere)\n");
        let violations = check(&fixture.root).expect("check");
        assert!(
            violations
                .iter()
                .any(|item| item.contains("missing page: Nowhere")),
            "{violations:#?}"
        );
    }

    #[test]
    fn check_reports_a_sidebar_entry_without_a_page() {
        let fixture = Fixture::new("sidebar");
        fixture.write_page("Home.md", "# Home\n");
        fixture.write_page("_Sidebar.md", "- [Ghost](Ghost)\n");
        let violations = check(&fixture.root).expect("check");
        assert!(
            violations
                .iter()
                .any(|item| item.contains("sidebar entry points at a missing page: Ghost")),
            "{violations:#?}"
        );
    }

    #[test]
    fn check_reports_a_sidebar_that_omits_a_page() {
        let fixture = Fixture::new("sidebar-omits");
        fixture.write_page("Home.md", "# Home\n");
        fixture.write_page("Extra.md", "# Extra\n");
        fixture.write_page("_Sidebar.md", "- [Home](Home)\n");
        let violations = check(&fixture.root).expect("check");
        assert!(
            violations
                .iter()
                .any(|item| item.contains("page `Extra` is not listed")),
            "{violations:#?}"
        );
    }

    #[test]
    fn check_reports_a_page_listed_twice_in_the_sidebar() {
        let fixture = Fixture::new("sidebar-twice");
        fixture.write_page("Home.md", "# Home\n");
        fixture.write_page("_Sidebar.md", "- [Home](Home)\n- [Home](Home)\n");
        let violations = check(&fixture.root).expect("check");
        assert!(
            violations
                .iter()
                .any(|item| item.contains("page `Home` is listed more than once")),
            "{violations:#?}"
        );
    }

    #[test]
    fn check_reports_a_missing_image() {
        let fixture = Fixture::new("missing-image");
        fixture.write_page("Home.md", "# Home\n\n![Logo](docs/media/nope.png)\n");
        let violations = check(&fixture.root).expect("check");
        assert!(
            violations
                .iter()
                .any(|item| item.contains("image path does not exist")),
            "{violations:#?}"
        );
    }

    #[test]
    fn check_reports_a_missing_asset_path() {
        let fixture = Fixture::new("missing-asset");
        fixture.write_page("Home.md", "# Home\n\n{{asset: docs/media/nope.png}}\n");
        let violations = check(&fixture.root).expect("check");
        assert!(
            violations
                .iter()
                .any(|item| item.contains("asset path does not exist")),
            "{violations:#?}"
        );
    }

    #[test]
    fn check_reports_a_banned_phrase() {
        let fixture = Fixture::new("banned");
        fixture.write_page("Home.md", "# Home\n\nThis is fully automated.\n");
        let violations = check(&fixture.root).expect("check");
        assert!(
            violations
                .iter()
                .any(|item| item.contains("fully automated")),
            "{violations:#?}"
        );
    }

    #[test]
    fn check_reports_an_invalid_orion_example() {
        let fixture = Fixture::new("bad-command");
        fixture.write_page(
            "Home.md",
            "# Home\n\n```bash\norion frobnicate --nope\n```\n",
        );
        let violations = check(&fixture.root).expect("check");
        assert!(
            violations
                .iter()
                .any(|item| item.contains("not a real subcommand")),
            "{violations:#?}"
        );
    }

    #[test]
    fn check_reports_an_oversized_page() {
        let fixture = Fixture::new("oversized");
        fixture.write_page(
            "Home.md",
            &format!("# Home\n\n{}\n", "x".repeat(super::MAX_PAGE_BYTES)),
        );
        let violations = check(&fixture.root).expect("check");
        assert!(
            violations.iter().any(|item| item.contains("the limit is")),
            "{violations:#?}"
        );
    }

    #[test]
    fn generate_writes_the_expanded_pages() {
        let fixture = Fixture::new("generate");
        fixture.write_page("Home.md", "# Home\n\nVersion\n\n{{version}}\n");
        let written = generate(&fixture.root).expect("generate");
        assert_eq!(written.len(), 1);
        let page = fs::read_to_string(&written[0]).expect("read generated page");
        assert_eq!(page, "# Home\n\nVersion\n\n9.9.9\n");
    }

    #[test]
    fn a_passing_wiki_has_no_violations() {
        let fixture = Fixture::new("pass");
        fixture.write_page("Home.md", "# Home\n\n{{version}}\n");
        assert_eq!(check(&fixture.root).expect("check"), Vec::<String>::new());
    }

    #[test]
    fn generated_pages_are_deterministic() {
        let fixture = Fixture::new("generate-deterministic");
        fixture.write_page("Home.md", "# Home\n\n{{version}}\n");
        let first = generate(&fixture.root).expect("first generate");
        let first_bytes = fs::read(&first[0]).expect("read first page");
        let second = generate(&fixture.root).expect("second generate");
        let second_bytes = fs::read(&second[0]).expect("read second page");
        assert_eq!(first_bytes, second_bytes);
    }
}
