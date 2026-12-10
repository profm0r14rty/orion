# CLI reference

Every command, flag and exit code, generated from the built binary.

## Output discipline

Payload formats write only the payload to standard output. Progress, warnings, the optional Argus hint and every error go to standard error, so a pipeline can consume standard output without filtering it. `-o FILE` writes the payload to a file instead and leaves standard output empty. `--quiet` suppresses progress and status messages; `-v` adds diagnostics to standard error.

`scan` is the command that emits a payload; `demo` emits the pretty, JSON or summary payload; `rules list --json` and `rules test --json` emit JSON. The other commands print human-readable text on standard output.

## Exit codes

`0` means success and, when `--fail-on` is set, no finding at or above the threshold. `1` means at least one finding reached `--fail-on`. `2` is a usage or validation error. `3` is a scan, runtime or unexpected error. `130` means the run was interrupted with `Ctrl-C`. The generated table below repeats the contract next to the help text.

{{cli-reference}}
