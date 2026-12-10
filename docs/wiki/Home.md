# Orion

{{version}}

Orion finds quantum-vulnerable cryptography in source code, configuration and
dependency manifests, scores every finding with Mosca's inequality and exports
a CycloneDX 1.6 CBOM. It runs offline as a single Rust binary.

## At a glance

{{readme-block: stats}}

## Start here

- [Getting started](Getting-Started) — install Orion and scan a project.
- [Installation](Installation) — build from source or use a prebuilt package.
- [CLI reference](CLI-Reference) — every command, flag and exit code.
- [Rules reference](Rules-Reference) — the rule families shipped in this build.
- [TUI guide](TUI-Guide) — the dashboard and its keymap.
- [Writing rules](Writing-Rules) — add a detection rule as data.
- [Risk model](Risk-Model) — how Mosca urgency is computed.
- [Output formats](Output-Formats) — pretty, JSON, CBOM, SARIF, Markdown, HTML
  and summary.
- [CI integration](CI-Integration) — gate a pipeline on a risk threshold.
- [Architecture](Architecture) — how the crates fit together.
- [Security model](Security-Model) — hostile repositories, escaping and
  offline behaviour.

## Repository assets

{{asset: docs/media/logo/orion-logo-light.png}}
