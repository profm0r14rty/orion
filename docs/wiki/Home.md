# Orion

Offline quantum-vulnerable cryptography scanning, Mosca risk scoring and CycloneDX 1.6 CBOM export in one Rust binary.

{{asset: docs/media/logo/orion-logo-light.png}}

Orion finds quantum-vulnerable cryptography in source code, configuration and dependency manifests. It scores every finding with Mosca's inequality, names the NIST post-quantum replacement and exports a CycloneDX 1.6 CBOM. It runs offline as a single Rust binary with its rule packs and demo project embedded.

Current version:

{{version}}

## Start here

| If you want to | Read |
| --- | --- |
| Install Orion | [Installation](Installation) |
| Run a first scan | [Getting started](Getting-Started) |
| Open the dashboard | [TUI guide](TUI-Guide) |

## Page map

### Learn

| Page | What it covers |
| --- | --- |
| [Getting started](Getting-Started) | Install Orion and walk through the demo, a real scan, `explain` and a CBOM export. |
| [Risk model](Risk-Model) | Quantum-vulnerable, classically broken and Mosca urgency, kept as separate concepts. |
| [Architecture](Architecture) | The library and binary crates, the scan path and the `Scanner` extension point. |

### Reference

| Page | What it covers |
| --- | --- |
| [CLI reference](CLI-Reference) | Every command, flag and exit code, generated from the parser. |
| [Rules reference](Rules-Reference) | The rule families embedded in this build and their NIST targets. |
| [Output formats](Output-Formats) | Pretty, JSON, CBOM, SARIF, Markdown, HTML and summary output. |
| [Security model](Security-Model) | How hostile paths, snippets and repository names are handled. |

### Operate

| Page | What it covers |
| --- | --- |
| [Installation](Installation) | Channels, prerequisites, verification, upgrades and uninstalls. |
| [TUI guide](TUI-Guide) | The dashboard screens, tabs, themes, motion and keymap. |
| [CI integration](CI-Integration) | Gating a pipeline on `--fail-on` and keeping a CBOM artifact. |

### Contribute

| Page | What it covers |
| --- | --- |
| [Writing rules](Writing-Rules) | Adding a TOML rule with positive and negative test snippets. |
