<p align="center">
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/media/logo/orion-logo-dark.png" width="520">
  <img src="docs/media/logo/orion-logo-light.png" alt="Orion" width="520">
</picture>
</p>

# Orion

Finds the cryptography quantum computers will break and exports a CycloneDX 1.6 CBOM — offline, one binary.

<!-- badges:begin -->
[![crates.io](https://img.shields.io/crates/v/orion-scan?color=EB5E28&label=crates.io)](https://crates.io/crates/orion-scan)
[![CI](https://img.shields.io/github/actions/workflow/status/profm0r14rty/orion/ci.yml?branch=main&color=EB5E28&label=CI)](https://github.com/profm0r14rty/orion/actions/workflows/ci.yml)
[![license](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-403D39)](https://github.com/profm0r14rty/orion/blob/main/LICENSE-MIT)
[![Rust](https://img.shields.io/badge/Rust-edition%202024-403D39)](https://www.rust-lang.org/)
[![SIH 2026](https://img.shields.io/badge/SIH%202026%20internal%20round-1st%20place-EB5E28)](https://github.com/profm0r14rty/orion)
<!-- badges:end -->

<!-- commit-graph-strip:begin -->
<a href="https://github.com/profm0r14rty/orion/commit/c3644afefbcd858e5cdff9f7a2555f6791153673" target="_blank" rel="noopener">
<picture>
<source media="(max-width: 600px)" srcset="docs/media/commit-graph-compact-narrow.svg" width="390">
<img src="docs/media/commit-graph-compact.svg" alt="the graph so far" width="840">
</picture>
</a>
<!-- commit-graph-strip:end -->

## Install

<!-- install:begin -->
```bash
cargo install --git https://github.com/profm0r14rty/orion orion-scan
```
<!-- install:end -->

## 60-second tour

```bash
orion demo            # scan the bundled sample project
orion about           # credits and project links
orion scan .          # scan the current directory
orion explain RSA     # explain an algorithm in plain English
orion rules list      # browse the shipped detection rules
orion doctor          # check the local environment
```

## What Orion finds

<!-- stats:begin -->
- rules: 22 across 8 families — asymmetric-encryption, hash, key-exchange, pqc-kem, pqc-signature, signature, symmetric-encryption, tls-protocol
- languages: 9 — python, javascript, typescript, java, go, c, cpp, rust, config
- manifest ecosystems: 5 — cargo, go, maven, npm, pypi
- output formats: 7 — pretty, json, cbom, sarif, markdown, html, summary
- speed: 162.1× faster than the Python ECDAT on the large corpus (5725 files)
<!-- stats:end -->

## Output formats

`orion scan -f <pretty|json|cbom|sarif|markdown|html|summary>`:

| Format | What it writes |
| --- | --- |
| `pretty` | Human-readable terminal report (the default). |
| `json` | The full scan report. |
| `cbom` | A CycloneDX 1.6 CBOM. |
| `sarif` | SARIF 2.1.0 results. |
| `markdown` | A Markdown report. |
| `html` | A self-contained HTML report. |
| `summary` | The risk rollup used by dashboards. |

Payload formats write only the payload to stdout; progress, warnings and errors go to stderr, so `orion scan . -f cbom > cbom.json` is safe to pipe. Use `-o FILE` to write the payload to a file instead.

### Use in CI

```bash
orion scan . --fail-on high
```

`--fail-on <critical|high|medium|low>` exits `1` when any finding is at or above that level; quantum-safe findings never count. Exit codes: `0` success · `1` findings at or above `--fail-on` · `2` usage or validation error · `3` scan, runtime or unexpected error · `130` interrupted (`Ctrl-C`).

```yaml
name: Orion
on: [push, pull_request]
jobs:
  cbom:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - uses: dtolnay/rust-toolchain@stable
      - run: cargo install --git https://github.com/profm0r14rty/orion orion-scan
      - run: orion scan . --fail-on high -f cbom -o orion.cbom.json
      - uses: actions/upload-artifact@v4
        with:
          name: orion-cbom
          path: orion.cbom.json
```

## Orion and Argus

Orion is the free, open-source tier of [Argus](https://meridian-lab-argus.vercel.app/), Meridian Labs' commercial scanner. Argus adds the paid capabilities.

## Privacy and trust

- **Runs offline.** The only network access is `git clone` for an explicit `https://` URL scan; local scans never touch the network.
- **No telemetry, no update checks.**
- **Hostile content stays inert.** File paths, matched snippets and repository names from scanned targets are attacker-controlled; Orion renders them as plain text, never as terminal escapes or markup.
- The pretty report may end with one line about Argus on an interactive terminal. Set `ORION_NO_HINTS=1` to silence it.
- **Your terminal, your rules.** `ORION_ASCII=1` forces plain-ASCII glyphs in the report, `doctor` and `about` (a set, non-UTF-8 locale does this automatically); `ORION_ANIM=0` or `ORION_REDUCED_MOTION=1` turn off the animated constellation; `NO_COLOR` removes colour without changing anything else. A flag counts as set when its value is not empty, `0` or `false`.

## Honest limits

- **Static analysis only.** Orion matches rule patterns line by line and uses syntax confirmation, not data-flow or taint analysis.
- **False positives and false negatives are possible.** Treat every finding as a lead to review, not a verdict.
- **Tier-1 languages.** Rules cover Python, JavaScript, TypeScript, Java, Go, C, C++, Rust and configuration files.
- **Not an assessment.** Orion is not a replacement for a cryptographic assessment or a migration plan.

## Built in the open

<!-- commit-graph:begin -->
<a href="https://github.com/profm0r14rty/orion/commit/c3644afefbcd858e5cdff9f7a2555f6791153673" target="_blank" rel="noopener">
<picture>
<source media="(max-width: 600px)" srcset="docs/media/commit-graph-narrow.svg" width="390">
<img src="docs/media/commit-graph.svg" alt="a graph" width="840">
</picture>
</a>

Read from this repository's commit history. Generated by `cargo xtask commit-graph`; later commits appear after the next refresh.
<!-- commit-graph:end -->

## Development

```bash
cargo build --workspace
cargo nextest run --workspace        # or: cargo test --workspace
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
```

Contributions follow [CONTRIBUTING.md](CONTRIBUTING.md); the rule-pack schema and identifier policy live in [docs/RULES.md](docs/RULES.md).

## Credits and license

Copyright 2026 Pratyay Mukherjee.

Licensed under [MIT](LICENSE-MIT) OR [Apache-2.0](LICENSE-APACHE). Orion began as ECDAT, which placed first in the SIH 2026 internal round. Built by Meridian Labs.
