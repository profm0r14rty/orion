# Architecture

Orion is a Rust workspace with a library crate, a binary crate and repository automation. This page describes the layers, the scan data flow, the `Scanner` extension point and the deterministic output contract. The long-form design notes live in [docs/ARCHITECTURE.md](../../docs/ARCHITECTURE.md).

## Layers and crates

| Layer | Crate | Responsibility | Never does |
| --- | --- | --- | --- |
| Core model and rules | `orion-scan-core` | Typed model, embedded TOML rule packs, language detection, the matching engine, risk, recommendations and every exporter. | Terminal, colour or argument-parser code. |
| Scan driver | `orion-scan-core` | Walks the target, applies ignore files and limits, runs scanners per file in parallel, sorts findings and isolates scanner failures. | Print progress or write a payload. |
| Command line | `orion-scan` | `clap` parsing, console rendering, the interactive dashboard, progress and exit codes. Only `src/ui/console.rs` writes to stdout or stderr. | Depend on `orion-scan-core` in reverse. |
| Automation | `xtask` | README blocks, generated assets, the performance report, the commit graph and these wiki pages. | Ship in the `orion` binary. |

`orion-scan-core` never depends on `orion-scan`, so the library stays usable from another product without the CLI. The binary owns the terminal and the process exit-code contract.

## Scan data flow

```mermaid
flowchart TD
    A[orion CLI<br/>orion-scan] --> B[ScanRequest<br/>root, walk limits, scanners]
    B --> C[Walk<br/>ignore files, skip binaries and files over 2 MiB, never follow symlinks]
    C --> D[Per-file scan in parallel<br/>rayon]
    D --> E[RegexScanner<br/>embedded rule packs]
    D --> F[ManifestScanner<br/>Cargo, Go, Maven, npm, PyPI]
    D --> G[CertScanner<br/>X.509 and PEM key blocks]
    E --> H[Findings]
    F --> H
    G --> H
    H --> I[Sort by path, line, rule id<br/>content-hash id as the tie-breaker]
    I --> J[Risk assessment and NIST recommendation]
    J --> K[pretty / JSON / CBOM / SARIF / Markdown / HTML / summary]
```

The walk and the scan driver return data only. Risk scoring and recommendations are a later stage, and the exporters take the finished report. That split is why the library can expose a stable `scan` entry point while the CLI adds presentation.

## The `Scanner` trait

`orion-scan-core::scanner::Scanner` is the public extension point:

- `id()` returns a stable, short identifier such as `regex`.
- `scan_file(&FileContext, &mut Vec<Finding>)` inspects one file and appends findings to the sink.

`FileContext` carries the scan-root-relative path, the absolute path, the detected language and the UTF-8 file text. The paths and text come from the scanned tree, so implementations must treat them as untrusted.

Implementations must be `Send + Sync` and must never print. Findings belong in the sink; the caller owns output and reporting. A scanner that returns an error is skipped for that file, and a scanner that panics is caught by the scan driver and recorded as a skipped file. Neither stops the rest of the scan.

The built-in scanners are the line-oriented `RegexScanner`, the dependency-manifest `ManifestScanner` and the certificate `CertScanner`. External scanners use the same trait and run through the same driver. There are no feature flags, licence checks or capability gates in the core crate: every scanner supplied through `ScanRequest` runs the same way.

## Determinism

The same input produces the same payload bytes:

- Findings are sorted by `(path, line, rule id)`, with the stable finding id as the final tie-breaker.
- Finding ids are content hashes, never random values.
- Paths are scan-root-relative with forward slashes, so a Windows path and a Unix path render the same logical tree.
- The only timestamp in a payload is `metadata.timestamp`, and `SOURCE_DATE_EPOCH` overrides it.
- Rules are compiled once into a shared rule set; the order of files on disk cannot reorder the report.

The tests that pin this are `scan_api_repeated_scans_are_identical`, `scan_api_one_thread_and_eight_threads_are_identical`, `ordering_is_identical_across_runs` and `scan_cli_source_date_epoch_makes_payloads_byte_identical`.

## Trust boundary

Every scanned repository is hostile. The walker does not follow symlinks, the renderers escape control and bidirectional characters, the exporters escape their own formats, and the only network path validates an explicit `https://` URL before Git runs. The [security model](Security-Model) lists each control with the test that proves it, and [docs/ARCHITECTURE.md](../../docs/ARCHITECTURE.md) documents the Git URL checks and clone hardening.
