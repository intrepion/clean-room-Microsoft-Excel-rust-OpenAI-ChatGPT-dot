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
