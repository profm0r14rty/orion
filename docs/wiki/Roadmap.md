# Roadmap

> **These are plans, not promises.** The list records intent from the V1 playbook. Items can move, change shape or be dropped, and no date on this page is a commitment.

The current build is `{{version}}`. The four items below are the v0.2 planning list.

| Planned item | What it would add | Why it is on the list |
| --- | --- | --- |
| GitHub Action | A first-party action that installs Orion, runs a scan, uploads SARIF and the CBOM, and gates on `--fail-on`. | The [CI integration](CI-Integration) recipes work today, but each repository has to copy the steps. |
| Tier-2 languages | Detection and syntax confirmation beyond the current Python, JavaScript, TypeScript, Java, Go, C, C++, Rust and configuration set. | More repositories become useful without a separate scanner. The exact language list is not fixed. |
| CycloneDX 1.7 flag | An opt-in export for CycloneDX 1.7 once the schema is vendored and validated. | 1.6 stays the default until the 1.7 contract and validation tests are ready. |
| SBOM correlation | Relate manifest findings to components in an existing SBOM. | A CBOM next to an SBOM is more useful when the dependency identities line up. |

## Not planned

Orion stays a local, offline scanner. The roadmap does not add telemetry, update checks or a licence gate. The paid features that need history, remediation plans and teams live in Argus, not in this repository; see [Orion and Argus](Orion-and-Argus).

## How to follow progress

The repository history is the source of truth for what landed. The [architecture](Architecture) page records the current layers, and the [contributing](Contributing) page explains how a change becomes part of the next build.
