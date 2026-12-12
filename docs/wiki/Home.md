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
| [Installation](Installation) | Channels, prerequisites, verification, upgrades and uninstalls. |
| [TUI guide](TUI-Guide) | The dashboard screens, tabs, themes, motion and keymap. |
| [FAQ](FAQ) | Short answers about telemetry, Argus, languages, CBOM and determinism. |
| [Troubleshooting](Troubleshooting) | Boxes on Windows, TUI terminal errors, piped colour, rules that miss and exit codes. |

### Reference

| Page | What it covers |
| --- | --- |
| [CLI reference](CLI-Reference) | Every command, flag and exit code, generated from the parser. |
| [Rules reference](Rules-Reference) | The rule families embedded in this build and their NIST targets. |
| [Output formats](Output-Formats) | Pretty, JSON, CBOM, SARIF, Markdown, HTML and summary output. |
| [Risk model](Risk-Model) | Quantum-vulnerable, classically broken and Mosca urgency, kept as separate concepts. |

### Operate

| Page | What it covers |
| --- | --- |
| [CI integration](CI-Integration) | Gating a pipeline on `--fail-on` and keeping a CBOM artifact. |
| [Performance](Performance) | Measured speed on the pinned corpus, regenerated from the benchmark report, with its limits. |
| [Security model](Security-Model) | The threat model, the test that proves each mitigation, and the offline guarantee. |

### Project

| Page | What it covers |
| --- | --- |
| [Architecture](Architecture) | The layers, the scan data flow, the `Scanner` trait and determinism. |
| [Writing rules](Writing-Rules) | Adding a TOML rule with positive and negative test snippets. |
| [Roadmap](Roadmap) | The v0.2 planning list, labelled as plans rather than promises. |
| [Contributing](Contributing) | Build, test, add a rule and sign off the DCO. |
| [Orion and Argus](Orion-and-Argus) | The free line, the commercial features and the no-licence-check promise. |
| [Brand](Brand) | Logo files, palette tokens, usage rules and the trademark note. |
