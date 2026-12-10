# Security model

Orion treats every scanned repository as hostile. File paths, matched snippets, repository names and URLs are attacker-controlled, and the scanner must stay safe when they contain terminal escapes, markup or traversal attempts. This page is the threat model: each row names the control and the test that proves it.

## Threat model

| Threat | Hostile input | Mitigation | Test that proves it |
| --- | --- | --- | --- |
| Hostile file content | A path like `[bold red]x[/].py`, an algorithm named `<script>`, a snippet containing `\|`, backticks or a newline. | The terminal renderer sanitises control and bidirectional characters; JSON, CBOM, SARIF, Markdown and HTML escape their own formats. The HTML report is self-contained and adds no scripts. | `hostile_cli_every_format_writes_only_a_clean_payload`, `export_html_is_self_contained_and_escapes_hostile_strings`, `export_markdown_escapes_table_breakers` |
| Hostile paths | `../` components, absolute paths, a symlink that points outside the scan root, a name containing `ESC [31m` or a bidirectional override. | The walker never follows symlinks and emits scan-root-relative paths with forward slashes. The TUI source reader canonicalises the path and rejects an escape from the scan root. | `symlinks_outside_the_root_are_not_followed` (Unix), `tui_detail_source_rejects_a_symlink_escape`, `hostile_cli_json_paths_are_relative_and_parse` |
| Hostile URLs | `file://`, `ssh://`, `http://`, embedded credentials, a non-443 port, a host that resolves to loopback, a private range or `169.254.169.254`. | Only an explicit `https://` URL is cloned. Validation rejects userinfo, non-443 ports and any non-public resolved address; an allowlist can only narrow the hosts. Git is pinned to the validated address with `http.curloptResolve`, runs with hardened configuration and a timeout, and cannot use local file transport. | `blocked_literal_hosts_are_rejected`, `a_hostname_resolving_to_a_private_address_is_rejected`, `an_allowlist_never_bypasses_address_checks`, `clone_command_emits_exactly_the_hardened_flags` |
| Resource exhaustion | A multi-gigabyte source file, a binary blob, a clone that never finishes, a clone larger than the ceiling, a pathological regular expression. | The walk caps files at 2 MiB and skips binaries. A clone has a wall-clock timeout that kills the whole process group, a post-clone size ceiling (200 MiB by default) and a temporary directory removed on every exit path. The `regex` crate is linear-time, and a panicking scanner is isolated to one file. | `oversized_files_are_skipped`, `binary_files_are_skipped`, `manifest_oversized_file_is_skipped_by_the_size_cap`, `max_size_environment_is_parsed_with_a_safe_default`, `scan_api_panicking_scanner_is_isolated` |
| Terminal injection | `ESC [31m` in a filename, a bidirectional override in a snippet, a newline in a repository name, or `[bold red]` markup that a terminal UI might interpret. | Every value that reaches a terminal passes through the sanitizer, which makes control characters and bidi overrides visible instead of executing them. Only `src/ui/console.rs` writes to stdout or stderr, and the TUI code view escapes source text before rendering. | `hostile_names`, `output_never_escapes_the_terminal`, `tui_tabs_hostile_content_stays_visible_text_on_every_tab`, `tui_detail_code_view_renders_escapes_and_bidi_as_visible_text` |

The DNS-rebinding window is reduced by resolving the host once and pinning the validated address in the Git invocation. It is not claimed closed on a Git build that ignores `http.curloptResolve`; [docs/ARCHITECTURE.md](../../docs/ARCHITECTURE.md) describes the residual risk and the exact clone command.

## Offline guarantee

A local scan never touches the network. Orion has no telemetry, no update check and no service dependency: the rule packs, library map and demo project are embedded in the binary.

The only network operation is `git clone` for an explicit `https://` URL target. That path validates the URL and the resolved address first, then runs the hardened clone described above. `orion demo` and `orion scan <path>` make no network calls at all.

## Reporting a vulnerability

Do not open a public issue containing exploit details. Follow the process in [SECURITY.md](../../SECURITY.md) and use the repository's private security advisory channel. Include what you did, what you expected and what happened, plus the smallest input that reproduces the problem.

The project reads reports as time allows and does not promise a formal response time. A fix is shipped with a regression test whenever the report is reproducible.
