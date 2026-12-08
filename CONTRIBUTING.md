# Contributing to Orion

Orion is a Rust workspace with three members: `orion-scan-core` (the library),
`orion-scan` (the `orion` CLI) and `xtask` (repository automation).

## Build and test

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

## Pull requests

Keep one logical change per pull request, run the commands above, and describe
any change to what an existing rule matches. Do not disable a lint or skip a
test to get green.
