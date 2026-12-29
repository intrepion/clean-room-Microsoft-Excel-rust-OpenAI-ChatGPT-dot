# v0.6: workbook interchange and analysis

Cellweave remains an original clean-room spreadsheet, using public Office Open
XML format documentation rather than proprietary application code or assets.
This milestone continues v0.5 with more practical offline workflows. The web
app is the active distribution; no new native release tag is created.

## Editable XLSX pivots

- Export worksheet-backed, one-row-axis SUM pivots as standard editable Excel
  pivot table definitions with a local cache definition, cache records and
  actual report cells. The native subset requires unique plain text headers,
  text group keys, finite numeric measures, nonempty homogeneous fields and
  a bounded 32,768-cell cache. It excludes column grouping, filters, calculated
  fields, external/OLAP sources, and other unsupported pivot layouts.
- Other Cellweave pivots still export as static reports with ordinary values
  and charts where supported. The workbook JSON retains every live definition.
- Import supported native pivots into the shared engine, recalculate from
  source cells rather than trusting cache summaries, validate relationships
  and record indexes, and preserve existing report worksheets as ordinary
  cells. A subsequent export can create a new fresh report sheet. Generated
  pivot-only unsupported cell styles may use defaults; unrelated unsupported
  styles remain outside the codec's supported subset.
- The browser pivot preview now sorts groups by row total and optionally
  displays the share of grand total for SUM and COUNT. These are view-only
  settings, not changes to the workbook, exported snapshots or pivot source.

The synthetic Revenue pivot was refreshed in independent LibreOffice Calc:
West 52 → 60, grand total 71 → 79, then reimported and edited in Cellweave
to West 65, grand total 84. See [XLSX interoperability](xlsx.md) for the
optional independent verifier. Microsoft Excel itself was not run.

## Import, charts and templates

- Delimited import detects comma, tab, semicolon or pipe using consistent
  multi-column widths, supports quoted delimiters, doubled quotes and embedded
  newlines, and provides a bounded raw preview of the first eight rows and
  columns. Ambiguous detection can be overridden. Text-only imports preserve
  leading zeros, apostrophes and formula-looking values. Normal import keeps
  the existing type/formula inference. Malformed or oversized input does not
  replace the worksheet; successful import is a single undoable worksheet
  transaction. Native desktop auto-detects these dialects for CSV/TSV/TXT files.
- Single-series area charts fill from a zero baseline and break at missing
  values. Browser SVG, raw-wgpu desktop and XLSX use the same chart model.
  Stacked/multi-series area charts and arbitrary chart styling are not claimed.
- File → Templates offers two original reusable workbooks: Annual cash flow
  (monthly inputs, running balance and forecast area chart) and Project
  tracker (typed task status, planned/actual/remaining hours and progress
  worksheet). Both create independent fresh workbooks; they work offline and
  support regular JSON and XLSX export.

Existing workbook v1–v5 decoding and the content-hashed offline cache are
unchanged. New chart-kind 5 works in v0.6; earlier versions cannot represent
it and may reject files containing it rather than silently remove the chart.
No new runtime dependencies were added.

## Local verification

The release-mode interchange benchmark validates 1,024 source rows, 16 groups
and total 524,800 across dialect detection, preview, parse and XLSX round-trip.
It runs three times in CI; host timings are diagnostic, never a universal
latency promise. See [benchmarks](benchmarks.md). Existing coverage, mutation,
audit, build, and browser gates are not relaxed.

On Omarchy the shared Rust workspace passed 211 tests, 23/23 intentional
mutants were killed, all six component coverage gates passed (XLSX 97.84%
line / 90.32% branch, WASM 100% / 100%), and the native GL offscreen check
passed all six chart types. The actual deployed v0.5 Pages artifact upgraded
to v0.6 on an isolated local HTTP server, preserving the saved multi-sheet
formula (21) through offline reload and a subsequent formula edit (22).
