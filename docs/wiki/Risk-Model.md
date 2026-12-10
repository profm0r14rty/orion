# Risk model

Orion keeps two separate ideas apart. **Quantum-vulnerable** means Shor's or
Grover's algorithm breaks the asset on a cryptographically relevant quantum
computer. **Classically broken** means the asset is already broken today, before
any quantum computer exists.

For a quantum-vulnerable asset that is not already broken, Orion applies
Mosca's inequality:

```text
X + Y > Z
```

In plain words: X is the time to migrate away from the asset, Y is how long the
protected data must stay secret, and Z is the time until a quantum computer can
break the asset. If migration plus data lifetime is longer than the threat
horizon, the data is exposed before the migration completes. Orion reports the
same arithmetic as an urgency ratio, `(X + Y) / Z`, and classifies that ratio.

## Where X, Y and Z come from

| Variable | Meaning | Default in a scan | Where it comes from |
| --- | --- | --- | --- |
| X | Migration time in years. | Asset type: `algorithm` 0.5, `protocol` 2.0, `certificate` 1.0, `related-crypto-material` 5.0. | The rule's `asset_type`, or `--migration-years` on `orion scan`. |
| Y | Data shelf life in years: how long the data must stay confidential. | 10 if the finding path contains `payment`, `auth`, `pii`, `secret` or `key`; otherwise 5. | The lowercased finding path, or `--shelf-life` on `orion scan`. |
| Z | Quantum threat horizon in years. | The rule's `threat_horizon_years`, adjusted by key size as shown below. | The matched rule. `orion mosca -z/--horizon` sets it directly for a what-if calculation. |

The rule values reflect the shipped pack: 15 years for the RSA, DH, ECDH,
ECDSA, DSA, Ed25519, SSH host-key and SSH key-exchange rules; 1 year for the
hash, symmetric-cipher, legacy-TLS and weak-cipher rules; 0 for the PQC rules,
which are quantum-safe and never reach the formula. A custom rule sets its own
value.

## Key-size adjustment to Z

The threat horizon is multiplied after it is read from the rule. The algorithm
name is the finding's algorithm, uppercased, not the rule family and not the
path.

| Algorithm name contains | Key size in bits | Multiplier on Z |
| --- | --- | --- |
| `RSA` | `<= 1024` | 0.3 |
| `RSA` | `1025..=2047` | 0.5 |
| `RSA` | `2048..=4095` | 1.0 |
| `RSA` | `>= 4096` | 1.2 |
| `EC`, and the name does not contain `RSA` | `< 256` | 0.5 |
| `EC`, and the name does not contain `RSA` | `>= 256` | 1.0 |
| `DSA`, and the name contains neither `RSA` nor `EC` | `< 2048` | 0.5 |
| `DSA`, and the name contains neither `RSA` nor `EC` | `>= 2048` | 1.0 |
| Any name | No key size was read | 1.0 |

The branches are `if RSA`, `else if EC`, `else if DSA`, so `ECDSA` takes the EC
branch because it contains both substrings. A 1024-bit ECDSA finding therefore
keeps the rule's full horizon; the DSA branch would have halved it. This is
deliberate legacy parity, not a bug.

## Urgency thresholds

The ratio is inclusive at each boundary:

| Urgency ratio | Level |
| --- | --- |
| `>= 1.0` | critical |
| `>= 0.8` | high |
| `>= 0.5` | medium |
| `< 0.5` | low |

A finding at exactly `1.0` is critical. In the normal branch the separate
Mosca violation flag is true when `X + Y > Z`, which is a strict comparison;
the two agree for every value above `1.0` and can differ only at the boundary.
A classically broken finding is the deliberate exception: it is forced to
critical and to `mosca_violation = true` regardless of the ratio.

## The classically-broken override

The risk engine checks the classical flag first. A classically broken finding is
always `critical`, always has `mosca_violation = true`, and its urgency ratio is
floored at `1.0`. X, Y and Z are still computed with the normal heuristics and
overrides so the numbers remain visible. A classically broken finding can never
fall through to `quantum-safe`, even when `quantum_vulnerable` is false.

The next branch is the quantum-safe short-circuit. A finding that is not
classically broken and not quantum-vulnerable returns `quantum-safe` with
`X = Y = Z = 0` and `mosca_violation = false`. It skips Mosca entirely, ignores
the overrides, and does not consult the rule's horizon.

Only findings that survive both branches reach the ratio and the threshold
table. The `--shelf-life` and `--migration-years` flags replace Y and X in the
normal and classically-broken branches; they do not affect the quantum-safe
short-circuit.

## Parity quirks

Two legacy behaviours are intentional and covered by the parity tests:

- **Algorithm names are substring matched.** The adjustment above asks whether
  the uppercased algorithm name *contains* `RSA`, `EC` or `DSA`. It is not an
  equality test. `RSA-OAEP` contains `RSA`; `ECDSA` contains both `EC` and
  `DSA` and takes the EC branch first. The input is the finding's algorithm
  name (the rule name), never the broad family.
- **Path keywords are plain substrings.** Y tests the lowercased path for
  `payment`, `auth`, `pii`, `secret` or `key` with no word boundaries. A file
  named `monkey.py` contains `key`, so it gets the 10-year shelf life. That is
  the documented legacy result, not an accident of one directory name.

## Worked example

Set X, Y and Z explicitly to see the same arithmetic the scanner runs:

{{run: orion mosca --shelf-life 10 --migration 5 --horizon 12}}

The total `X + Y` is 15 years against a 12-year horizon, so the urgency ratio
is `15 / 12 = 1.25`, the level is critical, and the data is exposed for three
years. In a real scan those inputs come from the asset type, the path and the
matched rule rather than from flags; `orion mosca` is the direct calculator for
changing one value and seeing the result.
