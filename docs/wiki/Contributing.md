# Contributing

The short path from a checkout to a reviewed change is below. The long-form guide is [CONTRIBUTING.md](../../CONTRIBUTING.md), and the coding conventions are in [CONVENTIONS.md](../../CONVENTIONS.md).

## Build and test

```bash
cargo build --workspace
cargo nextest run --workspace
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo xtask docs-check
```

`cargo nextest run -p orion-scan-core` runs just the library crate, and `cargo xtask gen-wiki --check` validates these pages. Fix the code rather than disabling a lint or skipping a test.

## Add a rule

1. Add or edit a TOML file under `crates/orion-scan-core/rules/`, one file per algorithm family.
2. Follow the schema and the permanent `ORION-<FAMILY>-<NNN>` identifier policy in [docs/RULES.md](../../docs/RULES.md).
3. Include at least one positive and one negative test snippet.
4. Add lowercase needles and the required recommendation metadata.
5. Run `orion rules test <RULE-ID>` and then `orion rules test` for the whole pack.
6. Update the rule documentation and the changelog when the rule changes what Orion matches.

The step-by-step tutorial, including a worked rule, is [Writing rules](Writing-Rules).

## Sign off your work

Every commit must carry a Developer Certificate of Origin sign-off. Use `git commit -s`; the trailer is `Signed-off-by: Your Name <you@example.com>`. By signing off you certify that you wrote the change, or that you have the right to contribute it under the project licence. The certificate is at [developercertificate.org](https://developercertificate.org/).

Keep one logical change per pull request. Describe any change to what an existing rule matches or how it classifies. Do not disable a lint or skip a hook to get a green build.

## Where to go next

- [Architecture](Architecture) — the crates, the `Scanner` trait and the deterministic output contract.
- [Writing rules](Writing-Rules) — the rule pack walkthrough.
- [Roadmap](Roadmap) — the v0.2 planning list.
- [Security model](Security-Model) — the trust boundary and how to report a vulnerability.
