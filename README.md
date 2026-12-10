<p align="center">
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/media/logo/orion-logo-dark.png" width="520">
  <img src="docs/media/logo/orion-logo-light.png" alt="Orion" width="520">
</picture>
</p>

<h3 align="center">Find the cryptography quantum computers will break.</h3>

<p align="center">Orion scans code, configs and dependencies, scores every finding with Mosca's inequality, names the NIST post-quantum replacement and exports a CycloneDX 1.6 CBOM. Offline. One binary.</p>

<p align="center">
  <a href="#install">Install</a> ·
  <a href="#quick-start">Quick start</a> ·
  <a href="#dashboard">Dashboard</a> ·
  <a href="#documentation">Documentation</a> ·
  <a href="#orion-and-argus">Orion and Argus</a>
</p>

<!-- badges:begin -->
<p align="center">
  <a href="https://github.com/profm0r14rty/orion/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/profm0r14rty/orion/ci.yml?branch=rust&label=CI&labelColor=403D39&style=flat-square" alt="CI: rust"></a>
  <a href="LICENSE-MIT"><img src="https://img.shields.io/static/v1?label=license&message=MIT%20OR%20Apache-2.0&color=CCC5B9&labelColor=403D39&style=flat-square" alt="license: MIT OR Apache-2.0"></a>
  <a href="https://www.rust-lang.org/"><img src="https://img.shields.io/static/v1?label=Rust&message=edition%202024&color=CCC5B9&labelColor=403D39&style=flat-square&logo=rust&logoColor=FFFCF2" alt="Rust: edition 2024"></a>
  <a href="#credits-and-license"><img src="https://img.shields.io/static/v1?label=SIH%202026%20internal%20round&message=1st%20place&color=EB5E28&labelColor=403D39&style=flat-square" alt="SIH 2026 internal round: 1st place"></a>
</p>
<!-- badges:end -->

<!-- ribbon:begin -->
<p align="center">
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/media/ribbon-dark.svg" width="840">
  <img src="docs/media/ribbon-light.svg" alt="Orion at a glance: 22 rules, 9 languages, 7 output formats, 161x faster than ECDAT, offline" width="840">
</picture>
</p>
<!-- ribbon:end -->

<p align="center">
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/media/orion-dashboard-dark.png" width="840">
  <img src="docs/media/orion-dashboard-light.png" alt="Orion dashboard: a Mosca risk panel, a findings table, and a detail pane for the selected finding" width="840">
</picture>
</p>

<!-- commit-graph-strip:begin -->
<a href="https://github.com/profm0r14rty/orion/commit/684c8b3eb06e26561a94baa95ee0034ad7eb6ec4" target="_blank" rel="noopener">
<picture>
<source media="(max-width: 600px)" srcset="docs/media/commit-graph-compact-narrow.svg" width="390">
<img src="docs/media/commit-graph-compact.svg" alt="the graph so far" width="840">
</picture>
</a>
<!-- commit-graph-strip:end -->

## Why Orion

|  |  |  |
| :--- | :--- | :--- |
| **Offline by default.** `orion` is a single Rust binary with its rule packs and demo project statically embedded; it needs no service, database or network and sends no telemetry. | **Measured speed.** The speed line in [What Orion finds](#what-orion-finds) is generated from [`docs/PERFORMANCE.json`](docs/PERFORMANCE.json) by `cargo xtask docs-check`, and those measurements come from `cargo xtask bench` on a pinned corpus. | **Rules are data.** Detection rules are TOML files under `crates/orion-scan-core/rules/`; each carries positive and negative snippets that `orion rules test` runs, and the same self-test gates `orion doctor`. |
| **Deterministic output.** Identical input produces identical bytes: output is sorted by path, line and rule id, identifiers are content hashes, and `SOURCE_DATE_EPOCH` pins the CBOM timestamp. | **Safe on hostile repositories.** Paths, snippets and repository names are untrusted, so the terminal renderer sanitises control characters and bidi overrides, exporters escape their own formats, and URL clones pass SSRF checks before Git runs. | **Native CBOM (CycloneDX 1.6).** Every scan can be exported as a CycloneDX 1.6 CBOM, and the exporter output is validated in tests against the vendored official schema. |

## Install

<!-- install:begin -->
| Channel | One-liner |
| :--- | :--- |
| Shell (Linux, macOS) | `curl --proto '=https' --tlsv1.2 -LsSf https://github.com/profm0r14rty/orion/releases/latest/download/orion-scan-installer.sh \| sh` |
| PowerShell (Windows) | `powershell -ExecutionPolicy Bypass -c "irm https://github.com/profm0r14rty/orion/releases/latest/download/orion-scan-installer.ps1 \| iex"` |
| Homebrew (macOS) | `brew install profm0r14rty/orion/orion-scan` |
| npm | `npm install -g orion-scan` |
| pipx | `pipx install orion-scan` |
| cargo-binstall | `cargo binstall orion-scan` |
| Docker | `docker run --rm -v "$PWD:/src:ro" ghcr.io/profm0r14rty/orion scan /src` |

[`install-smoke.yml`](.github/workflows/install-smoke.yml) runs every row on a clean runner for the release tag under test; a channel is listed only while its job passes. Each archive ships with a `.sha256` file and a GitHub artifact attestation: verify a download with `sha256sum -c <archive>.sha256` (or `shasum -a 256 -c` on macOS) and `gh attestation verify <archive> --repo profm0r14rty/orion`.
<!-- install:end -->

## Quick start

```bash
orion demo                         # scan the bundled sample project
orion scan .                       # scan the current directory
orion scan . -f cbom -o cbom.json  # write a CycloneDX 1.6 CBOM
orion explain RSA                  # explain an algorithm in plain English
```

<p align="center">
  <img src="docs/media/orion-tour.gif" alt="Terminal recording: orion demo, orion scan on a sample repository, and orion explain RSA" width="840">
</p>

## Dashboard

`orion tui` opens a full-screen dashboard with dark and light themes taken from the Orion logo. It shows the Mosca risk panel, the findings table and a detail pane, and `--no-motion` or `ORION_REDUCED_MOTION=1` turns animation off.

<p align="center">
  <img src="docs/media/orion-tui.gif" alt="Terminal recording: the Orion dashboard with findings, tabs, theme switching and the help overlay" width="840">
</p>

<p align="center"><code>?</code> help · <code>/</code> filter · <code>Tab</code> switch tab · <code>Enter</code> detail · <code>e</code> export · <code>t</code> theme · <code>q</code> quit</p>

<details>
<summary>Full keymap</summary>

| Scope | Key | Action |
| --- | --- | --- |
| Everywhere | `q` | Quit |
| Everywhere | `Ctrl-C` | Quit (interrupt) |
| Everywhere | `?` | Toggle help |
| Everywhere | `t` | Cycle theme |
| Everywhere | `m` | Toggle motion |
| Everywhere | `Ctrl-P` | Command palette |
| Splash | `Enter` | Scan the target |
| Splash | `d` | Scan the demo project |
| Splash | `h` | Recent scans |
| Splash | `Ctrl-O` | Browse folders |
| Scanning | `Esc` | Cancel the scan |
| Scanning | `r` | Retry the scan |
| Scanning | `b` | Back to the start |
| Dashboard | `Esc` | Close the overlay |
| Dashboard | `Enter` | Open row / detail pane |
| Dashboard | `Left` | Slider: minus one year (Mosca) |
| Dashboard | `Right` | Slider: plus one year (Mosca) |
| Dashboard | `0` | Reset the what-if sliders (Mosca) |
| Dashboard | `1` | Tab: Findings |
| Dashboard | `2` | Tab: Algorithms |
| Dashboard | `3` | Tab: Files |
| Dashboard | `4` | Tab: Mosca |
| Dashboard | `5` | Tab: Rules |
| Dashboard | `j` | Move down |
| Dashboard | `Down` | Move down |
| Dashboard | `k` | Move up |
| Dashboard | `Up` | Move up |
| Dashboard | `g` | First finding |
| Dashboard | `Home` | First finding |
| Dashboard | `G` | Last finding |
| Dashboard | `End` | Last finding |
| Dashboard | `PgUp` | Page up |
| Dashboard | `PgDn` | Page down |
| Dashboard | `Tab` | Next enabled tab |
| Dashboard | `Shift-Tab` | Previous enabled tab |
| Dashboard | `f` | Cycle the risk filter |
| Dashboard | `s` | Cycle the sort order |
| Dashboard | `n` | New scan |
| Dashboard | `r` | Rescan (keep filters and tab) |
| Dashboard | `e` | Export the results |
| Dashboard | `/` | Filter rows (case-insensitive) |
| Dashboard | `y` | Copy file:line |

</details>

## What Orion finds

<!-- stats:begin -->
- rules: 22 across 8 families — asymmetric-encryption, hash, key-exchange, pqc-kem, pqc-signature, signature, symmetric-encryption, tls-protocol
- languages: 9 — python, javascript, typescript, java, go, c, cpp, rust, config
- manifest ecosystems: 5 — cargo, go, maven, npm, pypi
- output formats: 7 — pretty, json, cbom, sarif, markdown, html, summary
- speed: 161.5× faster than the Python ECDAT on the large corpus (5725 files)
<!-- stats:end -->

| Layer | What Orion looks at |
| --- | --- |
| Source code | Python, JavaScript, TypeScript, Java, Go, C, C++ and Rust, matched line by line and confirmed against the syntax tree where supported. |
| Dependency manifests | Cargo, Go modules, Maven, npm and PyPI manifests, matched against the embedded cryptography-library map. |
| TLS and SSH configuration | nginx and OpenSSL protocol and cipher directives, plus OpenSSH host-key and key-exchange algorithms. |
| Certificates and key files | X.509 certificates (PEM or DER) plus PEM private-key blocks, with certificate public-key and signature algorithms extracted. |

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

## Use in CI

`orion scan . --fail-on high` exits non-zero when a finding reaches the threshold. Add `-f cbom -o orion.cbom.json` to keep a machine-readable record.

| Exit code | Meaning |
| ---: | --- |
| `0` | Success, and no finding at or above `--fail-on` when it is set. |
| `1` | At least one finding at or above `--fail-on`. |
| `2` | Usage or validation error. |
| `3` | Scan, runtime or unexpected error. |
| `130` | Interrupted with `Ctrl-C`. |

<details>
<summary>Example GitHub Actions workflow</summary>

```yaml
name: Orion
on: [push, pull_request]
jobs:
  cbom:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - run: curl --proto '=https' --tlsv1.2 -LsSf https://github.com/profm0r14rty/orion/releases/latest/download/orion-scan-installer.sh | sh
      - run: orion scan . --fail-on high -f cbom -o orion.cbom.json
      - uses: actions/upload-artifact@v4
        with:
          name: orion-cbom
          path: orion.cbom.json
```

</details>

## Orion and Argus

| Capability | Orion | Argus |
| --- | :---: | :---: |
| Local scan | Yes | Yes |
| Mosca risk scoring | Yes | Yes |
| NIST post-quantum targets | Yes | Yes |
| All output formats | Yes | Yes |
| CI gate | Yes | Yes |
| History and drift | — | Yes |
| Remediation plans | — | Yes |
| Multi-repo and teams | — | Yes |
| Compliance packs | — | Yes |

Orion is the free, open-source tier of [Argus](https://meridian-lab-argus.vercel.app/), Meridian Labs' commercial scanner. Orion contains no license checks and no paid gates.

## Privacy and trust

- **Offline except an explicit clone.** Local scans never touch the network; the only network access is `git clone` for an `https://` URL target.
- **No telemetry, no update checks.** Orion does not phone home, count runs or look for a newer version.
- **Hostile content stays inert.** Paths, snippets and repository names from scanned targets are attacker-controlled; the terminal renderer sanitises control characters and bidi overrides, and every exporter escapes its own format.
- **One optional hint.** On an interactive terminal the pretty report may end with one line naming Argus; set `ORION_NO_HINTS=1` to silence it.

## Honest limits

- **Static analysis only.** Orion matches rule patterns line by line and uses syntax confirmation, not data-flow or taint analysis.
- **False positives and false negatives are possible.** Treat every finding as a lead to review, not a verdict.
- **Tier-1 languages.** Rules cover Python, JavaScript, TypeScript, Java, Go, C, C++, Rust and configuration files.
- **Not an assessment.** Orion is not a replacement for a cryptographic assessment or a migration plan.

## FAQ

<details>
<summary>Does Orion send data anywhere?</summary>

No. A local scan makes no network calls, and there is no telemetry or update check. The only network access happens when you explicitly ask Orion to clone an `https://` repository, and that URL is validated before Git runs.
</details>

<details>
<summary>Why did a rule not fire?</summary>

Rules match line by line and then apply syntax confirmation. A hit can be missed when the file is in an unsupported language, is ignored by `.gitignore` or a default skip directory, is binary, or is larger than the default size cap. Run `orion rules show ORION-ASYM-001` to inspect a rule and its snippets, and `orion demo` to see the scanner working on the bundled sample.
</details>

<details>
<summary>How do I add a rule?</summary>

Add a TOML rule file under `crates/orion-scan-core/rules/`, following the schema in [docs/RULES.md](docs/RULES.md). Every rule needs at least one positive and one negative test; run `orion rules test` to execute them.
</details>

<details>
<summary>Do I need Argus?</summary>

No. Orion is a complete standalone scanner with no license checks. Argus is optional and adds history, remediation planning and team-scale features.
</details>

<details>
<summary>Why do I see boxes instead of bars on Windows?</summary>

The Windows console font lacks the block glyphs the bars use. Set `ORION_ASCII=1` to render with plain ASCII, or use Windows Terminal, whose default font includes the block characters.
</details>

<details>
<summary>How do I silence the Argus line?</summary>

Set `ORION_NO_HINTS=1`. The pretty report then omits the single optional line that names Argus.
</details>

## Documentation

- [Home](https://github.com/profm0r14rty/orion/wiki/Home)
- [Getting Started](https://github.com/profm0r14rty/orion/wiki/Getting-Started)
- [Installation](https://github.com/profm0r14rty/orion/wiki/Installation)
- [CLI Reference](https://github.com/profm0r14rty/orion/wiki/CLI-Reference)
- [Rules Reference](https://github.com/profm0r14rty/orion/wiki/Rules-Reference)
- [TUI Guide](https://github.com/profm0r14rty/orion/wiki/TUI-Guide)
- [Writing Rules](https://github.com/profm0r14rty/orion/wiki/Writing-Rules)
- [Risk Model](https://github.com/profm0r14rty/orion/wiki/Risk-Model)
- [Output Formats](https://github.com/profm0r14rty/orion/wiki/Output-Formats)
- [CI Integration](https://github.com/profm0r14rty/orion/wiki/CI-Integration)
- [Architecture](https://github.com/profm0r14rty/orion/wiki/Architecture)
- [Security Model](https://github.com/profm0r14rty/orion/wiki/Security-Model)

## Built in the open

<!-- commit-graph:begin -->
<a href="https://github.com/profm0r14rty/orion/commit/684c8b3eb06e26561a94baa95ee0034ad7eb6ec4" target="_blank" rel="noopener">
<picture>
<source media="(max-width: 600px)" srcset="docs/media/commit-graph-narrow.svg" width="390">
<img src="docs/media/commit-graph.svg" alt="Commit history of the Orion repository from the first ECDAT commit to today" width="840">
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
cargo xtask docs-check
```

The rule-pack schema and identifier policy live in [docs/RULES.md](docs/RULES.md).

## Contributing and security

Contributions follow [CONTRIBUTING.md](CONTRIBUTING.md). Report vulnerabilities through [SECURITY.md](SECURITY.md), not a public issue.

## Credits and license

Copyright 2026 Pratyay Mukherjee.

Licensed under [MIT](LICENSE-MIT) OR [Apache-2.0](LICENSE-APACHE). Orion began as ECDAT, which placed first in the SIH 2026 internal round. Built by Meridian Labs.

<p align="center">
  <img src="docs/media/logo/orion-mark.png" alt="Orion mark" width="48">
  <br>
  Built by Meridian Labs
</p>
