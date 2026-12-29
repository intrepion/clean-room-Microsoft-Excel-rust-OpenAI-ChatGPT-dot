# Cellweave

An original, clean-room spreadsheet application inspired by the general capabilities of Microsoft Excel. Cellweave is independent, does not use Microsoft code, assets, branding, or proprietary implementation material, and is not affiliated with Microsoft.

[Open the browser app](https://intrepion.github.io/clean-room-Microsoft-Excel-rust-OpenAI-ChatGPT-dot/)

## Current spreadsheet features

- Offline-capable, keyboard-accessible browser worksheets with sparse addressing (A1 through XFD1048576), direct edits and a formula bar. The browser grid renders only the visible rows and columns; scroll normally or jump directly to an address without allocating the entire sheet.
- Shared Rust formula engine: numbers, text, booleans, arithmetic, parentheses, references, SUM, AVERAGE, COUNT, MIN and MAX. Errors and circular references are represented as cell values.
- Local save, portable formula-preserving workbook download, CSV/TSV/semicolon/pipe import with preview and literal text option, CSV values-only export, example spreadsheet.
- Multiple named worksheets with stable identities, add/rename/reorder/delete, cross-sheet references and ranges, bounded undo/redo, and dependency-indexed incremental calculation in the browser and desktop.
- Browser range selection, clipboard copy/cut/paste, drag fill, insert/delete axes, column resizing, merged cells, formatting and conditional fills, sort/filter/freeze panes, find/replace and validation dropdowns. The compact File/Edit/Format/Data ribbon keeps the sheet visible on phones; enter a range such as A1:B5 and use Edit for touch-friendly in-app clipboard operations.
- Typed formulas with mixed/absolute references, comparisons, lazy IF, SUMIF/COUNTIF/SUMIFS/COUNTIFS, INDEX/MATCH, LET, exact XLOOKUP, text/date functions, scoped named ranges and autocomplete. [Professional formulas](docs/v05-milestone.md) cover math, statistics, logical/error handling, calendar, financial and vertical/horizontal lookup functions.
- Dynamic array FILTER, SORT, UNIQUE and SEQUENCE, composable scalar and array formulas, spill ranges, collisions and references such as A1#. Spilled cells are calculated, not writable inputs.
- Structured tables with editable totals, automatic adjacent row expansion, banded styling and named column/current-row references. Live pivot summaries group on one or two columns with five aggregation options, filters, chart previews and values-only worksheet snapshots.
- Browser charts (column/bar/line/pie/scatter/area/stacked column/stacked bar) update automatically from their source table; household budget and sales dashboard examples, plus reusable annual cash flow and project tracker templates.
- Bounded standard XLSX interchange for supported cells, formulas, worksheets, styles and charts; [exact compatibility limits](docs/xlsx.md). Native desktop uses the same XLSX codec, with range editing, internal clipboard, variable row/column geometry, frozen/filter views, worksheet commands and all eight raw-wgpu chart previews. The web UI is still the leading client (system clipboard, UI controls, full font styling and autocomplete).
- Original UI, no spreadsheet UI framework and no third-party calculation library.

v0.11 introduces advanced lookup and financial formulas, what-if analysis, multi-axis pivots with slicers and subtotals, combo charts, trendlines, histograms and sparklines, and the Juniper Works forecast. See [the v0.11 milestone](docs/v11-milestone.md) for format compatibility and analysis limits.

v0.10 adds transactional IndexedDB saving and recovery drafts, bounded professional number formats, workbook-wide find/replace, precedent navigation and real formula evaluation traces, cell notes, explicit hyperlinks and accidental-edit worksheet protection. See [the v0.10 milestone](docs/v10-milestone.md) for XLSX and storage boundaries. Workbook v6 preserves notes and protection.

v0.9 adds accessible formula completion, selection statistics, keyboard fill/navigation and large sparse workbook regressions, while preserving existing saved formats. See [v0.9 milestone notes](docs/v09-milestone.md).

v0.8 adds conditional averages/extrema, decisions, percentile/quartile/correlation and working-day arithmetic, as well as an original service analysis workbook with stacked charts. The analysis sample and supported XLSX mappings are documented in [v0.8](docs/v08-milestone.md).

The browser and desktop open legacy v1 and v2 workbooks; v3 preserves sparse presentation metadata; v4 preserves named ranges, tables and pivot definitions; v5 adds sparse worksheet layout, numeric validation and richer conditional formatting. v0.12 native mobile clients use the shared multi-sheet workbook, support legacy v1 through v7, worksheet tabs, history, formatting, chart data and XLSX. Desktop adds a formatting ribbon, system clipboard and accessible semantics. See [v0.12 native editing](docs/v12-milestone.md). Macros and collaboration are not implemented. v0.12 is a development milestone; public downloadable releases remain at v0.2.0 until v1.0. See [desktop](crates/cellweave-desktop/README.md), [iOS/iPadOS](ios/README.md) and [Android](android/README.md) build instructions.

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
- Next: editing/accessibility, compatibility and reliability before the v1.0 release.
- Native desktop (winit and raw wgpu), iOS (Swift native controls), Android (Kotlin native controls) use the shared engine. Optional Axum/ConnectRPC/SQLite sync remains a later milestone.
- [Architecture decision](docs/adr/0001-shared-engine.md), [glossary](docs/glossary.md), [benchmarks](docs/benchmarks.md), [testing](docs/testing.md).

Licensed under MIT. Spreadsheet interchange formats will be implemented from public documentation and original tests; the application's native project format is versioned and independent.

The **Advanced data** dialog supports stable multi-key sorting, compacting duplicate records using selected key columns (case-insensitive calculated value text), quote-aware text splitting into empty destinations, and up to eight AND-combined filter columns. Numeric filter comparisons match numeric cells only. Sort and duplicate removal affect the selected rectangle, preserve row styles and translate relative formulas; select whole records and exclude headers. Each action is atomic and undoable. Advanced filters persist in Workbook JSON v4 and supported standard XLSX auto-filter elements.

Formula editing includes function, named-range and structured-table completion, contextual argument signatures, colored reference chips and visible-cell borders. Use **Data → Trace dependents** to list direct lexical references from every worksheet without expanding giant ranges. References are not a complete runtime dependency graph: LET shadowing, invalid or incomplete formula tokens, and spill-derived children can produce differences from evaluated dependencies. The audit stops safely at its bounded work/results limits.

**Page layout / print** supports Letter, A4 and Legal, portrait/landscape,
four margins, rectangular print areas, manual row/column breaks, and gridline
visibility. The shared Rust planner uses actual row heights and column widths,
excludes filtered rows, and caps previews at 20,000 cells and 128 pages.
The browser preview prints formatted cells and can save a PDF through the
browser print dialog. Layout stays with the workbook, including supported
XLSX page settings and absolute print areas. Print scaling, fit-to-width, page
headers/footers, page numbers and repeat title rows are supported. See the
[v0.7 printing milestone](docs/v07-milestone.md) for boundaries. Chart printing
and merged cells spanning multiple pages are not yet supported.

Select disjoint rectangles by entering comma-separated addresses in the name box
(e.g. `A1:B2,D4:D6`) or Ctrl/Command-click/drag to add ranges. Clear contents
and formatting across those ranges are atomic undo units; operations that
move or structurally change cells require a contiguous rectangle. Copy a range
and use **Paste special** (Ctrl/Command+Shift+V) for calculated values, raw
inputs/formulas, formatting, or transposed inputs/values. Text values retain
their type and formula references adjust to the destination; pasted error
values are literal error labels. Merged ranges require regular paste.
Ctrl/Command+G focuses the address box.

### Harborlight operations planner

The original synthetic **Operations planner** combines a cash-flow forecast,
editable financing assumptions, and a 36-SKU structured inventory table.
Change the annual loan rate in Assumptions B3, see the payment and cash forecast
update, and sort or filter the inventory table by its column names. Numeric/date
validation, explicit conditional scales and bars, grouped/hidden axes, and
reproducible formula results are all exercised. The workbook is offline-cached
and supports standard XLSX export. It is generated with
`python3 scripts/generate-professional-example.py`; all figures are fictional.
See [v0.8](docs/v08-milestone.md), [v0.7](docs/v07-milestone.md), [v0.6](docs/v06-milestone.md) and [v0.5](docs/v05-milestone.md) milestone notes for compatibility limits.

### Northstar field supply (business analytics example)

The original, entirely synthetic **Business analytics (2,400 orders)** example
ships as a separately fetched, offline-cached fixture (generated reproducibly by
`python scripts/generate-analytics-example.py`). It includes a structured
transaction table, a live region dropdown and month/product charts, a named
selection, SUMIFS/COUNTIFS/LET formula metrics, dynamic unique product and
filtered revenue arrays, and a live region-by-product revenue pivot. Change
West to East in Dashboard B2 to see all dependent metrics recalculate. No
customer data, external services, macros or copied dataset are used.
