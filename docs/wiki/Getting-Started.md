# Getting started

Install Orion, run the bundled demo, scan a fixture and export a CycloneDX 1.6 CBOM.

Install Orion first: [Installation](Installation) covers the tested source install and the planned release channels.

## Run the bundled demo

`orion demo` scans the sample project embedded in the binary, so it needs no network access and no files on disk. The report is the payload on standard output; the one-line warning that the sample is deliberately insecure goes to standard error.

{{run: orion demo}}

## Scan a directory

`orion scan` takes a directory or an explicit `https://` Git URL. This fixture has five files and needs no network access.

{{run: orion scan tests/fixtures/demo_repo}}

## Read one finding field by field

The same scan with `--detail --limit 1` prints the first finding and its recommendation. The RSA row is the useful example: its risk level, algorithm, key size, NIST target and rationale each come from a different field of the finding.

{{run: orion scan tests/fixtures/demo_repo --detail --limit 1}}

| Field | Value in the RSA row | Where it comes from |
| --- | --- | --- |
| Risk level | `CRIT` | The assessed level. `CRIT` is critical, the highest level; the risk panel below the table counts each level. |
| Algorithm | `RSA` | The matched cryptographic algorithm, not the function or library that called it. |
| Key size | `1024` | Key size in bits when the rule could read it from the source. `-` means the size was not visible on the matched line. |
| NIST target | `ML-KEM (FIPS 203)` | The rule's recommended post-quantum replacement. |
| Rationale | `reason:` and `migrate:` lines | Why the algorithm is exposed and what to replace. The same rationale is available from `orion explain`. |

`orion explain` reads the embedded rule pack rather than the scan, so it works without a target. It prints the rule id, family, quantum and classical status, threat horizon, recommendation, FIPS reference and rationale.

{{run: orion explain RSA}}

## Export a CBOM and open it

`-f cbom` writes a CycloneDX 1.6 CBOM instead of the pretty report. `-o` writes the payload to a file; without `-o` the CBOM is the only thing written to standard output.

{{run: orion scan tests/fixtures/demo_repo -f cbom -o target/orion-demo.cbom.json --no-progress}}

Open `target/orion-demo.cbom.json` in an editor or a CBOM viewer. The document starts with `"bomFormat": "CycloneDX"` and `"specVersion": "1.6"`, lists the tool and scan target under `metadata`, and records each finding as a `components[]` entry of type `cryptographic-asset`. `metadata.timestamp` is the only timestamp in the document; set `SOURCE_DATE_EPOCH` to pin it for reproducible output.

## Next steps

- Read the [CLI reference](CLI-Reference) for every command, flag and exit code.
- Read the [rules reference](Rules-Reference) to see what this build detects.
- Read the [TUI guide](TUI-Guide) to explore the same results interactively.
