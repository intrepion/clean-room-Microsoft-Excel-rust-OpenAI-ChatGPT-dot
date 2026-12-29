# Cellweave

An original, clean-room spreadsheet application inspired by the general capabilities of Microsoft Excel. Cellweave is independent, does not use Microsoft code, assets, branding, or proprietary implementation material, and is not affiliated with Microsoft.

[Open the browser app](https://intrepion.github.io/clean-room-Microsoft-Excel-rust-OpenAI-ChatGPT-dot/)

## Current spreadsheet features

- Offline-capable, keyboard-accessible browser worksheets with sparse addressing (A1 through XFD1048576), direct edits and a formula bar. The browser grid renders only the visible rows and columns; scroll normally or jump directly to an address without allocating the entire sheet.
- Shared Rust formula engine: numbers, text, booleans, arithmetic, parentheses, references, SUM, AVERAGE, COUNT, MIN and MAX. Errors and circular references are represented as cell values.
- Local save, portable formula-preserving workbook download, CSV import and values-only export, example spreadsheet.
- Multiple named worksheets with stable identities, add/rename/reorder/delete, cross-sheet references and ranges, bounded undo/redo, and dependency-indexed incremental calculation in the browser and desktop.
- Original UI, no spreadsheet UI framework and no third-party calculation library.

The current browser and desktop preview opens legacy v1 single-sheet workbooks and saves v2 multi-sheet workbooks. Legacy iOS/Android candidate clients remain single-sheet; they reject v2 rather than silently discard sheets. Cellweave does not yet support XLSX, styles, comparisons, IF, charts, pivot tables, macros or collaboration. See [desktop](crates/cellweave-desktop/README.md), [iOS/iPadOS](ios/README.md) and [Android](android/README.md) build instructions.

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
- Next: expanded typed formulas, formatting, public OOXML (XLSX) import/export, charts, tables, pivots, filtering and printing.
- Native desktop (winit and raw wgpu), iOS (Swift native controls), Android (Kotlin native controls) use the shared engine. Optional Axum/ConnectRPC/SQLite sync remains a later milestone.
- [Architecture decision](docs/adr/0001-shared-engine.md), [glossary](docs/glossary.md), [benchmarks](docs/benchmarks.md), [testing](docs/testing.md).

Licensed under MIT. Spreadsheet interchange formats will be implemented from public documentation and original tests; the application's native project format is versioned and independent.
