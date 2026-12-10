# Writing rules

Rules are data, not code. A rule lives in a TOML file under
`crates/orion-scan-core/rules/` and carries positive and negative snippets that
run through the real matcher.

## Rule shape

```toml
[[rule]]
id = "ORION-EXAMPLE-001"
name = "Example primitive"
family = "example"
asset_type = "algorithm"
quantum_vulnerable = true
classically_broken = false
threat_horizon_years = 15
needles = ["example"]
[[rule.pattern]]
language = "python"
regex = 'example\.generate\('
```

Every rule needs at least one positive test and one negative test. Run them
with:

```bash
orion rules test
```

The full schema, identifier policy and validation rules are in the
[repository rule-format document](https://github.com/profm0r14rty/orion/blob/rust/docs/RULES.md).
