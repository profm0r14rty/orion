# CI integration

`orion scan . --fail-on high` exits 1 when any finding reaches the threshold, so
a pipeline can gate on it. Add `-f cbom -o orion.cbom.json` to keep a
machine-readable record.

```bash
orion scan . --fail-on high -f cbom -o orion.cbom.json
```

## GitHub Actions example

```yaml
name: Orion
on: [push, pull_request]
jobs:
  cbom:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - uses: dtolnay/rust-toolchain@stable
      - run: cargo install --git https://github.com/profm0r14rty/orion orion-scan
      - run: orion scan . --fail-on high -f cbom -o orion.cbom.json
      - uses: actions/upload-artifact@v4
        with:
          name: orion-cbom
          path: orion.cbom.json
```

The exit codes are listed in the [CLI reference](CLI-Reference).
