# Getting started

Scan the bundled sample project first. It is deliberately insecure and needs
no network access.

```bash
orion demo
```

Then scan a directory of your own:

```bash
orion scan .
```

Write a CycloneDX 1.6 CBOM when the scan looks right:

```bash
orion scan . -f cbom -o cbom.json
```

## The binary in this build

{{run: orion version}}

## Next steps

- Read the [CLI reference](CLI-Reference) for every command.
- Read the [rules reference](Rules-Reference) to see what is detected.
- Read the [TUI guide](TUI-Guide) for the interactive dashboard.
