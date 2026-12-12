# Orion architecture

Orion is a two-crate workspace plus automation:

| Crate | Role |
| --- | --- |
| `orion-scan-core` | Library: model, rule packs, file walker, matching engine, risk, recommendations, exporters and the public `scan` entry point. Contains no terminal, colour or `clap` code. |
| `orion-scan` | Binary: argument parsing, console rendering and exit codes. Only `src/ui/console.rs` writes to stdout or stderr. |
| `xtask` | Repository automation (`cargo xtask ...`). |

The scanning hot path is: walk a directory tree (symlinks not followed, binaries
and files above the size cap skipped), match precompiled rules with an
Aho-Corasick prefilter, optionally refine findings with AST context, then score
risk and emit a deterministic payload.

## Git URL ingestion

`orion-scan-core/src/git_url.rs` is the only network-capable code path. All
checks run before Git starts.

### URL validation

`validate_git_url(url, resolver, allowlist)`:

1. Rejects a URL whose first non-whitespace character is `-` (argument
   injection).
2. Parses the URL and requires the `https` scheme. `http`, `file`, `ssh`,
   `git` and scheme-less inputs are refused.
3. Rejects any userinfo (credentials in the URL).
4. Allows only port `443` (an absent port or an explicit `:443`), rejecting
   every other port.
5. Requires a host. An optional allowlist from `ORION_GIT_ALLOWED_HOSTS`
   (comma-separated, case-insensitive) may further restrict hostnames.
6. Resolves the host through the injected `Resolver` trait and rejects the URL
   if **any** returned address is:
   - private, loopback, link-local (including `169.254.169.254`),
   - multicast, unspecified, broadcast or documentation,
   - IPv6 unique-local or link-local,
   - an IPv4-mapped IPv6 form of any of the above,
   - or another special-purpose range (`0.0.0.0/8`, CGNAT, IETF
     assignments, benchmarking, reserved space, IPv6 site-local).

An allowlist can only narrow the set of hosts; it is checked in addition to,
never instead of, the address checks. Validation is offline-testable because
tests supply a fake `Resolver`.

### Clone hardening

`build_clone_invocation` is a pure function that assembles the exact command
line. It is unit-tested without running Git. The command is:

```
git clone --depth 1 --single-branch --no-tags --no-recurse-submodules \
    -c protocol.file.allow=never \
    -c core.hooksPath=/dev/null \
    -c transfer.fsckObjects=true \
    -c http.curloptResolve=<host>:443:<validated-ip> \
    -- <url> <tempdir>
```

with `GIT_TERMINAL_PROMPT=0` and `GIT_CONFIG_NOSYSTEM=1` in the environment.
Additional runtime controls:

- Git runs in its own process group. On the wall-clock timeout (default 120 s)
  the whole group is killed with `SIGKILL`, so helper processes such as
  `git-remote-https` cannot survive.
- Git's stderr is redirected to a temporary file rather than a pipe, so a
  verbose clone cannot deadlock while the parent polls for completion.
- After a successful clone the tree (including `.git`) is measured against a
  size ceiling, default 200 MiB, configurable with `ORION_GIT_MAX_MB`.
- The temporary clone directory is a `TempDir` held by the returned
  `ClonedRepo`; it is deleted on drop, including every error and timeout path.
- Submodules, tags, extra branches and local file transport are disabled.

### DNS-rebinding risk

The URL is validated by resolving the host, then Git is told to connect to the
validated address through `http.curloptResolve`, so a second DNS answer cannot
redirect the connection to a different address. TLS still verifies the original
host name.

This repository's Git supports `http.curloptResolve` (verified with
`git help --config`, Git 2.56.1), and Orion always emits the pin. Residual risk
remains for environments whose Git predates that option: unknown `http.*`
configuration may be ignored, in which case Git re-resolves the host at connect
time and the resolve-then-connect TOCTOU window is not closed. The address
checks still reject hosts that resolve only to non-public addresses, but a
rebinding attacker could answer the validation lookup with a public address and
the connection lookup with a private one. Orion does not claim the window is
closed on such Git builds.
