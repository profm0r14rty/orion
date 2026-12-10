# Risk model

Orion keeps two separate concepts apart:

- **Quantum-vulnerable** means Shor's or Grover's algorithm breaks the asset.
- **Classically broken** means the asset is already broken today.

A classically broken asset is always critical. A quantum-safe asset skips
Mosca's inequality. Everything else is scored with Mosca's rule:
`(X + Y) / Z`, where X is migration time, Y is data shelf life and Z is the
quantum threat horizon.

Urgency is critical at 1.0 or more, high at 0.8, medium at 0.5 and low below
that.

## Try it

```bash
orion mosca --shelf-life 10 --migration 5 --horizon 15
```
