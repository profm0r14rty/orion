# Output formats

`orion scan -f <format>` writes one document per run. Every payload format
writes only the payload to standard output; progress, warnings and errors go to
standard error. `-o FILE` writes the payload to a file and leaves standard
output empty.

| Format | What it writes | Use it when |
| --- | --- | --- |
| `pretty` | Human-readable terminal report; the default. | You are reading the result in a terminal or want the risk panel and finding table. |
| `json` | The complete scan report as JSON. | Your own tooling needs every finding, risk number and recommendation field. |
| `cbom` | A CycloneDX 1.6 CBOM. | You need a cryptographic asset inventory for a CBOM viewer, Argus ingest or a compliance record. |
| `sarif` | SARIF 2.1.0 results. | GitHub code scanning or another SARIF viewer should annotate the changed lines. |
| `markdown` | A summary table plus one section per risk level. | You want a report in a pull-request comment, an issue or a docs page. |
| `html` | A self-contained HTML document with inline CSS. | You want one file to open in a browser or attach to a report without a server. |
| `summary` | The risk rollup with counts and the top five urgency findings. | A dashboard needs the legacy ECDAT-compatible summary shape. |

```bash
orion scan . -f cbom -o orion.cbom.json
orion scan . -f sarif -o orion.sarif
```

## CBOM field mapping

The CBOM is a CycloneDX 1.6 BOM. The envelope and the per-finding component
map onto Orion's model as follows.

| CBOM field | Orion value |
| --- | --- |
| `bomFormat` | `"CycloneDX"`. |
| `specVersion` | `"1.6"`. |
| `serialNumber` | `urn:uuid:<UUIDv5>` over the sorted finding IDs. The same finding set gives the same serial. |
| `version` | `1`. |
| `metadata.timestamp` | The scan time, or `SOURCE_DATE_EPOCH` when it is set. |
| `metadata.tools.components[0]` | Type `application`, name `orion`, version from the build. |
| `metadata.component` | Type `application`, name equal to the scan target. |
| `components[]` | One component per scored finding, sorted by `(path, line, rule id)`. |
| `components[].type` | `cryptographic-asset`. |
| `components[].bom-ref` | The finding ID: `orf_` plus the first 16 hex characters of SHA-256 over the rule ID, path, line and matched text. |
| `components[].name` | The matched algorithm name (the rule name). |
| `cryptoProperties.assetType` | `algorithm`, `certificate`, `protocol` or `related-crypto-material`. |
| `cryptoProperties.algorithmProperties.primitive` | Present only when `assetType` is `algorithm`; a legacy keyword classifier maps the name to an official primitive, or `unknown`. |
| `cryptoProperties.algorithmProperties.parameterSetIdentifier` | The key size as a string when it is known; omitted when it is not. Never `null` and never a number. |
| `evidence.occurrences[0].location` | The scan-root-relative path with forward slashes. |
| `evidence.occurrences[0].line` | The one-based line number. |
| `properties[]` | Six `orion:` properties, plus six `ecdat:` mirrors when compat is on. |

Paths, algorithm names and property values come from scanned content. Treat
them as opaque strings when you consume the CBOM; the exporter escapes them but
does not make them trusted.

## Property names

Orion always emits these six names:

| `orion:` property | Value |
| --- | --- |
| `orion:riskLevel` | `critical`, `high`, `medium`, `low` or `quantum-safe`. |
| `orion:quantumVulnerable` | `"true"` or `"false"`, lowercase. |
| `orion:classicallyBroken` | `"true"` or `"false"`, lowercase. |
| `orion:confidence` | The detection confidence as a string, for example `"1.0"` or `"0.6"`. |
| `orion:recommendedAlgorithm` | The rule's recommended replacement, for example `ML-KEM (FIPS 203)`. |
| `orion:fipsReference` | The normative reference, for example `FIPS 203`. |

During 0.x, `--compat ecdat` is on by default. It adds the six legacy names
`ecdat:riskLevel`, `ecdat:quantumVulnerable`, `ecdat:classicallyBroken`,
`ecdat:confidence`, `ecdat:recommendedAlgorithm` and `ecdat:fipsReference`,
with values identical to their `orion:` counterparts. `--compat none` emits
only the `orion:` set. All property values are JSON strings; booleans are the
strings `"true"` and `"false"`, not JSON booleans.

## Determinism and SOURCE_DATE_EPOCH

Components are sorted by `(path, line, rule id)` with the finding ID as the
final tie-breaker. `bom-ref` is a content hash, `serialNumber` is a UUIDv5 over
the sorted finding IDs, and paths are scan-root-relative. No random UUID, scan
counter or host name appears in a payload.

`metadata.timestamp` is the only volatile field in the CBOM. Set
`SOURCE_DATE_EPOCH` to an integer number of seconds to replace it and make the
document byte-for-byte reproducible:

```bash
SOURCE_DATE_EPOCH=0 orion scan . -f cbom -o orion.cbom.json
```

Without the variable, the timestamp is the scan time. The rendered form is UTC
with a `Z` suffix, for example `2026-01-01T00:00:00Z`. The JSON, SARIF,
Markdown, HTML and summary payloads contain no timestamp of their own.

## SARIF levels

SARIF results use the standard `level` field:

| Risk level | SARIF `level` |
| --- | --- |
| critical | `error` |
| high | `error` |
| medium | `warning` |
| low | `note` |

Quantum-safe findings are omitted from the SARIF log because they are not
actionable alerts. Each result carries the rule ID, a message with the
algorithm and risk level, a scan-root-relative percent-encoded artifact URI, a
region with the start line and column, and the finding ID in
`partialFingerprints.orionFindingId`. The driver advertises rules with the same
IDs, so a SARIF viewer can group results by rule.
