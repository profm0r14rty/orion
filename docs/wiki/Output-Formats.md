# Output formats

`orion scan -f <format>` accepts:

| Format | What it writes |
| --- | --- |
| `pretty` | Human-readable terminal report (the default). |
| `json` | The full scan report. |
| `cbom` | A CycloneDX 1.6 CBOM. |
| `sarif` | SARIF 2.1.0 results. |
| `markdown` | A Markdown report. |
| `html` | A self-contained HTML report. |
| `summary` | The risk rollup used by dashboards. |

Payload formats write only the payload to standard output; progress, warnings
and errors go to standard error. Use `-o FILE` to write the payload to a file.

```bash
orion scan . -f cbom -o cbom.json
orion scan . -f sarif -o orion.sarif
```

CBOM identifiers are content hashes and output is sorted by path, line and rule
identifier. `SOURCE_DATE_EPOCH` pins the one timestamp in the document.
