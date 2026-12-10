# Security model

Orion treats every scanned repository as hostile.

- File paths, matched snippets, repository names and URLs are untrusted.
- The terminal renderer sanitises control characters and bidirectional
  overrides before writing a finding.
- JSON, CBOM, SARIF, Markdown and HTML exporters escape their own formats, so a
  path such as `<script>` never becomes markup.
- Remote Git scans accept only an explicit `https://` URL, pass SSRF checks
  before Git runs and clone into a temporary directory.
- The scanner caps file size, skips binary files and never executes scanned
  code.

Orion is offline: it sends no telemetry and performs no update checks. The only
network operation is the explicit `https://` clone described above.

## Reporting a problem

Open a private security advisory through the repository's security page rather
than a public issue when the report includes an exploitable detail.
