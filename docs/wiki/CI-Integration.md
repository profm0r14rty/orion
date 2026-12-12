# CI integration

`orion scan` is built for a pipeline: it reads a directory, writes one payload,
and exits non-zero when a finding reaches `--fail-on`. Run the gate and keep the
CBOM artifact from the same job so the build fails with the evidence attached.

```bash
orion scan . --fail-on high -f cbom -o orion.cbom.json --no-progress
```

`--fail-on` changes the exit status, not the payload: the CBOM still contains
every finding. Quantum-safe findings never count toward the threshold.

## Exit codes

| Exit code | Meaning |
| ---: | --- |
| `0` | Success, and no finding at or above `--fail-on` when it is set. |
| `1` | At least one finding at or above `--fail-on`. |
| `2` | Usage or validation error. |
| `3` | Scan, runtime or unexpected error. |
| `130` | Interrupted with `Ctrl-C`. |

## Choosing --fail-on

| Level | Blocks findings at | Use it when |
| --- | --- | --- |
| `critical` | critical | You are tracking a known legacy estate and only want classically broken or Mosca-critical assets to stop a build. |
| `high` | critical and high | This is the usual CI gate: it blocks broken and high-urgency crypto while leaving medium and low findings visible. |
| `medium` | critical, high and medium | You want a stricter migration gate once the high findings are under control. |
| `low` | every risk level except quantum-safe | You want the build to fail on any quantum-vulnerable finding, usually as an inventory or burn-down gate rather than a day-one policy. |

Start with `high`, then tighten to `medium` as the backlog shrinks. Use
`--exclude GLOB` or a `.orionignore` file to keep generated code and vendored
trees out of the gate rather than lowering the threshold for the whole
repository.

## GitHub Actions

Install the tested source channel, run the scan, upload the CBOM as an artifact
and send the SARIF log to code scanning. The SARIF step runs before the gate so
the annotations exist even when the gate fails. The CBOM upload uses
`if: always()` for the same reason.

```yaml
name: Orion
on: [push, pull_request]

permissions:
  contents: read
  security-events: write

jobs:
  cryptography:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - uses: dtolnay/rust-toolchain@stable

      - name: Install Orion
        run: cargo install --git https://github.com/profm0r14rty/orion orion-scan

      - name: Scan for SARIF
        run: orion scan . -f sarif -o orion.sarif --no-progress

      - name: Upload SARIF
        uses: github/codeql-action/upload-sarif@v3
        with:
          sarif_file: orion.sarif

      - name: Scan and gate
        run: orion scan . --fail-on high -f cbom -o orion.cbom.json --no-progress

      - name: Upload CBOM
        if: always()
        uses: actions/upload-artifact@v4
        with:
          name: orion-cbom
          path: orion.cbom.json
```

If you vendor a checkout instead of installing, build the binary with
`cargo build --release -p orion-scan --bin orion` and call
`./target/release/orion`. The scan flags are the same.

## GitLab CI

GitLab runs the job in a Rust image. The CBOM and SARIF files are ordinary
artifacts; GitLab does not ingest SARIF itself, so hand the file to whatever
viewer or store your instance uses. `when: always` keeps the files even when
the gate fails.

```yaml
orion:
  image: rust:latest
  script:
    - cargo install --git https://github.com/profm0r14rty/orion orion-scan
    - orion scan . -f sarif -o orion.sarif --no-progress
    - orion scan . --fail-on high -f cbom -o orion.cbom.json --no-progress
  artifacts:
    when: always
    paths:
      - orion.cbom.json
      - orion.sarif
```

## Pre-commit hook

A local hook catches a new finding before it reaches CI. The hook scans the
working tree, so it uses the same `.orionignore` and `--exclude` rules as the
pipeline.

```bash
mkdir -p .git/hooks
cat > .git/hooks/pre-commit <<'HOOK'
#!/bin/sh
set -eu
exec orion scan . --fail-on high --no-progress
HOOK
chmod +x .git/hooks/pre-commit
```

The hook's exit status is Orion's, so a finding at or above `high` blocks the
commit. With the [pre-commit](https://pre-commit.com/) framework, use a local
hook with the same command:

```yaml
repos:
  - repo: local
    hooks:
      - id: orion
        name: orion
        entry: orion scan . --fail-on high --no-progress
        language: system
        pass_filenames: false
```
