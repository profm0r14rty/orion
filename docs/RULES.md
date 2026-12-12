# Orion rule format

Status: contract for Orion 0.x. Rule packs are data, not code. This document
defines the TOML schema, every field, the validation rules enforced by
`orion-scan-core`, and the identifier policy.

The implementation lives in:

- `crates/orion-scan-core/src/rules/schema.rs` — serde structs with
  `deny_unknown_fields`.
- `crates/orion-scan-core/src/rules/loader.rs` — `RuleSet::from_toml_strs`,
  `RuleSet::embedded` and validation.
- `crates/orion-scan-core/build.rs` — embeds every `*.toml` in
  `crates/orion-scan-core/rules/` into the binary.

## 1. File shape

A rule file is a TOML document whose top level contains an array of `[[rule]]`
tables. A file may contain any number of rules. The loader also accepts an
empty file, which contributes no rules.

```toml
[[rule]]
id = "ORION-RSA-001"
name = "RSA key generation"
family = "RSA"
asset_type = "algorithm"
quantum_vulnerable = true
classically_broken = false
threat_horizon_years = 15
min_quantum_safe_key_bits = 3072
needles = ["rsa", "generate"]
exclude_if_followed_by = "abcdefghijklmnopqrstuvwxyz0123456789_"
key_size_regex = 'rsa[_-]?(?:key[_-]?)?(\d{3,5})'

[[rule.pattern]]
language = "python"
regex = '\brsa\.generate\s*\('
confidence = 0.95

[[rule.pattern]]
language = "javascript"
regex = '\bgenerateKeyPairSync\s*\(\s*[\x27"]rsa[\x27"]'

[rule.recommendation]
algorithm = "ML-KEM (FIPS 203)"
fips_reference = "FIPS 203"
rationale = "ML-KEM is a NIST-standardised post-quantum key encapsulation mechanism."
latency_note = "Comparable to RSA key exchange on typical hardware."
migration_note = "Roll out as a hybrid with the existing key exchange before removing RSA."

[[rule.test]]
language = "python"
code = "key = rsa.generate(2048)"
expect = [{ line = 1, key_size_bits = 2048 }]

[[rule.test]]
language = "python"
code = "key = hmac.new(secret, b\"data\", hashlib.sha256)"
expect_none = true
```

Unknown fields are rejected. This keeps typos and stale schema versions from
silently changing behaviour.

## 2. `[[rule]]` fields

| Field | Type | Required | Meaning |
| --- | --- | --- | --- |
| `id` | string | yes | Stable rule identifier. See the ID policy below. |
| `name` | string | yes | Human-readable rule name shown in reports and diagnostics. |
| `family` | string | yes | Broad algorithm family, for example `RSA`, `AES`, `ECC` or `HASH`. |
| `asset_type` | string | yes | CycloneDX asset classification: `algorithm`, `certificate`, `protocol` or `related-crypto-material`. |
| `quantum_vulnerable` | boolean | yes | Whether Shor or Grover breaks the asset. |
| `classically_broken` | boolean | yes | Whether the asset is already broken by classical attacks. Never conflate this with `quantum_vulnerable`. |
| `threat_horizon_years` | integer | yes | Estimated years until a cryptographically relevant quantum computer, used as Mosca's Z. |
| `min_quantum_safe_key_bits` | integer | no | Minimum key size that remains safe under Grover's algorithm. Relevant to symmetric ciphers. |
| `needles` | array of strings | yes | Lowercase literal strings used by the Aho-Corasick prefilter before any regex runs. |
| `exclude_if_followed_by` | string | no | A set of characters. A match is rejected when the next character is in this set. |
| `key_size_regex` | string | no | Regex that extracts a key size from a matched line. The first capture group that is purely digits is used; if no group is purely numeric, all digits in the whole match are joined. |
| `[[rule.pattern]]` | array of tables | no | Language-specific regexes. A rule may have zero or more patterns. |
| `[rule.recommendation]` | table | yes | Post-quantum migration advice. |
| `[[rule.test]]` | array of tables | yes | Self-tests. A rule must carry at least one positive and one negative test. |

`needles` must be non-empty and every needle must be non-empty and lowercase.
They are literal substrings, not regexes, and the matcher lowercases the input
line before consulting them.

`exclude_if_followed_by` exists because the `regex` crate has no lookaround.
It expresses the common "do not match when the identifier continues" rule:

```toml
exclude_if_followed_by = "abcdefghijklmnopqrstuvwxyz0123456789_"
```

`key_size_regex` is compiled with the same limits as every other rule regex.

## 3. `[[rule.pattern]]` fields

| Field | Type | Required | Meaning |
| --- | --- | --- | --- |
| `language` | string | yes | One of `python`, `javascript`, `typescript`, `java`, `go`, `c`, `cpp`, `rust`, `config`. |
| `regex` | string | yes | Pattern using the `regex` crate syntax. |
| `confidence` | float | no | Confidence override for this pattern, in the inclusive range `0.0..=1.0`. |

Matching is line-by-line, as in the Python ECDAT, so patterns must assume
single-line context. The `regex` crate is used deliberately: it guarantees
linear-time matching and supports neither lookaround nor backreferences. Use
`exclude_if_followed_by` for the negative-lookahead cases.

Every pattern regex is compiled once at load time with a 1 MiB compiled-size
limit. A regex that does not compile, or whose compiled representation exceeds
that limit, rejects the rule.

## 4. `[rule.recommendation]` fields

The `recommendation` table is required and contains all five fields:

| Field | Type | Meaning |
| --- | --- | --- |
| `algorithm` | string | Recommended replacement algorithm, for example `ML-KEM (FIPS 203)`. |
| `fips_reference` | string | FIPS standard or other normative reference, for example `FIPS 203`. |
| `rationale` | string | Why this algorithm is recommended. |
| `latency_note` | string | Advisory about latency or performance impact. |
| `migration_note` | string | Advisory about migration complexity. |

```toml
[rule.recommendation]
algorithm = "ML-KEM (FIPS 203)"
fips_reference = "FIPS 203"
rationale = "NIST-standardised post-quantum key encapsulation."
latency_note = "Comparable to RSA key exchange."
migration_note = "Use a hybrid rollout during the transition."
```

## 5. `[[rule.test]]` fields

Every rule must carry at least one positive test and at least one negative test.
A positive test sets `expect`; a negative test sets `expect_none = true`.
Exactly one of the two must be present per test.

| Field | Type | Required | Meaning |
| --- | --- | --- | --- |
| `language` | string | yes | One of the supported languages. |
| `code` | string | yes | Snippet the rule is tested against. |
| `expect` | array of tables | one of | Lines the rule must match, with an optional key size. |
| `expect_none` | boolean | one of | Set to `true` when the rule must not match the snippet. |

Each entry in `expect` is an inline table:

| Field | Type | Required | Meaning |
| --- | --- | --- | --- |
| `line` | integer | yes | One-based line number the rule must match. It must exist in `code`. |
| `key_size_bits` | integer | no | Key size in bits the match must report. |

```toml
[[rule.test]]
language = "python"
code = "key = rsa.generate(2048)"
expect = [{ line = 1, key_size_bits = 2048 }]

[[rule.test]]
language = "python"
code = "key = hmac.new(secret, b\"data\", hashlib.sha256)"
expect_none = true
```

A test that expects a line beyond the end of its `code` is rejected. Line
numbers are one-based, matching the rest of Orion's output.

## 6. Supported languages

The `language` field in a pattern or a test must be exactly one of:

`python`, `javascript`, `typescript`, `java`, `go`, `c`, `cpp`, `rust`,
`config`.

Any other value is a validation error naming the rule id and the field
(`pattern.language` or `test.language`).

`config` targets TLS, SSH and OpenSSL configuration files. A file is treated as
`config` when its name is `nginx.conf`, `sshd_config`, `ssh_config` or
`openssl.cnf`, or when it is a `*.conf` file inside a directory named `nginx`,
`conf.d`, `sites-enabled` or `ssh`. Other `*.conf` files are left unscanned so
unrelated configuration elsewhere in a repository does not produce false
positives. Config rules are ordinary line-oriented rules; the engine feeds them
through the same prefilter, regexes and self-tests as source rules.

## 7. ID policy

Every rule id has the form:

```text
ORION-<FAMILY>-<NNN>
```

- `ORION-` is a fixed prefix.
- `<FAMILY>` is one or more uppercase ASCII letters or digits (`A-Z0-9`). It
  may not contain lowercase letters, punctuation or a hyphen.
- `<NNN>` is exactly three ASCII digits.

Examples of valid ids: `ORION-RSA-001`, `ORION-AESGCM-042`, `ORION-2X4-123`.

Examples of invalid ids: `ORION-RSA-01`, `ORION-RSA-0001`, `ORION-rsa-001`,
`ORION--001`, `RSA-001`.

**Never reuse and never renumber an id.** An id is a permanent public
identifier. If a rule is retired, leave its id unused. If its meaning changes,
add a new id instead of editing the old one in place. This keeps historical
reports, golden files and downstream CBOM consumers interpretable.

## 8. Validation and errors

`RuleSet::from_toml_strs` validates every rule before returning. A validation
failure is an `OrionError::Rule` whose message names the rule id and the
offending field. The enforced rules are:

| Validation | Field named |
| --- | --- |
| Duplicate id across all loaded files | `id` |
| Id does not match `ORION-<A-Z0-9>+-<3 digits>` | `id` |
| `needles` is empty | `needles` |
| A needle is empty or contains an uppercase character | `needles` |
| A pattern regex or `key_size_regex` fails to compile | `pattern.regex` or `key_size_regex` |
| A regex exceeds the 1 MiB compiled-size limit | `pattern.regex` or `key_size_regex` |
| A pattern confidence is outside `0.0..=1.0` | `pattern.confidence` |
| An unknown language appears in a pattern | `pattern.language` |
| An unknown language appears in a test | `test.language` |
| A test sets both `expect` and `expect_none`, or neither | `test` |
| A rule has no positive or no negative test | `test` |
| A test expects a line beyond its `code` | `test.expect.line` |

A TOML syntax error or an unknown field is reported as a rule-file error with
the file name supplied to `from_toml_strs`. The file name is diagnostic only;
it is never treated as a filesystem path.

## 9. Embedding and determinism

`build.rs` walks `crates/orion-scan-core/rules/`, sorts the `*.toml` files and
generates `OUT_DIR/embedded_rules.rs` with one `include_str!` per file. It
emits `cargo:rerun-if-changed` for the rules directory. `RuleSet::embedded()`
loads that generated table.

A missing or empty rules directory yields an empty `RuleSet`, not an error.
This keeps builds working in minimal checkouts and in tests.

Rules are data, so the embedded set is deterministic: file order is sorted,
and validation does not depend on hash-map iteration order. Rule packs contain
no timestamps or random identifiers. Matching and reporting order are the
engine's responsibility; see `docs/CBOM-CONTRACT.md`.
