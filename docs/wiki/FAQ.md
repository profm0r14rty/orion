# FAQ

Short answers to the questions that come up before the first scan. For a symptom you can see on screen, use [Troubleshooting](Troubleshooting).

## Does Orion send data anywhere?

No. A local scan makes no network calls. There is no telemetry and no update check. The only network access is an explicit `https://` Git URL scan, and that URL is validated before Git runs. See the [security model](Security-Model).

## Do I need Argus?

No. Orion is a complete standalone scanner with no licence checks. Argus adds history, remediation planning and team features; see [Orion and Argus](Orion-and-Argus).

## What is a CBOM?

A CycloneDX 1.6 Cryptography Bill of Materials. Orion records each finding as a `cryptographic-asset` component and keeps Orion-specific fields under the `orion:` property prefix. The contract is in [Output formats](Output-Formats).

## Which languages does Orion scan?

Python, JavaScript, TypeScript, Java, Go, C, C++, Rust and configuration files. It also reads Cargo, Go, Maven, npm and PyPI manifests, TLS and SSH configuration, X.509 certificates and PEM key blocks. The current rule set is in the [rules reference](Rules-Reference).

## Why did a rule not fire?

The file may be ignored, binary, over the 2 MiB cap, in an unsupported language, or the rule may be disabled in `.orion.toml`. The [Troubleshooting](Troubleshooting) page has the full checklist and the commands that show a rule and its snippets.

## Why do I see boxes instead of bars on Windows?

The Windows console font is missing the block glyphs. Set `ORION_ASCII=1`, or use Windows Terminal, whose default font includes them. More in [Troubleshooting](Troubleshooting).

## Why is there no colour when I pipe the output?

Colour is disabled when standard output is not a terminal, which is what a pipe or a file redirect looks like. Run the command in a terminal, or force ANSI with `CLICOLOR_FORCE=1` if the consumer understands it. Payload formats are plain by design, so a CBOM or SARIF pipe is never colourised.

## How do I add a rule?

Add a TOML file under `crates/orion-scan-core/rules/`, following the schema in [docs/RULES.md](../../docs/RULES.md). Every rule needs at least one positive and one negative snippet. The step-by-step tutorial is [Writing rules](Writing-Rules).

## What are the exit codes?

`0` success, `1` a finding at or above `--fail-on`, `2` usage or validation error, `3` scan or runtime error, and `130` interrupted with `Ctrl-C`. The [CLI reference](CLI-Reference) repeats the table next to the generated help.

## Is the output deterministic?

Yes. Findings are sorted by path, line and rule id, ids are content hashes, and `SOURCE_DATE_EPOCH` pins the only timestamp in a payload. See [Architecture](Architecture).
