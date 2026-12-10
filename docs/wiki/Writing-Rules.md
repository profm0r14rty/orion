# Writing rules

Rules are data: a TOML file under `crates/orion-scan-core/rules/` that
`build.rs` embeds into the binary. The loader validates every rule, and the
embedded positive and negative tests run through the real matcher. This
tutorial adds one real rule to a hand-written rule file, step by step. The
full schema, every validation error and the identifier policy are in the
[rule format document](https://github.com/profm0r14rty/orion/blob/rust/docs/RULES.md);
read that when a field here needs more detail.

## 1. Choose the family and file

The example is an OpenSSL server that still permits TLS 1.0 or TLS 1.1 through
`MinProtocol`. It is a protocol rule, so the family is `tls-protocol` and the
file is `crates/orion-scan-core/rules/config.toml`, the hand-written home of the
TLS and SSH configuration rules. The next free identifier in that file is
`ORION-CFG-007`.

Identifiers follow `ORION-<FAMILY>-<NNN>`: uppercase letters and digits in
`<FAMILY>`, exactly three digits in `<NNN>`. Never reuse or renumber an
identifier. A retired rule leaves its identifier unused, and a rule whose
meaning changes gets a new identifier instead of an in-place edit.

## 2. Write the pattern

Matching is line by line, so anchor the expression to the directive and assume
single-line context. The `regex` crate is used deliberately: it is linear-time
and has no lookaround or backreferences. Use an inline `(?i)` for a
case-insensitive directive, and a non-capturing group for the optional minor
version.

```toml
[[rule.pattern]]
language = "config"
regex = '(?i)^\s*MinProtocol\s*=\s*TLSv1(?:\.1)?\s*$'
```

This matches `MinProtocol = TLSv1` and `MinProtocol = TLSv1.1`. It does not
match `MinProtocol = TLSv1.2`: after `TLSv1`, the optional `.1` cannot consume
`.2`, so the end anchor fails.

`config` rules see files the engine classifies as configuration, such as
`openssl.cnf` or a `*.conf` file inside an `nginx`, `conf.d`, `sites-enabled`
or `ssh` directory. Other `*.conf` files are not scanned, which keeps unrelated
configuration from producing false positives. Source rules use the same shape
with a language such as `python`, `javascript` or `rust`.

## 3. Add needles

Needles are lowercase literal substrings, not regexes. The engine lowercases
each input line and runs an Aho-Corasick prefilter over the needles before any
regex runs, so a needle that never appears on the line prevents the regex from
running at all.

```toml
needles = ["minprotocol", "tlsv1"]
```

Both needles appear in the positive line. They also appear in the negative
line, so the negative test proves that the regex rejects the line rather than
the prefilter. Every needle must be non-empty and lowercase; the loader rejects
a rule with an empty needle list.

## 4. Fill the required metadata and recommendation

Every rule carries the same required metadata block: `id`, `name`, `family`,
`asset_type`, `quantum_vulnerable`, `classically_broken`,
`threat_horizon_years` and `needles`. The recommendation table carries all five
fields: `algorithm`, `fips_reference`, `rationale`, `latency_note` and
`migration_note`.

```toml
[[rule]]
id = "ORION-CFG-007"
name = "Legacy OpenSSL minimum protocol"
family = "tls-protocol"
asset_type = "protocol"
quantum_vulnerable = false
classically_broken = true
threat_horizon_years = 1
needles = ["minprotocol", "tlsv1"]

[[rule.pattern]]
language = "config"
regex = '(?i)^\s*MinProtocol\s*=\s*TLSv1(?:\.1)?\s*$'

[rule.recommendation]
algorithm = "TLS 1.2 or TLS 1.3"
fips_reference = "NIST SP 800-52 Rev. 2"
rationale = "TLS 1.0 and TLS 1.1 are classically broken protocol versions that no longer meet current security guidance."
latency_note = "TLS 1.2 and TLS 1.3 add no measurable latency on current hardware."
migration_note = "Raise MinProtocol to TLSv1.2 or TLSv1.3 and remove the legacy versions from the server configuration."
```

This rule is classically broken rather than quantum-vulnerable, so the risk
engine marks it critical without running Mosca's inequality. The one-year
threat horizon is still recorded on the rule. `threat_horizon_years` is the
rule's Z input for any rule that does reach the Mosca branch.

## 5. Add positive and negative tests

Every rule needs at least one positive test and at least one negative test. A
positive test sets `expect`; a negative test sets `expect_none = true`. Exactly
one of the two is allowed per test, and a line number in `expect` is one-based
and must exist in the snippet.

```toml
[[rule.test]]
language = "config"
code = "MinProtocol = TLSv1"
expect = [{ line = 1 }]

[[rule.test]]
language = "config"
code = "MinProtocol = TLSv1.2"
expect_none = true
```

The positive test checks the line the rule must match. The negative test is the
one that keeps the rule honest: it is a near miss that shares the needles and
the directive name but must not be reported.

## 6. Run the rule tests

The rule ID is positional, so test just the new rule first:

```bash
orion rules test ORION-CFG-007
```

Then run the whole pack. This is the same self-test that `orion doctor` runs:

```bash
orion rules test
```

`orion rules show ORION-CFG-007` prints the loaded rule, its patterns and its
recommendation if you want to confirm what the binary embedded.

## 7. Update the changelog

Add an entry under the unreleased heading in `docs/CHANGELOG.md`, for example
`Added ORION-CFG-007: legacy OpenSSL minimum protocol.` If you change what an
existing rule matches or how it classifies, say so in the commit body, update
that rule's tests and add a changelog entry, as `CONVENTIONS.md` requires.
Never edit an existing rule in place when the new behaviour is a different
detection; add a new rule with a new ID.
