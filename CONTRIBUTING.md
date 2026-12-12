# Contributing to Orion

Orion is a Rust workspace with three members: `orion-scan-core` (the library),
`orion-scan` (the `orion` CLI) and `xtask` (repository automation).

## Build and test

Building from source needs Rust 1.90 or newer.

```bash
cargo build --workspace
cargo nextest run --workspace        # or: cargo test --workspace
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
```

Run one crate with `cargo nextest run -p orion-scan-core`.

## Rules

Detection rules are data, one TOML file per algorithm family under
`crates/orion-scan-core/rules/`. The schema, validation rules and stable
identifier policy are in [docs/RULES.md](docs/RULES.md). Every rule needs at
least one positive and one negative test snippet.

## Changing the README graph or its configuration

The README embeds a generated commit-graph card whose configuration lives in
`docs/readme-config.toml`, and the rules that keep the card, its configuration
and the committed history consistent are in
[docs/dev/commit-graph.md](docs/dev/commit-graph.md). Read that file before
editing `[commit_graph]` or publishing a rewritten history. It names the
command that satisfies each invariant, from regenerating the card to publishing
it.

## Pull requests

Keep one logical change per pull request, run the commands above, and describe
any change to what an existing rule matches. Do not disable a lint or skip a
test to get green.
