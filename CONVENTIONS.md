# Orion conventions (loaded every session)

## Toolchain
Rust edition 2024. rust-toolchain.toml pins stable; rust-version equals the pin. Workspace lints in the root Cargo.toml (unsafe_code = forbid, clippy all plus a pedantic subset). Dev machine: Arch Linux, terminal-native.

## Layering
- orion-scan-core never depends on orion-scan and contains no terminal, colour or clap code. Public surface: `scan(&ScanRequest) -> Result<ScanReport>`, the `Scanner` trait (extension point for extra scanners), exporters (to_cbom, to_json, to_summary, to_sarif, to_markdown, to_html), risk, recommend, rules.
- orion-scan (binary) owns clap, rendering and exit codes. Only src/ui/console.rs writes to stdout or stderr.
- No license check or feature flag may gate behaviour in this repo. Paid capabilities live outside it and use the public Scanner trait.

## Rules are data
- crates/orion-scan-core/rules/*.toml, one file per algorithm family, schema in docs/RULES.md. Stable IDs ORION-<FAMILY>-<NNN>: never reused, never renumbered.
- Every rule carries test snippets (at least one positive, one negative). `orion rules test` and nextest run them.
- Regex: the `regex` crate only (linear time, no lookaround or backrefs). Express a negative lookahead with the rule field exclude_if_followed_by.
- Matching is line-by-line, as in the Python ECDAT (patterns assume single-line context).
- Never change what an existing rule matches or how it classifies without saying so in the commit body and updating its tests and docs/CHANGELOG.md.

## Output contract
- CycloneDX 1.6 CBOM, validated in tests against the vendored official schema. Component type is cryptographic-asset. Anything without a CycloneDX slot goes in properties under the orion: prefix. With --compat ecdat (default on during 0.x) also emit the legacy ecdat: names with identical values. Spec: docs/CBOM-CONTRACT.md.
- Deterministic: output sorted by (path, line, rule id); IDs are content hashes, never random; no timestamps in payloads except metadata.timestamp, which SOURCE_DATE_EPOCH overrides for tests.
- Paths are scan-root-relative with forward slashes.

## Risk model (two separate concepts, never conflate)
quantum_vulnerable (broken by Shor or Grover) vs classically_broken (broken today). assess_risk order: classically_broken gives critical; else not quantum_vulnerable gives quantum-safe (skip Mosca); else Mosca urgency = (X+Y)/Z with critical at 1.0 or more, high at 0.8, medium at 0.5, else low. Parity with legacy/ecdat_core/risk_engine.py is tested.

## Errors and logging
thiserror enums in core; anyhow only in the binary's main. Expected failures map to exit 2 or 3 with a one-line message. Diagnostics use tracing to stderr, off by default (ORION_LOG=debug).

## Performance
Hot path is the per-file scan. Read bytes, validate UTF-8 once, no per-line allocation, compile every regex once into a shared RuleSet, prefilter with aho-corasick before any regex, parallelise per file with rayon, cap file size at 2 MiB, skip binaries. Every performance claim in docs comes from `cargo xtask bench`.

## Testing
cargo nextest. Snapshots with insta (never auto-accept in CI). CLI tests with assert_cmd: assert stdout is only the payload and assert exit codes. Every renderer and exporter gets a hostile-content test (a name like [bold red]x[/].py, a name containing ESC [31m, <script>, pipes, backticks, newlines). Tests never touch the network or the real home directory.

## Docs honesty
README and docs numbers (rule count, languages, speed) come from generated artifacts checked by `cargo xtask docs-check`. No hand-typed statistics. Claims say only what is tested.

## Brand tokens
Ink #403D39 and #252422, off-white #FFFCF2, taupe #CCC5B9, mid #8A847A, flame #EB5E28. Flame never colours body text. Code takes colours from src/ui/theme.rs tokens only.

## Git
One phase is one commit: `Phase N.M: <what>`. The human commits.
