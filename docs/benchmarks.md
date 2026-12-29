# Benchmarks

Use uninstrumented pinned release builds. The first deterministic fixture creates 1,000 numeric cells and 1,000 dependent formulas, evaluates 10,000 results and asserts digest 10,020,000.

```sh
cargo build --locked --release -p cellweave-core --example calc_bench
for i in 1 2 3; do target/release/examples/calc_bench; done
/usr/bin/time -v target/release/examples/calc_bench # Linux wall/CPU/RSS
cargo build --locked --release --target wasm32-unknown-unknown -p cellweave-wasm
wc -c target/wasm32-unknown-unknown/release/cellweave_wasm.wasm
cargo tree --locked --workspace
```

Initial local ARM64 Omarchy release sample: 2.46–2.54 ms calculation wall time for this small fixture (three runs; setup ~0.30–0.34 ms), zero external Rust dependencies. These are measurements of the initial calculation path, not competing-spreadsheet claims or GUI latency. CI records repeatable workload, size and dependency count; avoid hard timing thresholds on shared runners. Future native work will add frame-time and GPU/CPU/memory budgets plus same-host regressions. Browser rendering and physical mobile performance have not yet been characterized.

## Incremental workbook recalculation (second milestone)

```sh
cargo build --locked --release -p cellweave-core --example recalc_bench
for i in 1 2 3; do target/release/examples/recalc_bench; done
```

The deterministic workload builds 2,048 independent formulas on a results sheet,
each referencing a distinct input on another worksheet. It warms the cache, then
performs 64 input edits and reads all results after each edit. An independent cold
workbook with the same cell inputs provides the expected sum each time, with
construction excluded from cold timing. The incremental timing includes the edit
and invalidation; the cold timing includes calculation only. Both paths assert
identical values and digest `273d84c39ced23ef`. The deterministic regression gate
requires exactly 64 incremental root recalculations versus 131,072 cold roots.

Omarchy ARM64, uninstrumented 0.2.0 release build, three runs: incremental
5.71–5.79 ms; cold 82.60–82.92 ms (about 14× faster for this deliberately
independent workload). Formula dependency-chain shape and cache capacity affect
results; these numbers are not general Excel or UI performance claims. CI logs
the same deterministic workload and checks its counts and equality, not a
hosted-runner wall-clock threshold.

## Everyday spreadsheet milestone (v0.3 development)

Seven alternating v0.2/v0.3 samples on the same Omarchy ARM64 machine,
built with the pinned uninstrumented release toolchain from main
`4a3f8f3` and the v0.3 Rust tree at `f236f4d`. Identical workloads and
digests; medians, not a cross-platform timing promise:

| Workload | v0.2 | v0.3 |
|---|---:|---:|
| 10,000 simple arithmetic evaluations | 3.067 ms | 3.406 ms |
| 64 independent edits, incremental | 6.144 ms | 6.025 ms |
| Same workload, cold | 84.188 ms | 88.606 ms |

The richer typed formula engine costs about 11% in this small arithmetic
fixture and 5% in the cold workload. Incremental calculation remains
approximately 14.7× faster than the cold path on this particular workload
and the deterministic 64-versus-131,072 recalculation gate is unchanged.
The v0.3 Linux ARM64 release executable is 7,608,936 bytes and standalone
WASM engine 972,116 bytes before transport compression; the increased
feature set includes standard ZIP/XML workbook interchange. No new public
release archive is created for this development milestone. Native window
performance is not inferred from these calculation-only measurements.
