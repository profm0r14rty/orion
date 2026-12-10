# Architecture

Orion is split into a library crate and a binary crate.

- `orion-scan-core` owns the typed model, rule loading, the matching engine,
  risk assessment, recommendation lookup and every exporter. It has no
  terminal, colour or argument-parser code.
- `orion-scan` owns the command-line parser, rendering, the interactive
  dashboard and process exit codes.
- `xtask` owns repository automation, including generating assets, README
  blocks and these wiki pages.

## Scan path

1. Walk the target directory and read each file once.
2. Validate UTF-8 and skip binaries and oversized files.
3. Prefilter with the rule needles, then run compiled regular expressions.
4. Confirm supported languages against the syntax tree where available.
5. Score each finding, attach a NIST migration recommendation and sort the
   report deterministically.

The `Scanner` trait is the extension point for additional scanners such as
dependency manifests and certificate files. See the [security model](Security-Model)
for the trust boundary.
