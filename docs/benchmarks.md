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

## v0.4 analytics and same-host regression comparison

```sh
cargo build --locked --release -p cellweave-workbook --example analytics_bench
for i in 1 2 3; do target/release/examples/analytics_bench; done
```

The deterministic Northstar fixture loads 2,400 synthetic transactions, computes
West's twelve monthly amounts, aggregates the region/product pivot, then switches
to East and recalculates the summary and filtered spill. Asserted totals:
553,062 overall; 138,970 West; 132,678 East, with 598 East detail rows. The
fixture is included only in this example and the lazy-loaded web sample, not the
shared engine or WASM binary.

Dec 28, 2026, Omarchy ARM64, pinned release toolchain, serial three-sample
measurements (no instrumentation):

| Workload | v0.3 main `d38382f` | v0.4 development |
| --- | ---: | ---: |
| 10,000 simple evaluations | 3.33–3.47 ms | 3.83–3.86 ms |
| Incremental 64 edits | 5.75–5.84 ms | 5.72–5.83 ms |
| Cold independent roots | 87.79–88.22 ms | 92.46–92.88 ms |
| Analytics decode | — | 7.99–8.10 ms |
| First monthly dashboard | — | 24.07–24.69 ms |
| Live pivot | — | 6.97–7.08 ms |
| Region change + summary and detail | — | 8.16–8.40 ms |

The existing regression digest and 64 vs 131,072 recalculations remain identical.
Simple uncached evaluations are roughly 15% slower than v0.3, while this
warm incremental workload is unchanged. Track the parser/array bookkeeping
cost in later milestones. Native host timings are not browser frame benchmarks.
The measured uncompressed WASM engine is 1,377,381 bytes; the separately
loaded synthetic example is 477,142 bytes. No dependencies were added.

### v0.5 professional planner

The deterministic `professional_bench` example reads the original Harborlight
fixture, changes the annual financing rate 64 times, and computes the cash
forecast and payment on each change. It then exercises 4,608 shared
presentation cells, including text conditions and data bars.

```sh
cargo build --locked --release -p cellweave-workbook --example professional_bench
for i in 1 2 3; do target/release/examples/professional_bench; done
```

The expected payment digest is 3,409,381 cents, presentation digest
76,307,615,232 and cash digest 3,940,314.86. The fixture and digest are
fixed; timings are reported rather than used as machine-dependent gates.
Existing scalar, incremental and Northstar analytics benchmarks remain intact.

Omarchy ARM64 / Apple M1 Pro, three serial uninstrumented samples:
scalar 3.678–3.737 ms, incremental 5.846–5.988 ms versus cold
90.596–91.830 ms (64 versus 131,072 formula roots), Northstar dashboard
24.339–24.554 ms, professional planner load 0.281–0.316 ms, 64 edit/evaluation
pairs 1.765–1.772 ms and 4,608 presentation reads 0.685–0.701 ms.
All digests match. The new formula and presentation code adds about 64 KiB
to the scalar benchmark binary (594,840 vs. 529,304 bytes); dependency count
is unchanged. The native offscreen GL render smoke verified a deterministic
changed data-bar pixel crop and all five charts. Timing is host-specific.

### v0.6 native pivot and delimited interchange

Run `cargo build --locked --release -p cellweave-xlsx --example interchange_bench`
and then `target/release/examples/interchange_bench` three times on an idle
machine. Each run checks 1,024 source rows, 16 groups, grand total 524,800 and
a raw quoted delimiter preview. Omarchy ARM64, Dec 28 2026, uninstrumented:
25,453-byte text, 33,921-byte XLSX; dialect detection and preview
0.116–0.121 ms, parse 0.437–0.460 ms, export 5.196–5.210 ms, import
5.291–5.317 ms. This synthetic fixture is not an Excel comparison.

### v0.7 professional page layout

`cargo run --release --locked -p cellweave-core --example print_bench`
uses a deterministic 3,200-cell area, two repeating title rows, hidden rows
and columns, explicit row heights and manual breaks. Every plan must produce
12 pages, effective scale 93%, digest `8586b60b703821f0`. The uninstrumented
Omarchy ARM64 release build measured 6,088 / 6,200 / 6,156 µs for 1,000
planning calls (about 6.1 µs per plan on that host). These are layout-only
measurements, not browser rendering or PDF export measurements. The existing
serial CI benchmark job also runs this workload three times.

### v0.8 service analytics

`cargo run --release --locked -p cellweave-workbook --example service_analysis_bench`
uses the original 12-ticket dashboard and 64 deterministic edits, verifies
conditional average/min/max, percentile, and positive/negative stacked data
after each edit. Expected digest `8bdc6b3f8099e7c5`. On Omarchy ARM64,
three release-only runs took 2,873 / 2,848 / 2,811 µs for all 64 edits and
queries (roughly 44 µs per combined iteration). The existing serial CI
benchmark job now includes this workload. It measures the shared Rust
calculation/model path, not a UI frame or PDF generation.


### v0.9 selection summary workload

`cargo run --locked --release -p cellweave-core --example selection_bench`
uses 8,192 sparse data values and 2,048 cross-sheet formulas. It summarizes
3,072 unique cells in two overlapping ranges following each of 32 deterministic
edits; expected digest `3a774e9d3a774e9d`. Local Omarchy M1 Pro ARM64 release
samples: 28,177 / 28,249 / 28,207 µs for all 32 edits and summaries (not browser
or GPU timings). CI prints three samples serially, without instrumentation.
This is an observed measurement, not a universal timing guarantee.

## v0.11 advanced analysis (development milestone)

Run `cargo run --locked --release -p cellweave-core --example analysis_bench` on an idle machine. It checks 100 deterministic Goal Seek previews without mutating the original input, and 20 two-axis, two-level pivot reports over 1,200 source rows, with subtotals and a channel slicer. All three M1 Pro/Omarchy uninstrumented samples on December 29, 2026 gave solved input sum 5050.00000, pivot digest 769600 and shape 24 × 10. Median 21.457 ms for 100 previews and 34.861 ms for 20 pivot reports. Existing deterministic calculation/recalculation/selection digests remained unchanged (median 4.247 ms per 10,000 evaluations, 5.774 vs 101.203 ms for warm vs cold affected-root recalculation, 28.516 ms for 32 edits and selection summaries). These are local observations, not universal performance guarantees. No new production dependencies.
