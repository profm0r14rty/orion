# Performance

Measured by `cargo xtask bench` on a pinned corpus of immutable commits. The tables below are rendered from [`docs/PERFORMANCE.json`](../../docs/PERFORMANCE.json), the machine-readable source, and the same renderer writes [`docs/PERFORMANCE.md`](../../docs/PERFORMANCE.md).

Treat the speedup column as a direction, not a guarantee. The numbers come from one machine in an ordinary desktop session, and the corpus is pinned so the revisions and file counts are reproducible even when the timings are not. The generated "Honest limits" section below lists the rest.

{{performance}}
