# Troubleshooting

Real symptoms, their causes and the fix. Start with the table, then follow the detail below.

| Symptom | Cause | Fix |
| --- | --- | --- |
| Boxes instead of bars on Windows | The console font lacks the block glyphs. | Set `ORION_ASCII=1`, or use Windows Terminal. |
| `orion tui needs an interactive terminal` | Standard input or output is not a TTY, for example a pipe, a redirect or CI. | Run `orion tui` in a real terminal; use `orion scan` with a payload format for automation. |
| No colour in a pipe | Colour is disabled when standard output is not a terminal. | Run in a terminal, or set `CLICOLOR_FORCE=1` when the consumer understands ANSI. |
| A rule does not fire | The file is ignored, binary, too large, in an unsupported language, or the rule is disabled. | Check `.orionignore`, the size cap, the language and `.orion.toml`; inspect the rule with `orion rules show`. |
| Exit code `1`, `2`, `3` or `130` | A gate failure, a usage error, a runtime error or an interrupt. | Read the exit-code table below and the stderr message. |
| `orion rules test` fails | A snippet does not match its expected lines, or a negative snippet matches. | Run that one rule, inspect its snippets, and fix the regex or the expectation. |

## Windows shows boxes instead of bars

The pretty report uses block glyphs for bars. A console font that lacks those glyphs displays replacement boxes. Set the ASCII mode for that terminal:

```bash
ORION_ASCII=1 orion scan .
```

Windows Terminal with a font that includes block characters also fixes it. `ORION_ASCII=1` is the safe choice for scripts and older consoles.

## `orion tui needs an interactive terminal`

The dashboard needs both standard input and standard output to be terminals. A pipe, a file redirect, a CI job or a shell that captures the output fails that check, and Orion exits with the usage code rather than drawing a broken screen.

Run the command directly in an interactive terminal. For automation, use a payload format instead:

```bash
orion scan . -f json
orion scan . -f sarif -o orion.sarif
```

## No colour in a pipe

Orion disables colour when standard output is not a terminal. That is deliberate: a piped payload should not contain escape sequences. If you are piping the pretty report to a pager that understands ANSI, force colour with `CLICOLOR_FORCE=1`. `NO_COLOR` and `--no-color` always win over a forced colour.

Payload formats (`json`, `cbom`, `sarif`, `markdown`, `html`, `summary`) never contain terminal colour, so there is nothing to restore there.

## A rule does not fire

Rules match line by line and then apply syntax confirmation where the language supports it. A miss is usually one of these:

- **The path is ignored.** `.gitignore`, `.orionignore` and the default skip directories such as `target`, `node_modules`, `venv` and `.git` are removed before scanning.
- **The file is binary or too large.** Binary files are skipped, and files larger than 2 MiB are skipped by default. Raise the cap with `--max-file-size MB` when a larger text file is intentional.
- **The language is unsupported.** Detection uses the extension, a known configuration path or a shebang. A file with no recognised language has no regex scanner input.
- **The rule is disabled.** Check `.orion.toml` for a disabled rule id.
- **The context is not code.** Syntax confirmation downgrades a match in a comment or an unrelated string; it does not invent one.
- **The line does not match.** Rules assume single-line context and the `regex` crate has no lookaround or backreferences.

Inspect the rule and its snippets:

```bash
orion rules show ORION-ASYM-001
orion rules test ORION-ASYM-001
```

`orion demo` proves the engine and the embedded rule pack are working. `orion doctor` prints the rule count and checks the local environment.

## Exit codes

| Exit code | Meaning | What to do |
| ---: | --- | --- |
| `0` | Success, and no finding at or above `--fail-on` when it is set. | Nothing. |
| `1` | At least one finding is at or above `--fail-on`. | Review the findings, or lower the gate if the policy allows it. |
| `2` | Usage or validation error. | Read the stderr message; check the command, flags, path, URL or config key. |
| `3` | Scan, runtime or unexpected error. | Read the stderr message; a missing or unreadable target is the common cause. |
| `130` | Interrupted with `Ctrl-C`. | Rerun when ready. |

The same contract is repeated in the [CLI reference](CLI-Reference).

## `orion rules test` fails

The self-test runs the snippets embedded in the rule pack. A failure means a positive snippet no longer matches on the expected line, or a negative snippet now matches.

1. Run the single rule to see the failing snippet, for example `orion rules test ORION-CFG-007`.
2. Inspect the rule with `orion rules show ORION-CFG-007`.
3. Fix the regex or the `expect` line numbers, or make the negative snippet unambiguous.
4. Rebuild if you edited a pack under `crates/orion-scan-core/rules/`; the rules are embedded at build time.
5. Run `orion rules test` for the whole pack and `cargo xtask docs-check` before opening a change.

Never relax a snippet to hide a real miss. If a rule's match or classification changes, say so in the change description and update its tests and the changelog.
