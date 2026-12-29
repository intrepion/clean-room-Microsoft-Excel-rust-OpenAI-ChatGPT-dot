# XLSX interoperability (development milestone v0.8)

Cellweave reads/writes standard Office Open XML ZIP workbooks from public
format descriptions using the same Rust codec on native desktop and WASM.
It is not a complete implementation of Microsoft Excel. Native JSON v6
remains the lossless format for Cellweave documents.

Supported: multiple visible worksheets, text (inline/shared/rich runs flattened),
finite numbers, booleans, supported formula expressions and their cross-sheet
references, sparse RGB font/fill styles, generic sans/serif/monospace fonts,
font size/weight/italic/underline, thin four-sided borders, horizontal alignment,
wrap, general/two-decimal/currency/percent/1900-system date display, column
widths, merges, frozen rows/columns, numeric conditional fills, one exact-value
multi-column exact and numeric-comparison filter per worksheet range, explicit inline validation lists and standard chart types (including single-series area, stacked column/bar, bounded combo with secondary axis and linear trendlines)
based on contiguous same-sheet tables. Stacked charts require two or more series; percentage stacking and unsupported bar grouping are rejected. Exported chart series contain standard
cell formulas and calculated caches, with original palette and automatic placement.
Known newer formula function identifiers (XLOOKUP, CONCAT, LET, FILTER, SORT, UNIQUE, SEQUENCE) are normalized at
function boundaries without modifying quoted text/sheet names. Supported
dynamic arrays use explicit array rectangles, cached children and XLDAPR
metadata as described by [MS-XLSX dynamicArrayProperties](https://learn.microsoft.com/en-us/openspecs/office_standards/ms-xlsx/0f724492-11ea-437f-ac2b-cc097b255da1).
Cached spill children from recognized metadata are never imported as editable
inputs. Spill reference A1# exports as the OOXML future-function ANCHORARRAY(A1);
reimport preserves its semantics. Other metadata layouts/fixed arrays are
not supported. Calculate bounds are 8,192 cells per array, 256 candidate
anchors and 100,000 total derived spill cells, with a shared work and 4 MiB
derived data limit. Edits conservatively invalidate calculation caches when
dynamic arrays are present; ordinary workbooks retain incremental calculation.
 Scoped defined
names targeting simple absolute rectangles and worksheet tables with one header
row, optional totals, simple named column/current-row formula references and
a standard banded style round trip. Imported table column formulas may fill
empty calculated cells. Complex table filters and external data connections
are unsupported. Original sheet styling remains editable.

Limitations: exact visual layout, font brand, digit-based column widths, default
row heights, print settings, chart anchors/layout and arbitrary external chart
styling are not guaranteed to match another application. Arbitrary theme colors,
complex number formats, nonuniform borders, legacy fixed/shared array formulas, non-contiguous
chart sources, Excel-native pivot caches, macros, external workbooks,
and complex validation/filter/conditional rules are outside this subset.
Unsupported cell types/styles and recognized unsupported worksheet features
are rejected; other presentation-only attributes may be ignored. Validation
lists must fit the XLSX inline-list limit and cannot contain commas or quotes.
Cellweave live pivot definitions are preserved in JSON. XLSX supports native
worksheet-backed, single-row-axis SUM pivots with text groups, numeric values,
unique text headers and homogeneous nonempty source fields (up to 32,768 cache
cells). Other pivot shapes export separate values-only report sheets and column
charts where supported. Supported native imports restore a live pivot and retain
the imported report sheet as ordinary cells; re-export can create a fresh report
sheet. Unsupported layouts retain cached worksheet cells without claiming a live
pivot; malformed relationships and cache records are rejected. New formula types are deliberately not evaluated outside the supported
deterministic engine. Import uses original formulas, never trusts stale caches.
Neither imports nor exports fetch external resources or execute macros.

ZIP input/output is capped at 8 MiB compressed, 16 MiB per expanded XML part,
32 MiB total expanded bytes, 256 parts and 4096 distinct styles. Parsing
bounds XML depth and node count, rejects DTDs/unknown entities, unsafe paths,
external reachable relationships other than validated HTTP(S) hyperlinks, and known macro/embedded object package
parts. It never extracts files to disk. A failed import cannot replace the
current workbook. Browser and desktop export a separate file.

## Independent interoperability

The original examples are checked by the Rust codec tests. On Omarchy,
LibreOffice Calc independently opened and resaved the exported household
budget and sales dashboard. Cellweave reopened both resaved files, including
their two worksheet charts each, merged headers, supported styles and frozen
panes. Calculated examples included Budget D11=319.5, Dashboard B4=1350 and
Dashboard D11=6492. The resaved chart files contained the original series
colors and standard source references. This is evidence from Calc, not a
claim that Excel or every possible XLSX document is verified.

Reproduce with an isolated directory (LibreOffice optional):

```sh
qa=$(mktemp -d)
mkdir "$qa/resaved"
cargo run --locked -p cellweave-xlsx --example interop -- rich "$qa/budget.xlsx"
cargo run --locked -p cellweave-xlsx --example interop -- sales "$qa/sales.xlsx"
libreoffice -env:UserInstallation="file://$qa/profile" --headless --convert-to xlsx --outdir "$qa/resaved" "$qa/budget.xlsx" "$qa/sales.xlsx"
cargo run --locked -p cellweave-xlsx --example interop -- inspect "$qa/resaved/budget.xlsx"
cargo run --locked -p cellweave-xlsx --example interop -- inspect "$qa/resaved/sales.xlsx"
```

Page layout support maps one absolute rectangular `_xlnm.Print_Area` per
worksheet, gridlines, margins (thousandths of an inch), Letter/A4/Legal
paper, portrait/landscape, and full-width/full-height manual page breaks.
Automatic breaks are recomputed. Multiple print areas, unsupported paper
sizes and partial manual breaks are not supported. Print scales from 10–400%,
fit-to-width (fitToPage with fitToWidth=1 and fitToHeight=0), plain centered
headers/footers and a right page counter are mapped to standard worksheet
settings. One absolute contiguous row-only `_xlnm.Print_Titles` range at the
start of an explicit print area is supported (up to 20 rows, leaving data rows).
Unsupported title and header/footer variants are not interpreted. Commercial
application pagination may differ; the browser planner keeps manual vertical
breaks in fit-width mode.

Independent LibreOffice Calc check (Omarchy ARM64, Dec 28, 2026):
the ordinary fixture produced cached results 60 (structured table sum),
60 (named range), 40 (SUMIFS), and 20 (INDEX/MATCH), retained the table and
both filter clauses, and printed the selected report range over two A4
landscape pages plus the filtered source sheet. The dynamic fixture opened
and calculated SEQUENCE and LET with the named-range spill (10, 20, 30).
Calc did not evaluate Excel's future-function ANCHORARRAY spill reference
(`#NAME?`); therefore we do not claim compatibility for that construct in
Calc. Cellweave's own XLSX round-trip tests verify its spill references.
A Calc re-save may rewrite formulas, styles and metadata beyond this import
subset; it is not a lossless round-trip claim. Microsoft Excel itself was
not exercised on these machines.

A synthetic native pivot was independently opened and refreshed in Calc on
Omarchy. The editable DataPilot named Revenue initially held East=19,
West=52, total=71. Editing Source!B2 from 12 to 20 and refreshing produced
West=60 and total=79. Cellweave imported the independently resaved workbook
and a further edit to 25 produced West=65 and total=84. Reproduction
requires LibreOffice and its Python UNO bindings (optional, not an app
dependency):

```sh
qa=$(mktemp -d)
cargo run --locked -p cellweave-xlsx --example pivot_interop -- "$qa/cellweave.xlsx"
python3 scripts/verify-native-pivot.py "$qa"
cargo run --locked -p cellweave-xlsx --example pivot_interop -- "$qa/refreshed.xlsx" verify-refreshed
```


v0.8 analytical interchange additionally maps future-function prefixes for
MINIFS, MAXIFS, IFS, SWITCH, PERCENTILE.INC and QUARTILE.INC, and accepts
TRUE()/FALSE() Boolean function spelling used in independent XLSX resaves.
See [v0.8 milestone](v08-milestone.md) for supported formula semantics and
the service-analysis Calc round-trip verification.


v0.10 adds bounded accounting/scientific/time/elapsed and fixed precision number
formats, legacy plain-text notes, explicit HTTP(S) and local-address
hyperlinks, and unpassworded whole-sheet accidental-edit protection.
Hyperlink destinations are data only, never fetched by the codec. Other
external relationships, passworded/hashed worksheet protection, unsupported
link locations and unsupported note forms are rejected. Workbook JSON v6
preserves annotations and protection; XLSX note authors and visual styling
are not preserved. See [v0.10](v10-milestone.md).

For v0.11 advanced pivot reports, histograms and sparklines, see the [milestone-specific interchange boundaries](v11-milestone.md). JSON v7 preserves their live definitions; XLSX uses explicitly labeled snapshots or standard line charts for features lacking an exact native mapping.
