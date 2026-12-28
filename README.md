# Cellweave

An original, clean-room spreadsheet application inspired by the general capabilities of Microsoft Excel. Cellweave is independent, does not use Microsoft code, assets, branding, or proprietary implementation material, and is not affiliated with Microsoft.

[Open the browser app](https://intrepion.github.io/clean-room-Microsoft-Excel-rust-OpenAI-ChatGPT-dot/)

## Current spreadsheet features

- Offline-capable, keyboard-accessible browser worksheet with sparse addressing (A1 through XFD1048576), direct edits and a formula bar.
- Shared Rust formula engine: numbers, text, booleans, arithmetic, parentheses, references, SUM, AVERAGE, COUNT, MIN and MAX. Errors and circular references are represented as cell values.
- Local save, portable formula-preserving workbook download, CSV import and values-only export, example spreadsheet.
- Original UI, no spreadsheet UI framework and no third-party calculation library.

The first milestone is a **single-sheet** editor, not Excel compatibility. It does not yet support XLSX, cross-sheet references, styles, comparisons, IF, charts, pivot tables, macros, undo history, or collaboration. Native clients implement the same single-sheet model; see [desktop](crates/cellweave-desktop/README.md), [iOS/iPadOS](ios/README.md) and [Android](android/README.md) build instructions.

[Native release candidate and signing plan](docs/releases.md) · [GitHub Releases](https://github.com/intrepion/clean-room-Microsoft-Excel-rust-OpenAI-ChatGPT-dot/releases)

## Development

Rust 1.100.1, Node 26, npm lockfile. From the repository root:

```sh
cargo test --locked --workspace
cargo fmt --all --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cd web
npm ci
npm run build
npm run preview
```

Open the HTTP URL printed by Astro. For the browser suite, install Chromium via
`npx playwright install chromium` and run `npm test` after building (or set
`CHROMIUM_PATH` to your installed Chromium binary). Do not open the HTML by file URL.

## Architecture and plan

- Shared dependency-free Rust engine and C-compatible WASM bridge initially.
- Astro web host, browser-local save and service-worker asset cache.
- Next: workbook model with multiple sheets, stable IDs, expanded typed formulas and incremental recalculation; editing/selection/undo, formatting, import and export for public OOXML specifications; charts, tables, pivots, filtering, printing.
- Native desktop (winit and raw wgpu), iOS (Swift native controls), Android (Kotlin native controls) use the shared engine. Optional Axum/ConnectRPC/SQLite sync remains a later milestone.
- [Architecture decision](docs/adr/0001-shared-engine.md), [glossary](docs/glossary.md), [benchmarks](docs/benchmarks.md), [testing](docs/testing.md).

Licensed under MIT. Spreadsheet interchange formats will be implemented from public documentation and original tests; the application's native project format is versioned and independent.
