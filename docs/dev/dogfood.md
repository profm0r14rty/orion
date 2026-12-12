# Dogfood scan

Orion scans its own repository in CI so a new weak-crypto finding in the
product source fails the build. The `dogfood` job runs:

```bash
cargo run -p orion-scan -- scan . --fail-on high
```

`orion scan` takes a single target. The scan root is therefore the repository,
and the root `.orionignore` narrows the tree to the product source (`crates`,
`xtask`, `scripts`) plus the repository metadata files. `.orion.toml` sets the
same `fail_on = "high"` threshold so a local `orion scan .` matches CI.

## What is not scanned

The paths below are deliberately outside the dogfood surface: their contents
are test data, rule data or reference material, so a finding there is expected
noise rather than a defect.

| Path | Why it is excluded |
| --- | --- |
| `tests/fixtures/`, `tests/golden/` | Deliberately weak and hostile test corpora. |
| `legacy/` | Read-only Python ECDAT reference until cutover. |
| `crates/orion-scan-core/rules/` | Rule data: every pack names the algorithms it detects. |
| `docs/`, `assets/` | Documentation and branding that discuss algorithms on purpose. |
| `target/` | Cargo build output. |
| `scripts/convert_signatures.py` | One-shot legacy-to-rule converter. Its payload is algorithm names, regexes and snippets — the same data as the rule packs — with no runtime crypto. |

## Remaining findings

The current scan reports seven findings and no critical, high, medium or low
risk. All seven are quantum-safe ML-KEM detections in Orion's own rule-library
and manifest tests: they exercise the scanner's recognition of the algorithm
that replaces RSA and ECC, so they are expected and need no action. There are
zero actionable rows.

| File | Line | Rule | Why it is acceptable |
| --- | ---: | --- | --- |
| `crates/orion-scan-core/src/rules/library.rs` | 393 | `ORION-PQC-001` | Test asserts the embedded PyPI/Cargo library map recognises the `ml_kem` crate; ML-KEM is quantum-safe. |
| `crates/orion-scan-core/tests/manifest.rs` | 192 | `ORION-PQC-001` | `manifest_cargo_toml_reads_dependency_tables_without_package_metadata` looks up the `ml-kem` dev-dependency finding. |
| `crates/orion-scan-core/tests/manifest.rs` | 193 | `ORION-PQC-001` | Same test asserts the `ml-kem` dependency line number. |
| `crates/orion-scan-core/tests/manifest.rs` | 194 | `ORION-PQC-001` | Same test asserts `ml-kem` is not quantum-vulnerable. |
| `crates/orion-scan-core/tests/manifest.rs` | 221 | `ORION-PQC-001` | `manifest_cargo_lock_reads_package_names` looks up the `ml-kem` package finding from a Cargo.lock fixture. |
| `crates/orion-scan-core/tests/manifest.rs` | 222 | `ORION-PQC-001` | Same test asserts the `ml-kem` package line number. |
| `crates/orion-scan-core/tests/manifest.rs` | 223 | `ORION-PQC-001` | Same test asserts `ml-kem` is not quantum-vulnerable. |
