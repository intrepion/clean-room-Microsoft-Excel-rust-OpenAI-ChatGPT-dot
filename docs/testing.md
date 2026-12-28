# Tests and quality

The first test-first slice exercises typed values, malformed input, formula parsing, arithmetic, ranges, dependency cycles, work/memory limits, deterministic generated address/arithmetic fixtures, quoted CSV, and the portable WASM ABI. Browser scenarios use the actual served WASM app for edits, recalculation, sparse navigation, import/export, local save and offline reload, and narrow viewport. They run at both root and the GitHub Pages subpath.

Per-crate Rust line and measured branch coverage use pinned nightly LLVM instrumentation (`python3 scripts/coverage.py`) and reject regressions against initial measured floors, aiming toward 100% where practical. Test files and non-Rust host code are not counted as Rust source coverage. Browser scenarios currently cover host behavior; no claim of 100% TypeScript coverage or physical screen-reader verification. Branch coverage refers to emitted LLVM branch mappings, not exhaustive path coverage.

```sh
rustup toolchain install nightly-2026-12-16 --profile minimal --component llvm-tools-preview
python3 scripts/coverage.py
python3 scripts/mutation-smoke.py
```

Mutation smoke checks three known semantic faults. Visual screenshot baselines, broader property/mutation suites and performance regression comparisons will grow with features; no gate is weakened silently. CI runs formatting, lint, workspace tests across Linux, Windows and macOS, security audits, browser/offline tests, coverage and mutation smoke. Main deployments require successful jobs.
